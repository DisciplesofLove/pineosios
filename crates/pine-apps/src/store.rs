//! Each app keeps its data in one JSON file in the PineOS data folder.
use serde::{de::DeserializeOwned, Serialize};
use std::path::{Path, PathBuf};

/// Where app data lives: `PINEOS_DATA`; inside the app's private folder on
/// Android/iOS (`PINEOS_RUNTIME/data`); else `~/.local/share/pineos` (the
/// PinePhone's `/run/pineos` is wiped at boot, so data must not go there).
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PINEOS_DATA") { return d.into() }
    if std::env::var_os("PINEOS_RUNTIME").is_some() { return pine_core::runtime_dir().join("data") }
    if let Some(d) = std::env::var_os("XDG_DATA_HOME") { return PathBuf::from(d).join("pineos") }
    if let Some(h) = std::env::var_os("HOME") { return PathBuf::from(h).join(".local/share/pineos") }
    pine_core::runtime_dir().join("data")
}

pub fn load<T: DeserializeOwned + Default>(dir: &Path, name: &str) -> T {
    std::fs::read(dir.join(format!("{name}.json"))).ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save<T: Serialize>(dir: &Path, name: &str, v: &T) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't save {name}: {e}"))?;
    let tmp = dir.join(format!(".{name}.json.tmp"));
    std::fs::write(&tmp, serde_json::to_vec_pretty(v).unwrap())
        .and_then(|_| std::fs::rename(&tmp, dir.join(format!("{name}.json"))))
        .map_err(|e| format!("Couldn't save {name}: {e}"))
}

/// A moment (ms since 1970) in words, by the phone's clock: "Thursday, December 24 at 3:10 PM".
pub fn in_words(ms: i64) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_millis_opt(ms).single().map(|t| t.format("%A, %B %-d at %-I:%M %p").to_string()).unwrap_or_else(|| "earlier".into())
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}
