//! The part of Haptics Extended that works without a window: it owns the
//! settings, listens for OSC, maps parameters onto haptic strengths and POSTs
//! them to the devices. The GUI and the headless daemon both drive this.

use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    net::UdpSocket,
    path::PathBuf,
    sync::{
        mpsc::{sync_channel, Receiver, SyncSender, TrySendError},
        Arc, Mutex, RwLock,
    },
    thread,
    time::{Duration, Instant},
};

use rosc::{decoder, OscPacket, OscType};

use crate::{
    logging,
    oscquery::OscQueryAdvert,
    settings::{Route, Settings},
};

/// How long a haptic value is held before we repeat it to the device, so a
/// dropped packet cannot leave it stuck on a stale strength.
const KEEPALIVE: Duration = Duration::from_secs(2);
/// Queue depth per event subscriber; events are dropped rather than buffered
/// without bound if a client stops reading.
const EVENT_QUEUE: usize = 256;
/// Queue depth for outgoing haptic requests.
const DISPATCH_QUEUE: usize = 256;

/// What the OSC listener ended up doing.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct OscServerInfo {
    /// UDP port we are actually listening on.
    pub port: u16,
    /// Whether we are advertising ourselves over OSCQuery.
    pub osc_query: bool,
    /// TCP port of the OSCQuery HTTP server, when OSCQuery is active.
    pub http_port: Option<u16>,
    /// Set when OSCQuery was requested but could not be started, in which case
    /// we fell back to the fixed port.
    pub osc_query_error: Option<String>,
}

/// Everything a client needs to know about a running instance.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    /// Marker so a client can tell this is us and not some other local server.
    pub app: String,
    pub version: String,
    pub pid: u32,
    pub headless: bool,
    pub osc: Option<OscServerInfo>,
    pub settings_path: String,
    pub control_port: Option<u16>,
    pub routes: usize,
}

pub const APP_MARKER: &str = "HapticsExtended";

/// Events broadcast to attached UIs.
#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum EngineEvent {
    /// An OSC message arrived. `args` keeps the `Debug` formatting the UI
    /// already knows how to unwrap (`Float(0.5)`, `Bool(true)`, ...).
    Osc { address: String, args: Vec<String> },
    /// A haptic request was sent to a device.
    Haptic {
        src: String,
        dest: String,
        strength: u8,
    },
    /// Settings were changed by some client; others should reload.
    SettingsChanged,
}

#[derive(Default)]
struct EventBus {
    subscribers: Mutex<Vec<SyncSender<EngineEvent>>>,
}

impl EventBus {
    fn subscribe(&self) -> Receiver<EngineEvent> {
        let (tx, rx) = sync_channel(EVENT_QUEUE);
        if let Ok(mut subscribers) = self.subscribers.lock() {
            subscribers.push(tx);
        }
        rx
    }

    fn publish(&self, event: EngineEvent) {
        let Ok(mut subscribers) = self.subscribers.lock() else {
            return;
        };
        subscribers.retain(|tx| match tx.try_send(event.clone()) {
            Ok(()) => true,
            // a slow reader loses events, but stays attached
            Err(TrySendError::Full(_)) => true,
            Err(TrySendError::Disconnected(_)) => false,
        });
    }

    #[cfg(test)]
    fn subscriber_count(&self) -> usize {
        self.subscribers.lock().map(|s| s.len()).unwrap_or(0)
    }
}

struct DispatchRequest {
    src: String,
    dest: String,
    strength: u8,
}

pub struct Engine {
    settings: RwLock<Settings>,
    settings_path: PathBuf,
    headless: bool,
    osc: RwLock<Option<OscServerInfo>>,
    control_port: RwLock<Option<u16>>,
    events: EventBus,
    dispatch: Mutex<Option<SyncSender<DispatchRequest>>>,
    _advert: Mutex<Option<OscQueryAdvert>>,
}

impl Engine {
    pub fn new(settings_path: PathBuf, settings: Settings, headless: bool) -> Arc<Self> {
        Arc::new(Self {
            settings: RwLock::new(settings),
            settings_path,
            headless,
            osc: RwLock::new(None),
            control_port: RwLock::new(None),
            events: EventBus::default(),
            dispatch: Mutex::new(None),
            _advert: Mutex::new(None),
        })
    }

    pub fn settings(&self) -> Settings {
        self.settings
            .read()
            .map(|settings| settings.clone())
            .unwrap_or_default()
    }

    pub fn osc_info(&self) -> Option<OscServerInfo> {
        self.osc.read().ok().and_then(|info| info.clone())
    }

    pub fn set_control_port(&self, port: Option<u16>) {
        if let Ok(mut control_port) = self.control_port.write() {
            *control_port = port;
        }
    }

    pub fn status(&self) -> EngineStatus {
        let settings = self.settings();
        EngineStatus {
            app: APP_MARKER.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            pid: std::process::id(),
            headless: self.headless,
            osc: self.osc_info(),
            settings_path: self.settings_path.display().to_string(),
            control_port: self.control_port.read().ok().and_then(|port| *port),
            routes: settings.active_routes().count(),
        }
    }

    pub fn subscribe(&self) -> Receiver<EngineEvent> {
        self.events.subscribe()
    }

    #[cfg(test)]
    pub fn subscriber_count(&self) -> usize {
        self.events.subscriber_count()
    }

    /// Replaces the settings. Routes take effect immediately; ports do not.
    pub fn apply_settings(&self, new_settings: Settings, save: bool) -> Result<bool, String> {
        let restart_required = {
            let current = self
                .settings
                .read()
                .map_err(|e| format!("settings lock is poisoned: {}", e))?;
            current.needs_restart_for(&new_settings)
        };

        if save {
            new_settings.save(&self.settings_path)?;
        }

        {
            let mut current = self
                .settings
                .write()
                .map_err(|e| format!("settings lock is poisoned: {}", e))?;
            *current = new_settings;
        }

        self.events.publish(EngineEvent::SettingsChanged);
        Ok(restart_required)
    }

    /// Binds the OSC socket, starts the OSCQuery advert and spawns the worker
    /// threads. Safe to call once per process.
    pub fn start(self: &Arc<Self>) -> Result<OscServerInfo, String> {
        if let Some(info) = self.osc_info() {
            return Ok(info);
        }

        let settings = self.settings();
        let mut osc_query_error = None;
        let mut http_port = None;
        let mut bound: Option<(UdpSocket, u16)> = None;

        if settings.use_osc_query {
            // With OSCQuery we do not need a well-known port: ask the OS for a
            // free one and tell VRChat about it. That is what lets us coexist
            // with other OSC apps instead of fighting over 9001.
            match bind_osc_socket(0) {
                Ok((socket, port)) => match OscQueryAdvert::new(port) {
                    Ok(advert) => {
                        http_port = Some(advert.http_port());
                        if let Ok(mut slot) = self._advert.lock() {
                            *slot = Some(advert);
                        }
                        bound = Some((socket, port));
                    }
                    Err(e) => {
                        let message = format!("{:#}", e);
                        logging::warn(format!(
                            "OSCQuery could not start, falling back to port {}: {}",
                            settings.port, message
                        ));
                        osc_query_error = Some(message);
                    }
                },
                Err(e) => {
                    logging::warn(format!(
                        "Could not bind an ephemeral OSC socket, falling back to port {}: {}",
                        settings.port, e
                    ));
                    osc_query_error = Some(e);
                }
            }
        }

        let (socket, port) = match bound {
            Some(bound) => bound,
            None => bind_osc_socket(settings.port)?,
        };

        let info = OscServerInfo {
            port,
            osc_query: http_port.is_some(),
            http_port,
            osc_query_error,
        };

        if let Ok(mut slot) = self.osc.write() {
            *slot = Some(info.clone());
        }

        self.start_dispatch_thread();

        let engine = Arc::clone(self);
        thread::Builder::new()
            .name("osc-receive".into())
            .spawn(move || engine.receive_loop(socket))
            .map_err(|e| format!("could not start the OSC receive thread: {}", e))?;

        if info.osc_query {
            logging::info(format!(
                "Listening for OSC on port {} (announced via OSCQuery on TCP {})",
                info.port,
                http_port.unwrap_or_default()
            ));
        } else {
            logging::info(format!("Listening for OSC on port {}", info.port));
        }

        Ok(info)
    }

    fn start_dispatch_thread(&self) {
        let mut slot = match self.dispatch.lock() {
            Ok(slot) => slot,
            Err(_) => return,
        };
        if slot.is_some() {
            return;
        }

        let (tx, rx) = sync_channel::<DispatchRequest>(DISPATCH_QUEUE);
        *slot = Some(tx);

        thread::Builder::new()
            .name("haptic-dispatch".into())
            .spawn(move || dispatch_loop(rx))
            .ok();
    }

    fn receive_loop(self: Arc<Self>, socket: UdpSocket) {
        let mut buf = [0u8; 4096];
        loop {
            let size = match socket.recv_from(&mut buf) {
                Ok((size, _addr)) => size,
                Err(e) => {
                    logging::error(format!("OSC receive error: {}", e));
                    return;
                }
            };

            match decoder::decode(&buf[..size]) {
                Ok(packet) => self.handle_packet(packet),
                Err(e) => logging::warn(format!("Failed to decode OSC packet: {}", e)),
            }
        }
    }

    fn handle_packet(&self, packet: OscPacket) {
        match packet {
            OscPacket::Message(message) => {
                let args: Vec<String> = message.args.iter().map(|arg| format!("{:?}", arg)).collect();
                self.events.publish(EngineEvent::Osc {
                    address: message.addr.clone(),
                    args,
                });

                let Some(value) = message.args.first().and_then(numeric_value) else {
                    return;
                };
                self.route(&message.addr, value);
            }
            OscPacket::Bundle(bundle) => {
                for packet in bundle.content {
                    self.handle_packet(packet);
                }
            }
        }
    }

    fn route(&self, address: &str, value: f32) {
        let Ok(settings) = self.settings.read() else {
            return;
        };

        for route in settings.active_routes().filter(|r| r.src == address) {
            let strength = strength_for(route, value);
            let request = DispatchRequest {
                src: route.src.clone(),
                dest: route.dest.clone(),
                strength,
            };

            let sent = self
                .dispatch
                .lock()
                .ok()
                .and_then(|slot| slot.as_ref().map(|tx| tx.try_send(request)));

            match sent {
                Some(Ok(())) => self.events.publish(EngineEvent::Haptic {
                    src: route.src.clone(),
                    dest: route.dest.clone(),
                    strength,
                }),
                Some(Err(TrySendError::Full(_))) => {
                    logging::warn("Haptic dispatch queue is full, dropping a request")
                }
                Some(Err(TrySendError::Disconnected(_))) | None => {}
            }
        }
    }
}

fn strength_for(route: &Route, value: f32) -> u8 {
    route.mapping.apply(value).floor().clamp(0.0, 255.0) as u8
}

/// First numeric-ish argument of an OSC message, as a float.
fn numeric_value(arg: &OscType) -> Option<f32> {
    match arg {
        OscType::Float(value) => Some(*value),
        OscType::Double(value) => Some(*value as f32),
        OscType::Int(value) => Some(*value as f32),
        OscType::Long(value) => Some(*value as f32),
        OscType::Bool(value) => Some(if *value { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn bind_osc_socket(port: u16) -> Result<(UdpSocket, u16), String> {
    let socket = UdpSocket::bind(("0.0.0.0", port))
        .map_err(|e| format!("could not bind UDP port {}: {}", port, e))?;
    let bound = socket
        .local_addr()
        .map_err(|e| format!("could not read the OSC socket address: {}", e))?
        .port();
    Ok((socket, bound))
}

fn dispatch_loop(rx: Receiver<DispatchRequest>) {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(2))
        .build()
    {
        Ok(client) => client,
        Err(e) => {
            logging::error(format!("Could not create the HTTP client: {}", e));
            return;
        }
    };

    // Last strength sent per destination, so a parameter that sits still does
    // not hammer the device at VRChat's update rate.
    let mut last_sent: HashMap<String, (u8, Instant)> = HashMap::new();

    while let Ok(request) = rx.recv() {
        let now = Instant::now();
        if let Some((strength, at)) = last_sent.get(&request.dest) {
            if *strength == request.strength && now.duration_since(*at) < KEEPALIVE {
                continue;
            }
        }
        last_sent.insert(request.dest.clone(), (request.strength, now));

        let body = serde_json::json!({ "strength": request.strength });
        match client.post(&request.dest).json(&body).send() {
            Ok(response) if !response.status().is_success() => logging::warn(format!(
                "{} answered {} for {}",
                request.dest,
                response.status(),
                request.src
            )),
            Ok(_) => {}
            Err(e) => {
                logging::warn(format!("Could not reach {}: {}", request.dest, e));
                // force a resend on the next message
                last_sent.remove(&request.dest);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Mapping, MappingRange};
    use rosc::{OscBundle, OscMessage, OscTime};

    fn engine_with_route() -> Arc<Engine> {
        let settings = Settings {
            routes: vec![
                Route {
                    src: "/avatar/parameters/pat_left".into(),
                    dest: "http://127.0.0.1:1/LeftEar".into(),
                    mapping: Mapping {
                        from: MappingRange {
                            upper: 1.0,
                            lower: 0.0,
                        },
                        to: MappingRange {
                            upper: 100.0,
                            lower: 0.0,
                        },
                    },
                },
                // incomplete route, must be ignored
                Route {
                    src: String::new(),
                    dest: String::new(),
                    mapping: Mapping::default(),
                },
            ],
            ..Settings::default()
        };
        Engine::new(PathBuf::from("unused.json"), settings, true)
    }

    fn message(address: &str, arg: OscType) -> OscPacket {
        OscPacket::Message(OscMessage {
            addr: address.to_string(),
            args: vec![arg],
        })
    }

    #[test]
    fn publishes_osc_events_in_the_shape_the_ui_expects() {
        let engine = engine_with_route();
        let events = engine.subscribe();

        engine.handle_packet(message("/avatar/parameters/pat_left", OscType::Float(0.42)));

        match events.recv_timeout(Duration::from_secs(1)).unwrap() {
            EngineEvent::Osc { address, args } => {
                assert_eq!(address, "/avatar/parameters/pat_left");
                assert_eq!(args, vec!["Float(0.42)".to_string()]);
            }
            other => panic!("unexpected event: {other:?}"),
        }
    }

    #[test]
    fn unrouted_addresses_are_ignored() {
        let engine = engine_with_route();
        let events = engine.subscribe();

        engine.handle_packet(message("/avatar/parameters/Viseme", OscType::Int(3)));

        // the OSC event is still published, but nothing is dispatched
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(1)).unwrap(),
            EngineEvent::Osc { .. }
        ));
        assert!(events.recv_timeout(Duration::from_millis(100)).is_err());
    }

    #[test]
    fn walks_into_bundles() {
        let engine = engine_with_route();
        let events = engine.subscribe();

        engine.handle_packet(OscPacket::Bundle(OscBundle {
            timetag: OscTime {
                seconds: 0,
                fractional: 0,
            },
            content: vec![
                message("/avatar/parameters/pat_left", OscType::Float(0.5)),
                message("/avatar/parameters/pat_left", OscType::Float(0.6)),
            ],
        }));

        for _ in 0..2 {
            assert!(matches!(
                events.recv_timeout(Duration::from_secs(1)).unwrap(),
                EngineEvent::Osc { .. }
            ));
        }
    }

    #[test]
    fn maps_values_onto_strengths() {
        let route = Route {
            src: "/pat".into(),
            dest: "http://x/y".into(),
            mapping: Mapping {
                from: MappingRange {
                    upper: 1.0,
                    lower: 0.5,
                },
                to: MappingRange {
                    upper: 100.0,
                    lower: 0.0,
                },
            },
        };
        assert_eq!(strength_for(&route, 0.5), 0);
        assert_eq!(strength_for(&route, 0.75), 50);
        assert_eq!(strength_for(&route, 1.0), 100);
        assert_eq!(strength_for(&route, 9.0), 100);
    }

    #[test]
    fn reads_bools_and_ints_as_values() {
        assert_eq!(numeric_value(&OscType::Bool(true)), Some(1.0));
        assert_eq!(numeric_value(&OscType::Int(2)), Some(2.0));
        assert_eq!(numeric_value(&OscType::String("x".into())), None);
    }

    #[test]
    fn applying_settings_reports_restart_worthy_changes() {
        let engine = engine_with_route();
        let mut settings = engine.settings();
        settings.routes.clear();
        assert_eq!(engine.apply_settings(settings, false), Ok(false));

        let mut settings = engine.settings();
        settings.use_osc_query = !settings.use_osc_query;
        assert_eq!(engine.apply_settings(settings, false), Ok(true));
    }
}
