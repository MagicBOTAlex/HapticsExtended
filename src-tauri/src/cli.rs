//! Command line arguments, shared by the GUI and the headless daemon.

use std::path::PathBuf;

pub const HELP: &str = "\
Haptics Extended

USAGE:
    hapticsextended [OPTIONS]

OPTIONS:
        --headless              Run without a window, as a daemon
        --settings <PATH>       Settings file (default: ./HapticExtendedSettings.json)
        --control-port <PORT>   Port of the local control API (default: from settings, else 9430)
        --no-control            Do not expose the control API (cannot be attached to)
        --standalone            Do not attach to an instance that is already running
        --log <PATH>            Append log output to a file
                                (headless defaults to HapticsExtended.log next to the settings)
    -h, --help                  Print this help
    -V, --version               Print the version

The first instance owns the OSC listener and serves the control API on
127.0.0.1. Any later instance - normally the GUI - attaches to it instead of
starting a second listener.
";

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Args {
    pub headless: bool,
    pub settings: Option<PathBuf>,
    pub control_port: Option<u16>,
    pub no_control: bool,
    pub standalone: bool,
    pub log: Option<PathBuf>,
    pub help: bool,
    pub version: bool,
    pub errors: Vec<String>,
}

impl Args {
    pub fn from_env() -> Self {
        Self::parse(std::env::args().skip(1))
    }

    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Self {
        let mut parsed = Args::default();
        let mut args = args.into_iter();

        while let Some(arg) = args.next() {
            let (name, inline) = match arg.split_once('=') {
                Some((name, value)) if name.starts_with("--") => {
                    (name.to_string(), Some(value.to_string()))
                }
                _ => (arg.clone(), None),
            };

            match name.as_str() {
                "--headless" | "--daemon" => parsed.headless = true,
                "--no-control" => parsed.no_control = true,
                "--standalone" => parsed.standalone = true,
                "-h" | "--help" => parsed.help = true,
                "-V" | "--version" => parsed.version = true,
                "--settings" => match inline.or_else(|| args.next()) {
                    Some(value) => parsed.settings = Some(PathBuf::from(value)),
                    None => parsed.errors.push("--settings needs a value".to_string()),
                },
                "--log" => match inline.or_else(|| args.next()) {
                    Some(value) => parsed.log = Some(PathBuf::from(value)),
                    None => parsed.errors.push("--log needs a value".to_string()),
                },
                "--control-port" => match inline.or_else(|| args.next()) {
                    Some(value) => match value.parse::<u16>() {
                        Ok(port) => parsed.control_port = Some(port),
                        Err(_) => parsed
                            .errors
                            .push(format!("'{}' is not a valid port", value)),
                    },
                    None => parsed
                        .errors
                        .push("--control-port needs a value".to_string()),
                },
                // Tauri and the OS pass extra arguments in some launch paths
                // (webview flags, file associations); ignore instead of failing.
                other if other.starts_with('-') => {
                    parsed.errors.push(format!("unknown option '{}'", other))
                }
                _ => {}
            }
        }

        parsed
    }

    pub fn settings_path(&self) -> PathBuf {
        self.settings
            .clone()
            .unwrap_or_else(crate::settings::default_settings_path)
    }

    /// Where headless runs log to when `--log` was not given.
    pub fn default_log_path(&self) -> PathBuf {
        let settings = self.settings_path();
        match settings.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => {
                parent.join("HapticsExtended.log")
            }
            _ => PathBuf::from("HapticsExtended.log"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Args {
        Args::parse(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn parses_the_daemon_flags() {
        let args = parse(&["--headless", "--control-port", "9999"]);
        assert!(args.headless);
        assert_eq!(args.control_port, Some(9999));
        assert!(args.errors.is_empty());
    }

    #[test]
    fn accepts_equals_form_and_paths() {
        let args = parse(&["--settings=/tmp/a.json", "--log=/tmp/b.log"]);
        assert_eq!(args.settings, Some(PathBuf::from("/tmp/a.json")));
        assert_eq!(args.log, Some(PathBuf::from("/tmp/b.log")));
    }

    #[test]
    fn reports_bad_input_instead_of_guessing() {
        assert!(!parse(&["--control-port", "notaport"]).errors.is_empty());
        assert!(!parse(&["--control-port"]).errors.is_empty());
        assert!(!parse(&["--nonsense"]).errors.is_empty());
    }

    #[test]
    fn defaults_to_the_usual_settings_file() {
        let args = parse(&[]);
        assert_eq!(
            args.settings_path(),
            PathBuf::from(crate::settings::DEFAULT_SETTINGS_FILE)
        );
        assert!(!args.headless);
    }

    #[test]
    fn logs_next_to_the_settings_file() {
        let args = parse(&["--settings", "/tmp/sub/custom.json"]);
        assert_eq!(
            args.default_log_path(),
            PathBuf::from("/tmp/sub/HapticsExtended.log")
        );
    }
}
