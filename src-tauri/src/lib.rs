#![allow(non_snake_case)]

mod app;
mod cli;
mod control;
mod engine;
mod logging;
mod oscquery;
mod settings;

use std::{fs, net::UdpSocket, sync::Arc, thread, time::Duration};

use reqwest::Client;
use rosc::{encoder, OscMessage, OscPacket, OscType};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

pub use cli::Args;

use crate::{
    app::{AppState, AppStatus, Mode},
    control::ApplyResponse,
    engine::EngineEvent,
    settings::Settings,
};

/// Payload of the `OnOscMessage` event, unchanged so the UI keeps working.
#[derive(Serialize, Clone)]
struct OscPayload {
    address: String,
    args: Vec<String>,
}

#[derive(Serialize, Clone)]
struct HapticPayload {
    strength: u8,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct HapticSentPayload {
    src: String,
    dest: String,
    strength: u8,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ConnectionPayload {
    connected: bool,
}

/// Fire-and-forget test shot at a device, used by the UI.
#[tauri::command]
async fn sendToHapticInstance(dest: String, strength: u8) -> Result<(), String> {
    let client = Client::new();
    let payload = HapticPayload { strength };

    let response = client
        .post(&dest)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Failed to reach {}: {}", dest, e))?;

    logging::info(format!("Sent {} to {} ({})", strength, dest, response.status()));
    Ok(())
}

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[tauri::command]
fn read_file(path: String) -> Result<String, String> {
    fs::read_to_string(&path).map_err(|e| e.to_string())
}

#[tauri::command]
fn write_file(path: String, content: String) -> Result<(), String> {
    fs::write(&path, &content).map_err(|e| e.to_string())
}

/// Runs blocking work off the UI thread. In remote mode these commands talk to
/// the daemon over TCP, which must never block the window.
async fn off_thread<T, F>(work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| format!("task failed: {}", e))?
}

/// How this process is running: with its own engine, or attached to a daemon.
#[tauri::command]
async fn getAppStatus(state: State<'_, Arc<AppState>>) -> Result<AppStatus, String> {
    let state = Arc::clone(&state);
    off_thread(move || Ok(state.status())).await
}

/// Settings of whichever instance owns the engine.
#[tauri::command]
async fn loadSettings(state: State<'_, Arc<AppState>>) -> Result<Settings, String> {
    let state = Arc::clone(&state);
    off_thread(move || state.settings()).await
}

/// Saves settings to the owning instance (local file, or the daemon).
#[tauri::command]
async fn saveSettings(
    state: State<'_, Arc<AppState>>,
    settings: Settings,
) -> Result<ApplyResponse, String> {
    let state = Arc::clone(&state);
    off_thread(move || state.save_settings(settings)).await
}

/// Result of asking a device how it is doing.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct DeviceProbe {
    pub url: String,
    pub status: u16,
    pub body: String,
}

/// Sends a real OSC message to the running engine, exactly as VRChat would.
/// This exercises the whole path - matching, mapping, the device request - so
/// the testing screen tests the engine rather than a copy of its logic.
#[tauri::command]
async fn sendTestOsc(
    state: State<'_, Arc<AppState>>,
    address: String,
    value: f32,
) -> Result<(), String> {
    let state = Arc::clone(&state);
    off_thread(move || {
        let port = state
            .status()
            .osc
            .ok_or_else(|| "the engine is not listening for OSC".to_string())?
            .port;
        send_osc(port, &address, value)
    })
    .await
}

/// The firmware's `/status` endpoint on the same host as a route's destination.
fn status_url(dest: &str) -> Result<reqwest::Url, String> {
    let mut url =
        reqwest::Url::parse(dest).map_err(|e| format!("'{}' is not a URL: {}", dest, e))?;
    url.set_path("/status");
    url.set_query(None);
    Ok(url)
}

/// Sends a single float OSC message to a port on loopback.
fn send_osc(port: u16, address: &str, value: f32) -> Result<(), String> {
    if !address.starts_with('/') {
        return Err("an OSC address has to start with '/'".to_string());
    }

    let packet = OscPacket::Message(OscMessage {
        addr: address.to_string(),
        args: vec![OscType::Float(value)],
    });
    let buffer = encoder::encode(&packet)
        .map_err(|e| format!("could not encode the OSC message: {:?}", e))?;

    let socket = UdpSocket::bind("127.0.0.1:0")
        .map_err(|e| format!("could not open a UDP socket: {}", e))?;
    socket
        .send_to(&buffer, ("127.0.0.1", port))
        .map_err(|e| format!("could not send to the engine on port {}: {}", port, e))?;
    Ok(())
}

/// GETs `/status` on the device a route points at, to tell "device is down"
/// apart from "the OSC never arrived".
#[tauri::command]
async fn pingHapticInstance(dest: String) -> Result<DeviceProbe, String> {
    let url = status_url(&dest)?;

    let client = Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .map_err(|e| format!("could not create the HTTP client: {}", e))?;

    let response = client
        .get(url.clone())
        .send()
        .await
        .map_err(|e| format!("could not reach {}: {}", url, e))?;

    let status = response.status().as_u16();
    let mut body = response.text().await.unwrap_or_default();
    body.truncate(2000);

    Ok(DeviceProbe {
        url: url.to_string(),
        status,
        body,
    })
}

/// Bridges engine events into the webview, from whichever side owns them.
fn bridge_events(handle: AppHandle, state: Arc<AppState>) {
    match (state.mode(), state.engine.clone(), state.remote_port) {
        (Mode::Embedded, Some(engine), _) => {
            thread::Builder::new()
                .name("event-bridge".into())
                .spawn(move || {
                    let events = engine.subscribe();
                    while let Ok(event) = events.recv() {
                        emit_event(&handle, event);
                    }
                })
                .ok();
        }
        (Mode::Remote, _, Some(port)) => {
            let connected = Arc::clone(&state.remote_connected);
            thread::Builder::new()
                .name("event-bridge".into())
                .spawn(move || loop {
                    let handle_for_events = handle.clone();
                    let was_connected =
                        connected.swap(true, std::sync::atomic::Ordering::Relaxed);
                    if !was_connected {
                        let _ = handle.emit("OnDaemonConnection", ConnectionPayload { connected: true });
                    }

                    let result = control::stream_events(port, move |event| {
                        emit_event(&handle_for_events, event);
                    });

                    connected.store(false, std::sync::atomic::Ordering::Relaxed);
                    let _ = handle.emit(
                        "OnDaemonConnection",
                        ConnectionPayload { connected: false },
                    );
                    if let Err(e) = result {
                        logging::warn(format!("Lost the connection to the daemon: {}", e));
                    }

                    // wait for the daemon to come back
                    loop {
                        thread::sleep(Duration::from_secs(2));
                        if control::probe(port).is_some() {
                            break;
                        }
                    }
                })
                .ok();
        }
        _ => {}
    }
}

fn emit_event(handle: &AppHandle, event: EngineEvent) {
    let _ = match event {
        EngineEvent::Osc { address, args } => {
            handle.emit("OnOscMessage", OscPayload { address, args })
        }
        EngineEvent::Haptic {
            src,
            dest,
            strength,
        } => handle.emit(
            "OnHapticSent",
            HapticSentPayload {
                src,
                dest,
                strength,
            },
        ),
        EngineEvent::SettingsChanged => handle.emit("OnSettingsChanged", ()),
    };
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    run_with(Args::from_env())
}

pub fn run_with(args: Args) {
    if let Some(log) = args.log.clone() {
        if let Err(e) = logging::init_log_file(&log) {
            eprintln!("{}", e);
        }
    }
    for error in &args.errors {
        logging::warn(format!("Ignoring argument: {}", error));
    }

    let state = Arc::new(app::start(&args));
    match state.mode() {
        Mode::Embedded => logging::info("Running the engine in this process"),
        Mode::Remote => logging::info("Attached to a running instance"),
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(Arc::clone(&state))
        .setup(move |app| {
            bridge_events(app.handle().clone(), Arc::clone(&state));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            greet,
            read_file,
            write_file,
            sendToHapticInstance,
            getAppStatus,
            loadSettings,
            saveSettings,
            sendTestOsc,
            pingHapticInstance
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

/// Entry point for `--headless`.
pub fn run_headless(args: Args) -> i32 {
    app::run_headless(args)
}

pub fn help() -> &'static str {
    cli::HELP
}

#[cfg(test)]
mod tests {
    use super::*;
    use rosc::decoder;

    #[test]
    fn test_osc_arrives_as_a_real_message() {
        let listener = UdpSocket::bind("127.0.0.1:0").unwrap();
        listener
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let port = listener.local_addr().unwrap().port();

        send_osc(port, "/avatar/parameters/pat_left", 0.25).unwrap();

        let mut buf = [0u8; 1024];
        let (size, _) = listener.recv_from(&mut buf).unwrap();
        match decoder::decode(&buf[..size]).unwrap() {
            OscPacket::Message(message) => {
                assert_eq!(message.addr, "/avatar/parameters/pat_left");
                assert_eq!(message.args, vec![OscType::Float(0.25)]);
            }
            other => panic!("unexpected packet: {other:?}"),
        }
    }

    #[test]
    fn rejects_addresses_without_a_leading_slash() {
        assert!(send_osc(9001, "pat_left", 0.5).is_err());
    }

    #[test]
    fn derives_the_status_endpoint_from_a_route_destination() {
        assert_eq!(
            status_url("http://192.168.50.44:82/LeftEar").unwrap().as_str(),
            "http://192.168.50.44:82/status"
        );
        assert_eq!(
            status_url("http://device.local/RightEar?x=1").unwrap().as_str(),
            "http://device.local/status"
        );
        assert!(status_url("not a url").is_err());
    }
}

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
