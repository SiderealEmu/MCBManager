//! Persistent settings, stored in `~/.minecraft_addon_manager/config.json`
//! (same file and keys as MCBManager 1.x, so existing setups carry over).
//! The SFTP password lives in the OS credential store, like 1.x did.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::PathBuf;

const KEYRING_SERVICE: &str = "MCBManager";
const KEYRING_ACCOUNT: &str = "sftp_password";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ConnectionType {
    Local,
    Sftp,
}

fn default_connection() -> ConnectionType {
    ConnectionType::Local
}
fn default_port() -> u16 {
    22
}
fn default_timeout() -> u64 {
    10
}
fn default_theme() -> String {
    "dark".into()
}
fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_connection", deserialize_with = "lenient_connection")]
    pub connection_type: ConnectionType,
    #[serde(default)]
    pub server_path: String,
    #[serde(default)]
    pub sftp_host: String,
    #[serde(default = "default_port")]
    pub sftp_port: u16,
    #[serde(default)]
    pub sftp_username: String,
    /// Only used when the OS credential store is unavailable.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sftp_password: String,
    #[serde(default)]
    pub sftp_key_file: String,
    #[serde(default)]
    pub sftp_remote_path: String,
    #[serde(default = "default_timeout")]
    pub sftp_timeout: u64,
    #[serde(default)]
    pub sftp_status_host: String,
    #[serde(default = "default_theme")]
    pub theme: String,
    #[serde(default)]
    pub default_packs_detected: bool,
    #[serde(default)]
    pub default_pack_uuids: Vec<String>,
    #[serde(default)]
    pub last_known_server_version: Option<String>,
    #[serde(default)]
    pub auto_enable_after_import: bool,
    #[serde(default = "yes")]
    pub check_for_updates: bool,
    /// Keys we don't know about are preserved on save.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

fn lenient_connection<'de, D: serde::Deserializer<'de>>(d: D) -> Result<ConnectionType, D::Error> {
    let s = String::deserialize(d).unwrap_or_default();
    Ok(if s.trim().eq_ignore_ascii_case("sftp") { ConnectionType::Sftp } else { ConnectionType::Local })
}

impl Default for Config {
    fn default() -> Self {
        serde_json::from_value(Value::Object(Map::new())).expect("defaults deserialize")
    }
}

pub fn config_dir() -> PathBuf {
    dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")).join(".minecraft_addon_manager")
}

fn config_file() -> PathBuf {
    config_dir().join("config.json")
}

impl Config {
    pub fn load() -> Self {
        let path = config_file();
        let mut cfg = match std::fs::read_to_string(&path) {
            Ok(text) => Self::from_json_text(&text).unwrap_or_else(|| {
                // Unreadable JSON: keep a copy so a later save can't silently destroy it.
                let _ = std::fs::copy(&path, config_dir().join("config.json.bak"));
                Config::default()
            }),
            Err(_) => Config::default(),
        };
        cfg.sftp_timeout = cfg.sftp_timeout.clamp(3, 60);
        // Move a legacy plaintext password into the credential store.
        if !cfg.sftp_password.is_empty() && keyring_set(&cfg.sftp_password) {
            cfg.sftp_password.clear();
            let _ = cfg.save();
        }
        cfg
    }

    /// Parse a config file written by 1.x or 2.x. A key with an unexpected type
    /// (for example a port saved as a string) falls back to its default instead
    /// of discarding every other setting. Returns None only for invalid JSON.
    pub fn from_json_text(text: &str) -> Option<Self> {
        let Value::Object(mut map) = serde_json::from_str::<Value>(text).ok()? else { return None };
        if let Ok(cfg) = serde_json::from_value::<Config>(Value::Object(map.clone())) {
            return Some(cfg);
        }
        // Coerce numbers stored as strings or floats, then drop whatever still fails.
        for key in ["sftp_port", "sftp_timeout"] {
            if let Some(v) = map.get_mut(key) {
                let n = match v {
                    Value::String(s) => s.trim().parse::<f64>().ok(),
                    Value::Number(n) => n.as_f64(),
                    _ => None,
                };
                if let Some(n) = n.filter(|n| n.is_finite() && *n >= 0.0) {
                    *v = Value::from(n.round() as u64);
                }
            }
        }
        let keys: Vec<String> = map.keys().cloned().collect();
        for key in keys {
            let single: Map<String, Value> = [(key.clone(), map[&key].clone())].into_iter().collect();
            if serde_json::from_value::<Config>(Value::Object(single)).is_err() {
                map.remove(&key);
            }
        }
        serde_json::from_value::<Config>(Value::Object(map)).ok()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let dir = config_dir();
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join("config.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(tmp, config_file())
    }

    pub fn is_configured(&self) -> bool {
        match self.connection_type {
            ConnectionType::Sftp => {
                !self.sftp_host.is_empty() && !self.sftp_username.is_empty() && !self.sftp_remote_path.is_empty()
            }
            ConnectionType::Local => {
                !self.server_path.is_empty() && std::path::Path::new(&self.server_path).is_dir()
            }
        }
    }

    pub fn display_location(&self) -> String {
        match self.connection_type {
            ConnectionType::Sftp if self.is_configured() => format!(
                "sftp://{}@{}:{}{}",
                self.sftp_username, self.sftp_host, self.sftp_port, self.sftp_remote_path
            ),
            ConnectionType::Local => self.server_path.clone(),
            _ => String::new(),
        }
    }

    /// Host used for the Bedrock status ping.
    pub fn status_host(&self) -> String {
        match self.connection_type {
            ConnectionType::Sftp => {
                if !self.sftp_status_host.is_empty() { self.sftp_status_host.clone() } else { self.sftp_host.clone() }
            }
            ConnectionType::Local => "127.0.0.1".into(),
        }
    }

    pub fn sftp_password(&self) -> String {
        match keyring_get() {
            Some(p) if !p.is_empty() => p,
            // No credential store, or nothing in it: use the plaintext fallback, if any.
            _ => self.sftp_password.clone(),
        }
    }

    pub fn set_sftp_password(&mut self, password: &str) {
        if keyring_set(password) {
            self.sftp_password.clear();
        } else {
            self.sftp_password = password.to_string();
        }
    }
}

/// The credential entries 1.x (Python `keyring`) may have written, preferred first.
///
/// macOS and Linux Secret Service match the Python library with a plain
/// service/user entry (keyring-rs also finds Python's target-less Secret
/// Service items). Windows differs: Python's WinVault backend stores the
/// credential under the target name `MCBManager` (or `sftp_password@MCBManager`
/// when that target was taken), while keyring-rs defaults to
/// `sftp_password.MCBManager`. We read and write Python's name so 1.5.1 users
/// keep their password and can still downgrade.
fn entries() -> Vec<keyring::Entry> {
    #[cfg(windows)]
    {
        let compound = format!("{KEYRING_ACCOUNT}@{KEYRING_SERVICE}");
        [KEYRING_SERVICE, compound.as_str()]
            .iter()
            .filter_map(|t| keyring::Entry::new_with_target(t, KEYRING_SERVICE, KEYRING_ACCOUNT).ok())
            .chain(keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT).ok())
            .collect()
    }
    #[cfg(not(windows))]
    {
        keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT).ok().into_iter().collect()
    }
}

/// On Windows the `MCBManager` target holds Python's credential only when its
/// user name is ours; another app's credential there must not be used.
fn usable(e: &keyring::Entry) -> bool {
    #[cfg(windows)]
    {
        if let Some(c) = e.get_credential().downcast_ref::<keyring::windows::WinCredential>() {
            if c.target_name == KEYRING_SERVICE {
                return match e.get_attributes() {
                    Ok(attrs) => attrs.get("username").is_some_and(|u| u == KEYRING_ACCOUNT),
                    Err(keyring::Error::NoEntry) => true,
                    Err(_) => false,
                };
            }
        }
        true
    }
    #[cfg(not(windows))]
    {
        let _ = e;
        true
    }
}

/// Some(password) from the store ("" when there is none); None when no store works.
fn keyring_get() -> Option<String> {
    let mut store_works = false;
    for e in entries().iter().filter(|e| usable(e)) {
        match e.get_password() {
            Ok(p) if !p.is_empty() => return Some(p),
            Ok(_) | Err(keyring::Error::NoEntry) => store_works = true,
            Err(_) => {}
        }
    }
    store_works.then(String::new)
}

fn keyring_set(password: &str) -> bool {
    let entries = entries();
    if password.is_empty() {
        let mut ok = false;
        for e in entries.iter().filter(|e| usable(e)) {
            ok |= matches!(e.delete_credential(), Ok(()) | Err(keyring::Error::NoEntry));
        }
        return ok;
    }
    entries.iter().filter(|e| usable(e)).any(|e| e.set_password(password).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A config.json as MCBManager 1.5.1 writes it.
    const V151: &str = r#"{
  "connection_type": "sftp",
  "server_path": "",
  "sftp_host": "mc.example.net",
  "sftp_port": 2222,
  "sftp_username": "steve",
  "sftp_key_file": "",
  "sftp_remote_path": "/srv/bedrock",
  "sftp_timeout": 15,
  "sftp_status_host": "",
  "theme": "light",
  "window_width": 1400,
  "window_height": 900,
  "default_packs_detected": true,
  "default_pack_uuids": ["a", "b"],
  "last_known_server_version": "1.21.50",
  "auto_enable_after_import": true,
  "check_for_updates": false
}"#;

    #[test]
    fn reads_v151_config_and_keeps_unknown_keys() {
        let cfg = Config::from_json_text(V151).unwrap();
        assert_eq!(cfg.connection_type, ConnectionType::Sftp);
        assert_eq!(cfg.sftp_port, 2222);
        assert_eq!(cfg.sftp_remote_path, "/srv/bedrock");
        assert_eq!(cfg.theme, "light");
        assert_eq!(cfg.default_pack_uuids, vec!["a", "b"]);
        assert_eq!(cfg.last_known_server_version.as_deref(), Some("1.21.50"));
        assert!(cfg.auto_enable_after_import && !cfg.check_for_updates);
        let out = serde_json::to_value(&cfg).unwrap();
        assert_eq!(out["window_width"], 1400);
        assert!(out.get("sftp_password").is_none());
    }

    #[test]
    fn bad_field_does_not_wipe_others() {
        let text = r#"{"sftp_host": "h", "sftp_port": "2200", "sftp_timeout": 12.0,
                      "theme": 5, "last_known_server_version": null}"#;
        let cfg = Config::from_json_text(text).unwrap();
        assert_eq!(cfg.sftp_host, "h");
        assert_eq!(cfg.sftp_port, 2200);
        assert_eq!(cfg.sftp_timeout, 12);
        assert_eq!(cfg.theme, "dark");
        assert!(Config::from_json_text("not json").is_none());
    }
}
