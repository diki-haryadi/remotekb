//! Settings saved between runs, as JSON in the user's config folder.

use std::fs;
use std::io;
use std::path::PathBuf;

use rkb_proto::DEFAULT_PORT;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Shared key; must be the same on both computers.
    pub key: String,
    /// Server: TCP port to listen on.
    pub port: u16,
    /// Client: the other computer, `host` or `host:port`.
    pub host: String,
    pub speed: f64,
    pub scroll: f64,
    pub invert_scroll: bool,
    pub mac_shortcuts: bool,
    /// Start the server / connect as soon as the app opens.
    pub run_on_launch: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            key: String::new(),
            port: DEFAULT_PORT,
            host: String::new(),
            speed: 1.0,
            scroll: 2.0,
            invert_scroll: false,
            mac_shortcuts: true,
            run_on_launch: true,
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(std::env::temp_dir)
            .join("RemoteKB")
            .join("config.json")
    }

    /// Loads the saved config. A server with no key yet gets a fresh random
    /// one, so it can be used right away.
    pub fn load() -> Config {
        let text = fs::read_to_string(Self::path()).ok();
        // Windows PowerShell 5 writes UTF-8 with a byte order mark.
        let parsed = text
            .as_deref()
            .and_then(|s| serde_json::from_str::<Config>(s.trim_start_matches('\u{feff}')).ok());
        let unreadable = text.is_some() && parsed.is_none();
        let mut config = parsed.unwrap_or_default();
        if config.key.is_empty() && cfg!(not(target_os = "macos")) {
            config.key = random_key();
            // Never overwrite a file we could not read: it may hold the user's key.
            if !unreadable {
                let _ = config.save();
            }
        }
        config
    }

    pub fn save(&self) -> io::Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(io::Error::other)?;
        fs::write(&path, json)?;
        // The key is a secret: keep the file private.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
        }
        Ok(())
    }
}

/// A 24-character random key from an unambiguous alphabet.
pub fn random_key() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789";
    let mut bytes = [0u8; 24];
    getrandom::getrandom(&mut bytes).expect("the OS random source is available");
    bytes
        .iter()
        .map(|b| ALPHABET[usize::from(*b) % ALPHABET.len()] as char)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_json_keeps_defaults() {
        let config: Config = serde_json::from_str(r#"{"key":"abc","port":1234}"#).unwrap();
        assert_eq!(config.key, "abc");
        assert_eq!(config.port, 1234);
        assert_eq!(config.speed, 1.0);
        assert!(config.run_on_launch);
    }

    #[test]
    fn random_keys_differ() {
        let (a, b) = (random_key(), random_key());
        assert_eq!(a.len(), 24);
        assert_ne!(a, b);
    }
}
