//! Settings model, shared by the GUI, the headless daemon and the control API.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DEFAULT_OSC_PORT: u16 = 9001;
pub const DEFAULT_CONTROL_PORT: u16 = 9430;
pub const DEFAULT_SETTINGS_FILE: &str = "HapticExtendedSettings.json";

fn default_osc_port() -> u16 {
    DEFAULT_OSC_PORT
}

fn default_control_port() -> u16 {
    DEFAULT_CONTROL_PORT
}

fn default_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct MappingRange {
    pub upper: f32,
    pub lower: f32,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Mapping {
    #[serde(default = "Mapping::default_from")]
    pub from: MappingRange,
    #[serde(default = "Mapping::default_to")]
    pub to: MappingRange,
}

impl Mapping {
    fn default_from() -> MappingRange {
        MappingRange {
            upper: 1.0,
            lower: 0.0,
        }
    }

    fn default_to() -> MappingRange {
        MappingRange {
            upper: 100.0,
            lower: 0.0,
        }
    }

    /// Maps `value` from the input range onto the output range, clamped.
    pub fn apply(&self, value: f32) -> f32 {
        let span = self.from.upper - self.from.lower;
        let mapped = if span.abs() < f32::EPSILON {
            self.to.lower
        } else {
            (value - self.from.lower) * (self.to.upper - self.to.lower) / span + self.to.lower
        };

        let low = self.to.lower.min(self.to.upper);
        let high = self.to.lower.max(self.to.upper);
        mapped.clamp(low, high)
    }
}

impl Default for Mapping {
    fn default() -> Self {
        Self {
            from: Self::default_from(),
            to: Self::default_to(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Route {
    /// OSC address, e.g. `/avatar/parameters/pat_left`.
    #[serde(default)]
    pub src: String,
    /// Where to POST the strength, e.g. `http://192.168.50.44:82/LeftEar`.
    #[serde(default)]
    pub dest: String,
    #[serde(default)]
    pub mapping: Mapping,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    #[serde(default)]
    pub routes: Vec<Route>,
    /// UDP port used when OSCQuery is disabled.
    #[serde(default = "default_osc_port")]
    pub port: u16,
    /// Announce ourselves to VRChat over OSCQuery on a free port instead.
    #[serde(default = "default_true")]
    pub use_osc_query: bool,
    /// TCP port of the local control API that GUI clients attach to.
    #[serde(default = "default_control_port")]
    pub control_port: u16,
    /// Anything else in the file (such as the `comment*` keys) is kept as-is so
    /// a save from the UI does not throw it away.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, serde_json::Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            routes: Vec::new(),
            port: DEFAULT_OSC_PORT,
            use_osc_query: true,
            control_port: DEFAULT_CONTROL_PORT,
            extra: serde_json::Map::new(),
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("could not read {}: {}", path.display(), e))?;
        serde_json::from_str(&raw).map_err(|e| format!("could not parse {}: {}", path.display(), e))
    }

    /// Loads settings, falling back to defaults when the file does not exist yet.
    pub fn load_or_default(path: &Path) -> (Self, Option<String>) {
        match Self::load(path) {
            Ok(settings) => (settings, None),
            Err(e) if !path.exists() => (Self::default(), Some(e)),
            Err(e) => (Self::default(), Some(e)),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let body = serde_json::to_string_pretty(self)
            .map_err(|e| format!("could not serialize settings: {}", e))?;
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        std::fs::write(path, body)
            .map_err(|e| format!("could not write {}: {}", path.display(), e))
    }

    /// Routes that are complete enough to be used.
    pub fn active_routes(&self) -> impl Iterator<Item = &Route> {
        self.routes
            .iter()
            .filter(|route| !route.src.is_empty() && !route.dest.is_empty())
    }

    /// True when the change needs a restart to take effect (we do not rebind the
    /// OSC socket or move the control server while running).
    pub fn needs_restart_for(&self, other: &Settings) -> bool {
        self.port != other.port
            || self.use_osc_query != other.use_osc_query
            || self.control_port != other.control_port
    }
}

pub fn default_settings_path() -> PathBuf {
    PathBuf::from(DEFAULT_SETTINGS_FILE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_existing_settings_format() {
        let raw = r#"{
            "comment1": "Why tf does json not support comments",
            "routes": [
                {
                    "src": "/pat_left",
                    "dest": "http://192.168.50.44:82/LeftEar",
                    "mapping": { "from": { "upper": 1, "lower": 0.5 }, "to": { "upper": 100, "lower": 0 } }
                }
            ],
            "port": 9001
        }"#;

        let settings: Settings = serde_json::from_str(raw).unwrap();
        assert_eq!(settings.routes.len(), 1);
        assert_eq!(settings.port, 9001);
        // missing keys fall back to the defaults
        assert!(settings.use_osc_query);
        assert_eq!(settings.control_port, DEFAULT_CONTROL_PORT);
        // unknown keys survive a round trip
        let round_tripped = serde_json::to_string(&settings).unwrap();
        assert!(round_tripped.contains("comment1"), "{round_tripped}");
    }

    #[test]
    fn tolerates_half_written_routes() {
        let settings: Settings = serde_json::from_str(r#"{"routes":[{}]}"#).unwrap();
        assert_eq!(settings.routes.len(), 1);
        assert_eq!(settings.active_routes().count(), 0);
        assert_eq!(settings.routes[0].mapping, Mapping::default());
    }

    #[test]
    fn maps_and_clamps_like_the_ui_did() {
        let mapping = Mapping {
            from: MappingRange {
                upper: 1.0,
                lower: 0.5,
            },
            to: MappingRange {
                upper: 100.0,
                lower: 0.0,
            },
        };
        assert_eq!(mapping.apply(0.5), 0.0);
        assert_eq!(mapping.apply(0.75), 50.0);
        assert_eq!(mapping.apply(1.0), 100.0);
        // out of range values clamp instead of overshooting the device
        assert_eq!(mapping.apply(0.0), 0.0);
        assert_eq!(mapping.apply(5.0), 100.0);
    }

    #[test]
    fn detects_restart_worthy_changes() {
        let a = Settings::default();
        let mut b = a.clone();
        b.routes.push(Route {
            src: "/pat".into(),
            dest: "http://x/y".into(),
            mapping: Mapping::default(),
        });
        assert!(!a.needs_restart_for(&b));

        b.port = 9002;
        assert!(a.needs_restart_for(&b));
    }
}
