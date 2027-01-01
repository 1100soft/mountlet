//! The startup check of the packages. With `MOUNTLET_STARTUP_SMOKE` set to a file path,
//! the page runs its checks and reports here. Mountlet writes the result and ends.

use crate::app_settings::app_settings;
use crate::app_state::AppState;
use crate::build_info::build_id;
use crate::paths::offline_root;
use std::path::PathBuf;
use std::time::Duration;
use std::{env, fs};
use tauri::Manager;

/// The page must report all of these. `failure` tells why it could not.
const CHECKS: &[&str] = &[
    "app-version",
    "remote-state",
    "preferences",
    "settings",
    "settings-compatibility",
    "shortcuts",
    "license",
    "report-preview",
    "tray-menu",
    "remote-settings-fields",
    "remote-hover-selection",
    "add-remote-fields",
    "frontend-render",
    "startup-window-visible",
    #[cfg(not(target_os = "macos"))]
    "desktop-hints",
    #[cfg(not(target_os = "macos"))]
    "prerequisites",
];

fn marker() -> Option<PathBuf> {
    env::var_os("MOUNTLET_STARTUP_SMOKE").map(PathBuf::from)
}

#[tauri::command]
pub(crate) fn startup_smoke_enabled() -> bool {
    marker().is_some()
}

#[tauri::command]
pub(crate) fn complete_startup_smoke(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    checks: Vec<String>,
    failure: Option<String>,
) -> Result<bool, String> {
    let Some(marker) = marker() else {
        return Ok(false);
    };
    let complete = CHECKS
        .iter()
        .all(|expected| checks.iter().any(|check| check == expected));
    if failure.is_some() || !complete {
        // Ending now, and not at the time limit, also puts the reason in the log.
        let reason = failure.unwrap_or_else(|| "a check is missing".into());
        eprintln!("Startup smoke failed: {reason}\nChecks passed: {checks:?}");
        app.exit(1);
        return Ok(false);
    }
    let main = app.get_webview_window("main");
    let settings = app_settings();
    // `run-isolated.mjs` and the package checks read these names.
    let result = serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "buildId": build_id(),
        "frontendReady": true,
        "mainWindowReady": main.is_some(),
        "mainWindowVisible": main.is_some_and(|window| window.is_visible().unwrap_or(false)),
        "remoteStateReady": true,
        "remoteCount": state.remote_list()?.len(),
        "windowMode": settings.window_mode,
        "theme": settings.theme,
        "offlineRootReady": offline_root().is_some(),
        "behaviorChecks": checks,
        "behaviorComplete": true,
    });
    if let Some(parent) = marker.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let text = serde_json::to_vec_pretty(&result).map_err(|error| error.to_string())?;
    fs::write(marker, text).map_err(|error| error.to_string())?;
    std::thread::spawn(move || {
        // The page gets its answer before the app ends.
        std::thread::sleep(Duration::from_millis(100));
        app.exit(0);
    });
    Ok(true)
}
