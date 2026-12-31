//! The parts of the tray that all platforms share. The icon and its menu are in
//! `linux_tray.rs`, and in `native_tray.rs` for Windows and macOS.
//!
//! Most menu entries only name a command. The tray shows the windows and sends the
//! name to the page as `tray-command`, and the page does the work.

use crate::app_state::{run_on_main_async, AppState};
use crate::diagnostics::mark_clean_shutdown;
#[cfg(target_os = "linux")]
use crate::linux_tray as platform_tray;
#[cfg(not(target_os = "linux"))]
use crate::native_tray as platform_tray;
use crate::remote_paths::{path_is_mounted, remote_mount_path};
use crate::remotes::configured_remotes;
use crate::sign_in::cancel_waiting_sign_in;
use crate::window_placement::cache_tray_anchor;
use crate::windows::{show_window_stack, toggle_window_stack};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

/// Two clicks this close together count as one.
const ONE_CLICK_TIME: Duration = Duration::from_millis(280);

pub(crate) fn install(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    platform_tray::install(app.handle())
}

/// The page calls this after a change to the remotes or their mounts.
#[tauri::command]
pub(crate) async fn refresh_tray_menu(app: tauri::AppHandle) -> Result<(), String> {
    let ui = app.clone();
    run_on_main_async(app, move || platform_tray::refresh(&ui)).await?
}

#[tauri::command]
pub(crate) fn quit_app(app: tauri::AppHandle) {
    quit(&app);
}

pub(crate) fn quit(app: &tauri::AppHandle) {
    mark_clean_shutdown();
    cancel_waiting_sign_in(&app.state::<AppState>());
    app.exit(0);
}

/// Runs a menu entry in the page.
pub(crate) fn send_command(app: &tauri::AppHandle, command: &str) {
    show_window_stack(app);
    let _ = app.emit("tray-command", command);
}

/// A click on the icon. The position is in physical pixels.
pub(crate) fn clicked(app: &tauri::AppHandle, x: f64, y: f64) {
    if is_repeated(app) {
        return;
    }
    cache_tray_anchor(app, x, y);
    let _ = app.emit("tray-anchor-changed", ());
    toggle_window_stack(app);
}

fn is_repeated(app: &tauri::AppHandle) -> bool {
    let state = app.state::<AppState>();
    let Ok(mut last) = state.last_tray_activate.lock() else {
        return false;
    };
    let now = Instant::now();
    let repeated = last.is_some_and(|last| now.saturating_duration_since(last) < ONE_CLICK_TIME);
    if !repeated {
        *last = Some(now);
    }
    repeated
}

pub(crate) fn status_text(app: &tauri::AppHandle) -> String {
    let configured = configured_remotes(&app.state::<AppState>());
    let mounted: Vec<_> = configured
        .iter()
        .filter(|remote| remote_mount_path(&remote.id).is_ok_and(|path| path_is_mounted(&path)))
        .map(|remote| remote.name.as_str())
        .collect();
    if configured.is_empty() {
        "Mountlet".into()
    } else if mounted.is_empty() {
        format!("Mountlet - {} remotes", configured.len())
    } else {
        format!(
            "Mountlet - {} mounted: {}",
            mounted.len(),
            mounted.join(", ")
        )
    }
}
