//! Small persisted preferences (issue #8). Login auto-start is not stored here:
//! the OS owns that (LaunchAgent / registry Run key), so we ask it directly.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// The user turned sharing on and hasn't stopped it — resume on launch.
    pub sharing: bool,
    /// Hold off idle sleep while sharing, so the phone can still reach us.
    pub keep_awake: bool,
    /// The loopback port `tailscale serve` was last pointed at. The proxy port
    /// can differ between launches (fallback when 11435 is taken), so cleanup
    /// after quit or uninstall needs this to find — and only remove — our handler.
    pub served_port: Option<u16>,
    /// Where Ollama listens, for people who run it elsewhere than
    /// 127.0.0.1:11434. Same forms as Ollama's own `OLLAMA_HOST` (`:11500`,
    /// `127.0.0.1:11500`, `http://host:port`); wins over that env var.
    pub ollama_host: Option<String>,
    /// The model the user picked to share; None (or one Ollama no longer
    /// has) means the first model Ollama lists.
    pub model: Option<String>,
    /// Don't ask GitHub whether a newer version is out (on by default).
    pub no_update_check: bool,
}

/// Per-user folder holding the token, settings and onboarding marker.
pub fn data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("MyLLM Connect")
}

fn path() -> PathBuf {
    data_dir().join("settings.json")
}

/// Load saved settings; a missing or unreadable file means defaults.
pub fn load() -> Settings {
    std::fs::read(path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

pub fn save(s: &Settings) {
    let path = path();
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    if let Ok(json) = serde_json::to_vec_pretty(s) {
        let _ = std::fs::write(path, json);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_default() {
        let s: Settings = serde_json::from_str(r#"{"sharing":true}"#).unwrap();
        assert!(s.sharing);
        assert!(!s.keep_awake);
    }
}
