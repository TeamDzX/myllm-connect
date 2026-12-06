//! Ollama detection + readiness for the first-run flow (issue #6).
//!
//! We don't manage the Ollama process; we detect three things the user can act
//! on — is it installed, is it running, does it have a model — and the UI turns
//! each into one clear next step. The actual chat traffic goes through the
//! loopback proxy (see `proxy.rs`).

use std::path::PathBuf;

use serde::Serialize;

/// What the user needs to do next about their local model, if anything.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum OllamaState {
    /// No Ollama install found on disk.
    NotInstalled,
    /// Installed, but not answering on the local port yet.
    NotRunning,
    /// Running, but no model has been pulled.
    NoModel,
    /// Running with at least one model — ready to share.
    Ready { model: String },
}

#[cfg(target_os = "macos")]
fn candidates() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/usr/local/bin/ollama"),
        PathBuf::from("/opt/homebrew/bin/ollama"),
        PathBuf::from("/Applications/Ollama.app/Contents/Resources/ollama"),
    ]
}

#[cfg(windows)]
fn candidates() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        v.push(PathBuf::from(format!(
            r"{local}\Programs\Ollama\ollama.exe"
        )));
    }
    v.push(PathBuf::from(r"C:\Program Files\Ollama\ollama.exe"));
    v
}

#[cfg(all(not(windows), not(target_os = "macos")))]
fn candidates() -> Vec<PathBuf> {
    vec![
        PathBuf::from("/usr/local/bin/ollama"),
        PathBuf::from("/usr/bin/ollama"),
    ]
}

/// Whether an Ollama install exists on disk (binary or, on macOS, the app).
pub fn installed() -> bool {
    #[cfg(target_os = "macos")]
    if std::path::Path::new("/Applications/Ollama.app").exists() {
        return true;
    }
    candidates().iter().any(|p| p.exists())
}

/// Start Ollama in the background (issue #8: "restart Ollama if it died").
/// Prefers the Ollama app, which also keeps itself updated; falls back to
/// `ollama serve`. Returns whether something was started; the caller checks
/// a few seconds later whether it answers.
pub fn start() -> bool {
    use std::process::{Command, Stdio};
    fn detached(cmd: &mut Command) -> bool {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    }

    #[cfg(target_os = "macos")]
    if std::path::Path::new("/Applications/Ollama.app").exists() {
        return detached(Command::new("open").args(["-g", "-a", "Ollama"]));
    }
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let app = PathBuf::from(format!(r"{local}\Programs\Ollama\ollama app.exe"));
        if app.exists() {
            return detached(&mut Command::new(app));
        }
    }
    match candidates().into_iter().find(|p| p.exists()) {
        Some(bin) => detached(Command::new(bin).arg("serve")),
        None => false,
    }
}

/// The model to share: the one the user picked if Ollama still has it,
/// otherwise the first one Ollama lists.
pub fn pick_model(models: &[String], saved: Option<&str>) -> Option<String> {
    saved
        .and_then(|s| models.iter().find(|m| m.as_str() == s))
        .or_else(|| models.first())
        .cloned()
}

/// Resolve the actionable state by probing the local endpoint, then disk.
pub async fn status(saved_model: Option<&str>) -> OllamaState {
    if crate::proxy::ollama_up().await {
        let models = crate::proxy::models().await.unwrap_or_default();
        return match pick_model(&models, saved_model) {
            Some(model) => OllamaState::Ready { model },
            None => OllamaState::NoModel,
        };
    }
    if installed() {
        OllamaState::NotRunning
    } else {
        OllamaState::NotInstalled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_model_wins_while_ollama_has_it() {
        let models = vec!["a:1".to_string(), "b:2".to_string()];
        assert_eq!(pick_model(&models, Some("b:2")).as_deref(), Some("b:2"));
        assert_eq!(pick_model(&models, Some("gone")).as_deref(), Some("a:1"));
        assert_eq!(pick_model(&models, None).as_deref(), Some("a:1"));
        assert_eq!(pick_model(&[], Some("b:2")), None);
    }
}
