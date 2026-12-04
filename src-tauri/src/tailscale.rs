//! Tailscale detection + `tailscale serve` (issue #4).
//!
//! We do NOT bundle Tailscale (ADR-003). We locate the CLI, check the node
//! state, and drive `tailscale serve` to expose the loopback auth proxy as
//! `https://<machine>.<tailnet>.ts.net`. The states mirror what the pairing
//! proof surfaced — including `ServeNotEnabled`, the fresh-tailnet case the
//! original spec missed (a one-time admin-console enable, with a URL the CLI
//! hands us).

use std::path::PathBuf;
use std::process::Command;

use serde::Serialize;

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum TailscaleState {
    /// CLI not found on disk, and the GUI app isn't present either.
    NotInstalled,
    /// The Tailscale app is installed but its command-line tool isn't linked.
    /// Mac App Store installs don't add the CLI to a standard path — the user
    /// must run "Tailscale ▸ Install CLI" once. (macOS-specific.)
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    CliNotLinked,
    /// Installed but the node is logged out.
    LoggedOut,
    /// Installed, but Tailscale is switched off or its background service
    /// isn't running — the user needs to open Tailscale and connect.
    Stopped,
    /// Logged in, but HTTPS/Serve isn't enabled on the tailnet yet.
    /// `enable_url` is the admin-console link the CLI provides.
    ServeNotEnabled { enable_url: Option<String> },
    /// Serve is up; `url` is the public HTTPS endpoint.
    Healthy { url: String },
    /// Anything else (serve failed, transient) with a message.
    Error { message: String },
}

#[cfg(windows)]
fn candidates() -> Vec<PathBuf> {
    let pf = std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into());
    vec![PathBuf::from(format!(r"{pf}\Tailscale\tailscale.exe"))]
}

#[cfg(not(windows))]
fn candidates() -> Vec<PathBuf> {
    vec![
        // Homebrew (Apple Silicon, then Intel), standalone pkg, then the
        // Mac App Store app bundle's embedded CLI.
        PathBuf::from("/opt/homebrew/bin/tailscale"),
        PathBuf::from("/usr/local/bin/tailscale"),
        PathBuf::from("/usr/bin/tailscale"),
        PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale"),
    ]
}

/// Path to the tailscale CLI, if present.
pub fn cli() -> Option<PathBuf> {
    candidates().into_iter().find(|p| p.exists())
}

/// State to report when no CLI binary is found: on macOS, distinguish "the app
/// is installed but the CLI isn't linked" (the Mac App Store case — guide the
/// user to "Install CLI") from "not installed at all".
fn not_found_state() -> TailscaleState {
    #[cfg(target_os = "macos")]
    if std::path::Path::new("/Applications/Tailscale.app").exists() {
        return TailscaleState::CliNotLinked;
    }
    TailscaleState::NotInstalled
}

/// Run the CLI and capture its output. On Windows, suppress the console
/// window a console-subsystem child would otherwise flash on screen.
fn run(cli: &PathBuf, args: &[&str]) -> std::io::Result<std::process::Output> {
    let mut cmd = Command::new(cli);
    cmd.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.output()
}

/// Map `tailscale status --json`'s `BackendState` to what the user must do.
fn state_from_backend(backend: &str) -> TailscaleState {
    match backend {
        // Healthy-ish; the real URL only exists after `serve`.
        "Running" => TailscaleState::Healthy { url: String::new() },
        "NeedsLogin" | "NeedsMachineAuth" => TailscaleState::LoggedOut,
        "Stopped" | "NoState" | "Starting" => TailscaleState::Stopped,
        other => TailscaleState::Error {
            message: format!("Tailscale is in an unexpected state ({other})"),
        },
    }
}

/// Current node state without touching serve.
pub fn status() -> TailscaleState {
    let Some(cli) = cli() else {
        return not_found_state();
    };
    match run(&cli, &["status", "--json"]) {
        Ok(out) => {
            // A non-JSON reply means the CLI couldn't reach the background
            // service (not running, or the app was quit).
            let parsed: Option<serde_json::Value> = serde_json::from_slice(&out.stdout).ok();
            match parsed
                .as_ref()
                .and_then(|v| v.get("BackendState"))
                .and_then(|b| b.as_str())
            {
                Some(backend) => state_from_backend(backend),
                None => TailscaleState::Stopped,
            }
        }
        Err(e) => TailscaleState::Error {
            message: e.to_string(),
        },
    }
}

/// Parse the `https://...ts.net` URL out of `tailscale serve status`/serve output.
fn extract_url(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|tok| tok.starts_with("https://") && tok.contains(".ts.net"))
        .map(|s| s.trim_end_matches('/').to_string())
}

/// Parse the admin-console enable URL from a "Serve is not enabled" error.
fn extract_enable_url(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|tok| tok.starts_with("https://login.tailscale.com/"))
        .map(String::from)
}

/// Bring up `tailscale serve` for the loopback proxy and return the state.
pub fn start_serve(proxy_port: u16) -> TailscaleState {
    let Some(cli) = cli() else {
        return not_found_state();
    };

    // Logged out, switched off, or otherwise not ready? Report that cleanly
    // rather than letting `serve` fail with a less useful message.
    let current = status();
    if !matches!(current, TailscaleState::Healthy { .. }) {
        return current;
    }

    let port = proxy_port.to_string();
    let out = match run(&cli, &["serve", "--bg", &port]) {
        Ok(o) => o,
        Err(e) => {
            return TailscaleState::Error {
                message: e.to_string(),
            }
        }
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    let combined = format!("{stdout}\n{stderr}");

    if combined.to_lowercase().contains("serve is not enabled") {
        return TailscaleState::ServeNotEnabled {
            enable_url: extract_enable_url(&combined),
        };
    }

    // The URL may be in this output, or only in `serve status` — try both.
    if let Some(url) = extract_url(&combined) {
        return TailscaleState::Healthy { url };
    }
    if let Ok(s) = run(&cli, &["serve", "status"]) {
        let txt = String::from_utf8_lossy(&s.stdout);
        if let Some(url) = extract_url(&txt) {
            return TailscaleState::Healthy { url };
        }
    }

    if !out.status.success() {
        let detail = stderr.trim();
        return TailscaleState::Error {
            message: if detail.is_empty() {
                "Tailscale couldn't start sharing".into()
            } else {
                detail.lines().next().unwrap_or(detail).to_string()
            },
        };
    }

    TailscaleState::Error {
        message: "serve started but no https URL was found".into(),
    }
}

/// Does `tailscale serve status --json` show an HTTPS :443 handler that
/// proxies to our loopback port? Only then is the handler ours to remove.
fn serves_our_port(status_json: &str, proxy_port: u16) -> bool {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(status_json) else {
        return false;
    };
    let ours = [
        format!("http://127.0.0.1:{proxy_port}"),
        format!("http://localhost:{proxy_port}"),
        format!("127.0.0.1:{proxy_port}"),
    ];
    let Some(web) = v.get("Web").and_then(|w| w.as_object()) else {
        return false;
    };
    web.iter()
        .filter(|(host, _)| host.ends_with(":443"))
        .filter_map(|(_, cfg)| cfg.get("Handlers").and_then(|h| h.as_object()))
        .flat_map(|handlers| handlers.values())
        .filter_map(|h| h.get("Proxy").and_then(|p| p.as_str()))
        .any(|p| ours.iter().any(|o| p.trim_end_matches('/') == o))
}

/// Stop exposing the proxy. Only removes the HTTPS :443 handler, and only when
/// it points at OUR proxy port — a handler the user set up for something else
/// is left alone (and so is everything else, unlike `serve reset`).
///
/// This also matters for safety: the bearer check lives in this process. A
/// handler left behind after we quit (or are uninstalled) would point the whole
/// tailnet at whatever binds that loopback port next, with no lock in front.
pub fn stop_serve(proxy_port: u16) -> Result<(), String> {
    let Some(cli) = cli() else {
        // Nothing installed means nothing is being served.
        return Ok(());
    };
    match run(&cli, &["serve", "status", "--json"]) {
        Ok(s) if serves_our_port(&String::from_utf8_lossy(&s.stdout), proxy_port) => {}
        // Not ours, nothing served, or the daemon is unreachable: nothing to undo.
        _ => return Ok(()),
    }
    let out = run(&cli, &["serve", "--https=443", "off"]).map_err(|e| e.to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    // Already off is fine.
    if stderr.to_lowercase().contains("not found")
        || stderr.to_lowercase().contains("no serve config")
    {
        return Ok(());
    }
    Err(stderr.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_states_map_to_actions() {
        assert!(matches!(
            state_from_backend("Running"),
            TailscaleState::Healthy { .. }
        ));
        assert_eq!(state_from_backend("NeedsLogin"), TailscaleState::LoggedOut);
        assert_eq!(state_from_backend("Stopped"), TailscaleState::Stopped);
        assert!(matches!(
            state_from_backend("Weird"),
            TailscaleState::Error { .. }
        ));
    }

    #[test]
    fn only_our_handler_is_ours() {
        let ours = r#"{"TCP":{"443":{"HTTPS":true}},"Web":{"pc.tail1.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:11436"}}}}}"#;
        assert!(serves_our_port(ours, 11436));
        // Same shape, another program's port: leave it alone.
        assert!(!serves_our_port(ours, 11435));
        // The user's own handler on another port of the same host.
        let theirs = r#"{"Web":{"pc.tail1.ts.net:8443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:11436"}}}}}"#;
        assert!(!serves_our_port(theirs, 11436));
        assert!(!serves_our_port("{}", 11436));
        assert!(!serves_our_port("not json", 11436));
    }

    #[test]
    fn finds_ts_net_url() {
        let out = "Available within your tailnet:\n\nhttps://mac.tail1234.ts.net/\n|-- proxy http://127.0.0.1:11435";
        assert_eq!(
            extract_url(out).as_deref(),
            Some("https://mac.tail1234.ts.net")
        );
    }
}
