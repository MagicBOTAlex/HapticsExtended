//! Local control API.
//!
//! Every running instance - headless daemon or GUI - exposes a small HTTP
//! server on 127.0.0.1. A second instance (normally the GUI) finds it, attaches
//! to it and drives the one engine that is already running instead of starting
//! a second OSC listener.
//!
//! Endpoints:
//!   GET  /api/status    -> EngineStatus
//!   GET  /api/settings  -> Settings
//!   PUT  /api/settings  -> apply + save, answers {"restartRequired": bool}
//!   GET  /api/events    -> server-sent events (EngineEvent per `data:` line)

use serde::{Deserialize, Serialize};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    sync::{mpsc::RecvTimeoutError, Arc},
    thread,
    time::Duration,
};

use crate::{
    engine::{Engine, EngineEvent, EngineStatus, APP_MARKER},
    logging,
    settings::Settings,
};

const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_BODY_BYTES: usize = 1024 * 1024;
const SSE_HEARTBEAT: Duration = Duration::from_secs(15);
const CONNECT_TIMEOUT: Duration = Duration::from_millis(500);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ApplyResponse {
    pub restart_required: bool,
}

// ---------------------------------------------------------------------------
// Server
// ---------------------------------------------------------------------------

pub struct ControlServer {
    port: u16,
    _thread: thread::JoinHandle<()>,
}

impl ControlServer {
    pub fn port(&self) -> u16 {
        self.port
    }
}

/// Starts the control server on `port`, loopback only.
pub fn start(engine: Arc<Engine>, port: u16) -> Result<ControlServer, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .map_err(|e| format!("could not bind the control port {}: {}", port, e))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("could not read the control address: {}", e))?
        .port();

    let thread = thread::Builder::new()
        .name("control-server".into())
        .spawn(move || serve(listener, engine))
        .map_err(|e| format!("could not start the control thread: {}", e))?;

    logging::info(format!("Control API listening on http://127.0.0.1:{}", port));

    Ok(ControlServer {
        port,
        _thread: thread,
    })
}

fn serve(listener: TcpListener, engine: Arc<Engine>) {
    for stream in listener.incoming() {
        match stream {
            Ok(stream) => {
                let engine = Arc::clone(&engine);
                // one thread per connection: /api/events is long lived
                if let Err(e) = thread::Builder::new()
                    .name("control-conn".into())
                    .spawn(move || handle_connection(stream, engine))
                {
                    logging::warn(format!("Could not handle a control connection: {}", e));
                }
            }
            Err(e) => logging::warn(format!("Failed to accept a control connection: {}", e)),
        }
    }
}

struct Request {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn path(&self) -> &str {
        self.target.split('?').next().unwrap_or(&self.target)
    }
}

fn handle_connection(mut stream: TcpStream, engine: Arc<Engine>) {
    let _ = stream.set_read_timeout(Some(REQUEST_TIMEOUT));

    let request = match read_request(&mut stream) {
        Ok(request) => request,
        Err(e) => {
            respond(&mut stream, 400, "text/plain", e.as_bytes());
            return;
        }
    };

    // Loopback-only is not enough on its own: a page in a browser can also
    // reach 127.0.0.1. Reject anything that looks like it came from a web
    // origin, and require a JSON content type for writes.
    if let Some(host) = request.header("host") {
        let host = host.split(':').next().unwrap_or(host);
        if host != "127.0.0.1" && host != "localhost" && host != "[::1]" {
            respond(&mut stream, 403, "text/plain", b"Unexpected Host header");
            return;
        }
    }
    if request.header("origin").is_some() {
        respond(&mut stream, 403, "text/plain", b"Cross-origin requests are not allowed");
        return;
    }

    let path = request.path().to_string();
    match (request.method.as_str(), path.as_str()) {
        ("GET", "/") => {
            let help = format!(
                "{} control API\n\nGET  /api/status\nGET  /api/settings\nPUT  /api/settings\nGET  /api/events\n",
                APP_MARKER
            );
            respond(&mut stream, 200, "text/plain", help.as_bytes());
        }
        ("GET", "/api/status") => respond_json(&mut stream, 200, &engine.status()),
        ("GET", "/api/settings") => respond_json(&mut stream, 200, &engine.settings()),
        ("PUT", "/api/settings") | ("POST", "/api/settings") => {
            if !request
                .header("content-type")
                .is_some_and(|value| value.starts_with("application/json"))
            {
                respond(
                    &mut stream,
                    415,
                    "text/plain",
                    b"Expected Content-Type: application/json",
                );
                return;
            }

            match serde_json::from_str::<Settings>(&request.body) {
                Ok(settings) => match engine.apply_settings(settings, true) {
                    Ok(restart_required) => {
                        logging::info("Settings updated through the control API");
                        respond_json(&mut stream, 200, &ApplyResponse { restart_required })
                    }
                    Err(e) => respond(&mut stream, 500, "text/plain", e.as_bytes()),
                },
                Err(e) => respond(
                    &mut stream,
                    400,
                    "text/plain",
                    format!("Invalid settings: {}", e).as_bytes(),
                ),
            }
        }
        ("GET", "/api/events") => serve_event_stream(stream, engine),
        ("GET", _) | ("PUT", _) | ("POST", _) => {
            respond(&mut stream, 404, "text/plain", b"Not found")
        }
        _ => respond(&mut stream, 405, "text/plain", b"Method not allowed"),
    }
}

fn read_request(stream: &mut TcpStream) -> Result<Request, String> {
    let mut reader = BufReader::new(stream.try_clone().map_err(|e| e.to_string())?);

    let mut head = Vec::new();
    loop {
        let mut line = String::new();
        let read = reader
            .read_line(&mut line)
            .map_err(|e| format!("Could not read the request: {}", e))?;
        if read == 0 {
            return Err("Empty request".to_string());
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        head.push(line);
        if head.iter().map(|line| line.len()).sum::<usize>() > MAX_HEADER_BYTES {
            return Err("Request headers are too large".to_string());
        }
    }

    let mut lines = head.into_iter();
    let request_line = lines.next().ok_or("Missing request line")?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or("Missing method")?.to_uppercase();
    let target = parts.next().ok_or("Missing target")?.to_string();

    let headers: Vec<(String, String)> = lines
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((
                name.trim().to_ascii_lowercase(),
                value.trim().to_string(),
            ))
        })
        .collect();

    let length: usize = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse().ok())
        .unwrap_or(0);
    if length > MAX_BODY_BYTES {
        return Err("Request body is too large".to_string());
    }

    let mut body = vec![0u8; length];
    if length > 0 {
        reader
            .read_exact(&mut body)
            .map_err(|e| format!("Could not read the request body: {}", e))?;
    }

    Ok(Request {
        method,
        target,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

fn respond(stream: &mut TcpStream, status: u16, content_type: &str, body: &[u8]) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        415 => "Unsupported Media Type",
        _ => "Internal Server Error",
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn respond_json<T: Serialize>(stream: &mut TcpStream, status: u16, value: &T) {
    match serde_json::to_vec(value) {
        Ok(body) => respond(stream, status, "application/json", &body),
        Err(e) => respond(
            stream,
            500,
            "text/plain",
            format!("Could not serialize the response: {}", e).as_bytes(),
        ),
    }
}

fn serve_event_stream(mut stream: TcpStream, engine: Arc<Engine>) {
    let events = engine.subscribe();
    let header = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n";
    if stream.write_all(header.as_bytes()).is_err() {
        return;
    }
    // writes must not block forever if the client stops reading
    let _ = stream.set_write_timeout(Some(REQUEST_TIMEOUT));

    loop {
        let payload = match events.recv_timeout(SSE_HEARTBEAT) {
            Ok(event) => match serde_json::to_string(&event) {
                Ok(json) => format!("data: {}\n\n", json),
                Err(_) => continue,
            },
            Err(RecvTimeoutError::Timeout) => ": ping\n\n".to_string(),
            Err(RecvTimeoutError::Disconnected) => return,
        };

        if stream.write_all(payload.as_bytes()).is_err() || stream.flush().is_err() {
            return;
        }
    }
}

// ---------------------------------------------------------------------------
// Client
// ---------------------------------------------------------------------------

fn address(port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
}

fn request(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<(u16, String), String> {
    let mut stream = TcpStream::connect_timeout(&address(port), CONNECT_TIMEOUT)
        .map_err(|e| format!("could not connect to 127.0.0.1:{}: {}", port, e))?;
    stream
        .set_read_timeout(Some(REQUEST_TIMEOUT))
        .map_err(|e| e.to_string())?;
    stream
        .set_write_timeout(Some(REQUEST_TIMEOUT))
        .map_err(|e| e.to_string())?;

    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: application/json\r\nConnection: close\r\n"
    );
    if let Some(body) = body {
        head.push_str("Content-Type: application/json\r\n");
        head.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    head.push_str("\r\n");

    stream
        .write_all(head.as_bytes())
        .map_err(|e| format!("could not send the request: {}", e))?;
    if let Some(body) = body {
        stream
            .write_all(body.as_bytes())
            .map_err(|e| format!("could not send the request body: {}", e))?;
    }

    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .map_err(|e| format!("could not read the response: {}", e))?;
    let response = String::from_utf8_lossy(&response).into_owned();

    let (head, body) = response
        .split_once("\r\n\r\n")
        .ok_or_else(|| "malformed response".to_string())?;
    let status: u16 = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .ok_or_else(|| "malformed status line".to_string())?;

    Ok((status, body.to_string()))
}

/// Looks for a running instance. Returns `None` when nothing answers, or when
/// whatever answers is not one of ours.
pub fn probe(port: u16) -> Option<EngineStatus> {
    let (status, body) = request(port, "GET", "/api/status", None).ok()?;
    if status != 200 {
        return None;
    }
    let parsed: EngineStatus = serde_json::from_str(&body).ok()?;
    (parsed.app == APP_MARKER).then_some(parsed)
}

pub fn get_status(port: u16) -> Result<EngineStatus, String> {
    let (status, body) = request(port, "GET", "/api/status", None)?;
    if status != 200 {
        return Err(format!("the daemon answered {}: {}", status, body.trim()));
    }
    serde_json::from_str(&body).map_err(|e| format!("could not parse the status: {}", e))
}

pub fn get_settings(port: u16) -> Result<Settings, String> {
    let (status, body) = request(port, "GET", "/api/settings", None)?;
    if status != 200 {
        return Err(format!("the daemon answered {}: {}", status, body.trim()));
    }
    serde_json::from_str(&body).map_err(|e| format!("could not parse the settings: {}", e))
}

pub fn put_settings(port: u16, settings: &Settings) -> Result<ApplyResponse, String> {
    let body = serde_json::to_string(settings)
        .map_err(|e| format!("could not serialize the settings: {}", e))?;
    let (status, response) = request(port, "PUT", "/api/settings", Some(&body))?;
    if status != 200 {
        return Err(format!(
            "the daemon answered {}: {}",
            status,
            response.trim()
        ));
    }
    serde_json::from_str(&response).map_err(|e| format!("could not parse the response: {}", e))
}

/// Streams events from a running instance until the connection drops.
pub fn stream_events(port: u16, mut on_event: impl FnMut(EngineEvent)) -> Result<(), String> {
    let mut stream = TcpStream::connect_timeout(&address(port), CONNECT_TIMEOUT)
        .map_err(|e| format!("could not connect to 127.0.0.1:{}: {}", port, e))?;
    let head = format!(
        "GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAccept: text/event-stream\r\nConnection: close\r\n\r\n"
    );
    stream
        .write_all(head.as_bytes())
        .map_err(|e| format!("could not subscribe to events: {}", e))?;

    let reader = BufReader::new(stream);
    let mut in_body = false;
    for line in reader.lines() {
        let line = line.map_err(|e| format!("event stream ended: {}", e))?;
        if !in_body {
            if line.is_empty() {
                in_body = true;
            }
            continue;
        }
        let Some(payload) = line.strip_prefix("data: ") else {
            continue;
        };
        match serde_json::from_str::<EngineEvent>(payload) {
            Ok(event) => on_event(event),
            Err(e) => logging::warn(format!("Could not parse an event: {}", e)),
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Route;
    use std::path::PathBuf;

    fn test_engine() -> Arc<Engine> {
        Engine::new(
            std::env::temp_dir().join("hapticsextended-control-test.json"),
            Settings::default(),
            true,
        )
    }

    fn free_port() -> u16 {
        TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    #[test]
    fn serves_status_and_settings() {
        let engine = test_engine();
        let server = start(Arc::clone(&engine), free_port()).unwrap();
        let port = server.port();

        let status = probe(port).expect("probe should find the server");
        assert_eq!(status.app, APP_MARKER);
        assert_eq!(status.pid, std::process::id());

        let settings = get_settings(port).unwrap();
        assert_eq!(settings.routes.len(), 0);
    }

    #[test]
    fn applies_settings_over_the_api() {
        let path = std::env::temp_dir().join("hapticsextended-control-apply.json");
        let _ = std::fs::remove_file(&path);
        let engine = Engine::new(path.clone(), Settings::default(), true);
        let server = start(Arc::clone(&engine), free_port()).unwrap();

        let mut settings = engine.settings();
        settings.routes.push(Route {
            src: "/pat_left".into(),
            dest: "http://127.0.0.1:1/LeftEar".into(),
            mapping: Default::default(),
        });

        let response = put_settings(server.port(), &settings).unwrap();
        assert!(!response.restart_required);
        assert_eq!(engine.settings().routes.len(), 1);
        assert!(path.exists(), "settings should have been saved");

        let mut settings = engine.settings();
        settings.port = 9002;
        assert!(put_settings(server.port(), &settings).unwrap().restart_required);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn rejects_browser_originated_requests() {
        let engine = test_engine();
        let server = start(engine, free_port()).unwrap();
        let port = server.port();

        let mut stream = TcpStream::connect(address(port)).unwrap();
        stream
            .write_all(
                format!("GET /api/settings HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://evil.example\r\nConnection: close\r\n\r\n")
                    .as_bytes(),
            )
            .unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        assert!(response.starts_with("HTTP/1.1 403"), "{response}");
    }

    #[test]
    fn probe_ignores_foreign_servers() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut discard = [0u8; 1024];
                let _ = stream.read(&mut discard);
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 15\r\nConnection: close\r\n\r\n{\"app\":\"other\"}",
                );
            }
        });

        assert!(probe(port).is_none());
    }

    #[test]
    fn probe_returns_none_when_nothing_listens() {
        let port = free_port();
        assert!(probe(port).is_none());
    }

    #[test]
    fn streams_events_to_subscribers() {
        let engine = test_engine();
        let server = start(Arc::clone(&engine), free_port()).unwrap();
        let port = server.port();

        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let _ = stream_events(port, |event| {
                let _ = tx.send(event);
            });
        });

        // give the subscriber time to attach
        for _ in 0..50 {
            if engine.subscriber_count() > 0 {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }

        engine.apply_settings(Settings::default(), false).unwrap();

        let event = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(event, EngineEvent::SettingsChanged), "{event:?}");

        let _ = PathBuf::new();
    }
}
