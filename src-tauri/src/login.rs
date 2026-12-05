//! Open-at-login (issue #8).
//!
//! macOS: tauri-plugin-autostart (a LaunchAgent).
//! Windows: the `auto-launch` crate directly, pinned to the CURRENT USER's Run
//! key. The plugin uses auto-launch's default "Dynamic" mode, which writes the
//! machine-wide HKLM Run key whenever the app happens to run elevated — that
//! starts it for every account on the PC, and a per-user uninstaller cannot
//! remove it. Found running v0.2.0 on Windows 2026-12-04.

use tauri::AppHandle;

/// The Run-key value name. Matches the NSIS uninstaller, which deletes
/// HKCU\...\Run\"MyLLM Connect" on uninstall.
#[cfg(windows)]
const APP_NAME: &str = "MyLLM Connect";

#[cfg(windows)]
fn launcher(mode: auto_launch::WindowsEnableMode) -> Result<auto_launch::AutoLaunch, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    auto_launch::AutoLaunchBuilder::new()
        .set_app_name(APP_NAME)
        .set_app_path(&exe.display().to_string())
        .set_args(&[crate::AUTOSTART_ARG])
        .set_windows_enable_mode(mode)
        .build()
        .map_err(|e| e.to_string())
}

#[cfg(windows)]
pub fn is_enabled(_app: &AppHandle) -> bool {
    launcher(auto_launch::WindowsEnableMode::CurrentUser)
        .and_then(|l| l.is_enabled().map_err(|e| e.to_string()))
        .unwrap_or(false)
}

#[cfg(windows)]
pub fn set(_app: &AppHandle, on: bool) -> Result<(), String> {
    let l = launcher(auto_launch::WindowsEnableMode::CurrentUser)?;
    if on {
        l.enable().map_err(|e| e.to_string())
    } else {
        // Also drop an HKLM entry an earlier elevated run may have left;
        // without admin rights this fails quietly and HKCU is still cleared.
        remove_machine_entry();
        l.disable().map_err(|e| e.to_string())
    }
}

/// Best effort: remove an HKLM Run entry (needs admin; ignored otherwise).
#[cfg(windows)]
pub fn remove_machine_entry() {
    if let Ok(l) = launcher(auto_launch::WindowsEnableMode::System) {
        let _ = l.disable();
    }
}

#[cfg(not(windows))]
pub fn is_enabled(app: &AppHandle) -> bool {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[cfg(not(windows))]
pub fn set(app: &AppHandle, on: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    let l = app.autolaunch();
    if on { l.enable() } else { l.disable() }.map_err(|e| e.to_string())
}

/// Remove the login item without a running app (uninstall cleanup).
#[cfg(windows)]
pub fn remove_without_app() {
    remove_machine_entry();
    if let Ok(l) = launcher(auto_launch::WindowsEnableMode::CurrentUser) {
        let _ = l.disable();
    }
}
