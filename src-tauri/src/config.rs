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
        let mut cfg = std::fs::read_to_string(config_file())
            .ok()
            .and_then(|t| serde_json::from_str::<Config>(&t).ok())
            .unwrap_or_default();
        cfg.sftp_timeout = cfg.sftp_timeout.clamp(3, 60);
        // Move a legacy plaintext password into the credential store.
        if !cfg.sftp_password.is_empty() && keyring_set(&cfg.sftp_password) {
            cfg.sftp_password.clear();
            let _ = cfg.save();
        }
        cfg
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
        keyring_get().unwrap_or_else(|| self.sftp_password.clone())
    }

    pub fn set_sftp_password(&mut self, password: &str) {
        if keyring_set(password) {
            self.sftp_password.clear();
        } else {
            self.sftp_password = password.to_string();
        }
    }
}

fn entry() -> Option<keyring::Entry> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT).ok()
}

fn keyring_get() -> Option<String> {
    match entry()?.get_password() {
        Ok(p) => Some(p),
        Err(keyring::Error::NoEntry) => Some(String::new()),
        Err(_) => None,
    }
}

fn keyring_set(password: &str) -> bool {
    let Some(e) = entry() else { return false };
    if password.is_empty() {
        matches!(e.delete_credential(), Ok(()) | Err(keyring::Error::NoEntry))
    } else {
        e.set_password(password).is_ok()
    }
}
