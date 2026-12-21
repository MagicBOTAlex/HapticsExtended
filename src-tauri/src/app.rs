//! Startup logic shared by the GUI and the headless daemon.
//!
//! The first instance to start owns the engine (the OSC listener) and serves
//! the control API. Any later instance attaches to it over that API instead of
//! starting a second listener, so the GUI can be opened and closed around a
//! running daemon.

use serde::Serialize;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};

use crate::{
    cli::Args,
    control::{self, ApplyResponse, ControlServer},
    engine::{Engine, EngineStatus, OscServerInfo},
    logging,
    settings::Settings,
};

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// We own the engine.
    Embedded,
    /// We are attached to another instance that owns the engine.
    Remote,
}

/// What the UI needs to know about how this process is running.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
    pub mode: Mode,
    /// Remote mode: whether the daemon is answering right now.
    pub connected: bool,
    pub control_port: Option<u16>,
    /// Remote mode: the status reported by the instance we are attached to.
    pub daemon: Option<EngineStatus>,
    /// Embedded mode: our own OSC listener.
    pub osc: Option<OscServerInfo>,
    pub settings_path: String,
    pub headless: bool,
    /// Anything that went wrong during startup, worth showing to the user.
    pub warning: Option<String>,
}

pub struct AppState {
    pub settings_path: PathBuf,
    pub engine: Option<Arc<Engine>>,
    pub remote_port: Option<u16>,
    pub remote_connected: Arc<AtomicBool>,
    control: Option<ControlServer>,
    warning: Option<String>,
}

impl AppState {
    pub fn mode(&self) -> Mode {
        if self.remote_port.is_some() {
            Mode::Remote
        } else {
            Mode::Embedded
        }
    }

    pub fn status(&self) -> AppStatus {
        match self.remote_port {
            Some(port) => {
                let daemon = control::get_status(port).ok();
                self.remote_connected
                    .store(daemon.is_some(), Ordering::Relaxed);
                AppStatus {
                    mode: Mode::Remote,
                    connected: daemon.is_some(),
                    control_port: Some(port),
                    settings_path: daemon
                        .as_ref()
                        .map(|status| status.settings_path.clone())
                        .unwrap_or_else(|| self.settings_path.display().to_string()),
                    headless: daemon.as_ref().is_some_and(|status| status.headless),
                    osc: daemon.as_ref().and_then(|status| status.osc.clone()),
                    daemon,
                    warning: self.warning.clone(),
                }
            }
            None => AppStatus {
                mode: Mode::Embedded,
                connected: true,
                control_port: self.control.as_ref().map(|control| control.port()),
                daemon: None,
                osc: self.engine.as_ref().and_then(|engine| engine.osc_info()),
                settings_path: self.settings_path.display().to_string(),
                headless: false,
                warning: self.warning.clone(),
            },
        }
    }

    pub fn settings(&self) -> Result<Settings, String> {
        match (self.remote_port, &self.engine) {
            (Some(port), _) => control::get_settings(port),
            (None, Some(engine)) => Ok(engine.settings()),
            (None, None) => Err("no engine is running".to_string()),
        }
    }

    pub fn save_settings(&self, settings: Settings) -> Result<ApplyResponse, String> {
        match (self.remote_port, &self.engine) {
            (Some(port), _) => control::put_settings(port, &settings),
            (None, Some(engine)) => engine
                .apply_settings(settings, true)
                .map(|restart_required| ApplyResponse { restart_required }),
            (None, None) => Err("no engine is running".to_string()),
        }
    }
}

/// Decides how this process should run and starts whatever it owns.
pub fn start(args: &Args) -> AppState {
    let settings_path = args.settings_path();
    let (settings, load_warning) = Settings::load_or_default(&settings_path);
    if let Some(warning) = &load_warning {
        logging::warn(format!("{} - using defaults", warning));
    }

    let control_port = args.control_port.unwrap_or(settings.control_port);

    if !args.standalone && !args.no_control {
        if let Some(status) = control::probe(control_port) {
            logging::info(format!(
                "Attaching to the instance already running on port {} (pid {}{})",
                control_port,
                status.pid,
                if status.headless { ", headless" } else { "" }
            ));
            return AppState {
                settings_path,
                engine: None,
                remote_port: Some(control_port),
                remote_connected: Arc::new(AtomicBool::new(true)),
                control: None,
                warning: load_warning,
            };
        }
    }

    let engine = Engine::new(settings_path.clone(), settings, args.headless);
    let mut warning = load_warning;

    if let Err(e) = engine.start() {
        logging::error(format!("Could not start the OSC listener: {}", e));
        warning = Some(e);
    }

    let control = if args.no_control {
        None
    } else {
        match control::start(Arc::clone(&engine), control_port) {
            Ok(server) => {
                engine.set_control_port(Some(server.port()));
                Some(server)
            }
            Err(e) => {
                logging::warn(format!("{} - running without the control API", e));
                if warning.is_none() {
                    warning = Some(e);
                }
                None
            }
        }
    };

    AppState {
        settings_path,
        engine: Some(engine),
        remote_port: None,
        remote_connected: Arc::new(AtomicBool::new(false)),
        control,
        warning,
    }
}

/// Entry point for `--headless`: start the engine, serve the control API and
/// stay up until the process is killed.
pub fn run_headless(args: Args) -> i32 {
    let log_path = args.log.clone().unwrap_or_else(|| args.default_log_path());
    if let Err(e) = logging::init_log_file(&log_path) {
        eprintln!("{}", e);
    }

    logging::info(format!(
        "Haptics Extended {} starting headless (pid {})",
        env!("CARGO_PKG_VERSION"),
        std::process::id()
    ));

    let settings_path = args.settings_path();
    let (settings, _) = Settings::load_or_default(&settings_path);
    let control_port = args.control_port.unwrap_or(settings.control_port);

    if !args.no_control {
        if let Some(status) = control::probe(control_port) {
            logging::error(format!(
                "Another instance is already running on port {} (pid {}). Stop it first, or pass --control-port.",
                control_port, status.pid
            ));
            return 1;
        }
    }

    let state = start(&args);
    let Some(engine) = state.engine.as_ref() else {
        logging::error("The engine did not start");
        return 1;
    };

    match engine.osc_info() {
        Some(info) => logging::info(format!(
            "Ready: {} route(s), OSC on UDP {}{}",
            engine.settings().active_routes().count(),
            info.port,
            match info.http_port {
                Some(http) => format!(", OSCQuery on TCP {}", http),
                None => String::new(),
            }
        )),
        None => {
            logging::error("The OSC listener is not running, nothing to do");
            return 1;
        }
    }

    if state.control.is_none() && !args.no_control {
        logging::warn("The control API is not available, the GUI will not be able to attach");
    }

    logging::info(format!("Logging to {}", log_path.display()));

    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Args;

    /// A settings file with OSCQuery off, so tests bind an ephemeral UDP port
    /// and do not announce themselves on the network.
    fn temp_settings(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(name);
        std::fs::write(&path, r#"{"routes":[],"port":0,"useOscQuery":false}"#).unwrap();
        path
    }

    fn free_port() -> u16 {
        std::net::TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    #[test]
    fn a_second_instance_attaches_to_the_first() {
        let path = temp_settings("hapticsextended-app-attach.json");
        let port = free_port();
        let args = Args {
            settings: Some(path.clone()),
            control_port: Some(port),
            ..Args::default()
        };

        let first = start(&args);
        assert_eq!(first.mode(), Mode::Embedded);
        assert!(first.engine.is_some());
        assert_eq!(first.status().control_port, Some(port));

        let second = start(&args);
        assert_eq!(second.mode(), Mode::Remote);
        assert!(second.engine.is_none());

        let status = second.status();
        assert!(status.connected);
        assert_eq!(
            status.daemon.map(|daemon| daemon.pid),
            Some(std::process::id())
        );

        // the attached instance reads and writes through the first one
        let mut settings = second.settings().unwrap();
        settings.routes.push(crate::settings::Route {
            src: "/pat_left".into(),
            dest: "http://127.0.0.1:1/LeftEar".into(),
            mapping: Default::default(),
        });
        assert!(!second.save_settings(settings).unwrap().restart_required);
        assert_eq!(first.engine.as_ref().unwrap().settings().routes.len(), 1);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn standalone_refuses_to_attach() {
        let path = temp_settings("hapticsextended-app-standalone.json");
        let port = free_port();
        let args = Args {
            settings: Some(path.clone()),
            control_port: Some(port),
            ..Args::default()
        };

        let first = start(&args);
        assert_eq!(first.mode(), Mode::Embedded);

        let second = start(&Args {
            standalone: true,
            ..args
        });
        // it owns an engine of its own, but could not take the control port
        assert_eq!(second.mode(), Mode::Embedded);
        assert!(second.status().control_port.is_none());

        let _ = std::fs::remove_file(&path);
    }
}
