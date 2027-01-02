//! The state that all commands and window events share, and the types it holds.
//!
//! Tauri owns one [`AppState`]. Commands get it as `tauri::State`, and background
//! work through `app.state()`. This file must not depend on a feature module.
//!
//! The asynchronous locks may be held across an `await`, the `std` ones may not.
//! Never hold any of them while rclone runs or while waiting for the UI thread.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, RwLock as StdRwLock};
use std::time::Instant;
use tokio::sync::RwLock;

#[derive(Default)]
pub(crate) struct AppState {
    /// In the order that the person chose.
    pub(crate) remotes: StdRwLock<Vec<Remote>>,
    /// Remote IDs in the order of `rclone.conf`.
    pub(crate) registration_order: StdRwLock<Vec<String>>,
    /// Listings by remote ID and folder path.
    pub(crate) folders: RwLock<HashMap<(String, String), Vec<FileEntry>>>,
    /// Folders that rclone is listing now, so that each has one refresh at most. True if the
    /// folder changed since, so that its listing is out of date.
    pub(crate) folder_refreshes: Mutex<HashMap<(String, String), bool>>,
    /// Selected row by remote ID and folder path.
    pub(crate) selections: RwLock<HashMap<(String, String), usize>>,
    /// Path or name of the rclone program.
    pub(crate) rclone: Option<String>,
    pub(crate) rclone_config: Option<PathBuf>,
    /// Remote ID and path that the detached browser shows.
    pub(crate) browser_state: RwLock<(String, String)>,
    /// Holds the port that marks the running instance. Taken once at startup.
    pub(crate) instance_listener: Option<TcpListener>,
    pub(crate) window_anchor: Mutex<WindowAnchor>,
    /// Repeated when the tray icon turns out to be elsewhere.
    pub(crate) last_layout: Mutex<Option<WindowLayoutRequest>>,
    pub(crate) last_tray_activate: Mutex<Option<Instant>>,
    /// `main` or `browser`. Gets the focus when the windows are shown again.
    pub(crate) last_focused_window: Mutex<String>,
    pub(crate) window_stack_shown: Mutex<bool>,
    /// Lines for **Show rclone output**. Write with [`append_rclone_log`].
    pub(crate) rclone_log: Mutex<VecDeque<String>>,
    /// The rclone process that waits for a sign-in in the browser. There can be one, because
    /// all use the same port.
    pub(crate) browser_sign_in: Mutex<Option<u32>>,
    /// rclone processes by remote ID. Windows only: elsewhere rclone runs as a
    /// daemon and is stopped through its mount.
    pub(crate) mount_pids: Mutex<HashMap<String, u32>>,
}

impl AppState {
    pub(crate) fn new(rclone: Option<String>, rclone_config: Option<PathBuf>) -> Self {
        Self {
            rclone,
            rclone_config,
            last_focused_window: Mutex::new("main".into()),
            ..Self::default()
        }
    }

    /// The rclone program and its configuration file, copied for use outside the
    /// UI thread.
    pub(crate) fn rclone_command(&self) -> Result<(String, PathBuf), String> {
        let rclone = self.rclone.clone().ok_or("rclone is unavailable")?;
        Ok((rclone, self.config_file()?.to_path_buf()))
    }

    pub(crate) fn config_file(&self) -> Result<&Path, String> {
        self.rclone_config
            .as_deref()
            .ok_or_else(|| "rclone configuration is unavailable".into())
    }

    /// A copy of the current list.
    pub(crate) fn remote_list(&self) -> Result<Vec<Remote>, String> {
        self.remotes
            .read()
            .map(|remotes| remotes.clone())
            .map_err(|_| "Remote state is unavailable".into())
    }

    /// Commands check this before they pass an ID from the page to rclone.
    pub(crate) fn require_remote(&self, remote_id: &str) -> Result<Remote, String> {
        self.remotes
            .read()
            .map_err(|_| "Remote state is unavailable")?
            .iter()
            .find(|remote| remote.id == remote_id)
            .cloned()
            .ok_or_else(|| "Remote not found".into())
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Remote {
    /// Same value for the Drive and Photos remotes that share one card.
    pub(crate) google_group: Option<String>,
    /// Whether the settings that the service needs are present.
    pub(crate) configured: bool,
    /// Name of the section in `rclone.conf`.
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) provider: String,
    pub(crate) provider_label: String,
    pub(crate) mounted: bool,
    pub(crate) used_bytes: Option<u64>,
    pub(crate) total_bytes: Option<u64>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FileEntry {
    pub(crate) id: String,
    pub(crate) remote_id: String,
    pub(crate) path: String,
    pub(crate) name: String,
    pub(crate) is_dir: bool,
    pub(crate) size: u64,
    pub(crate) modified: String,
    pub(crate) cache: CacheState,
}

#[derive(Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CacheState {
    pub(crate) cached: bool,
    pub(crate) offline: bool,
    pub(crate) partial: bool,
}

/// The edge of the screen that holds the tray icon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Edge {
    Left,
    Right,
    Top,
    Bottom,
}

/// In physical pixels.
#[derive(Clone, Copy)]
pub(crate) struct TrayIcon {
    pub(crate) center: (f64, f64),
    pub(crate) size: (f64, f64),
    /// Of the monitor that holds the icon.
    pub(crate) scale: f64,
}

/// Where the tray icon is, and how the window was last placed beside it.
#[derive(Default)]
pub(crate) struct WindowAnchor {
    /// `None` until the system or a click tells where the icon is.
    pub(crate) icon: Option<TrayIcon>,
    /// The person moved the window, so it stays there until it is shown again.
    pub(crate) user_placed: bool,
    /// Together with `ignore_moved_until`, tells Mountlet's own moves from those
    /// of the person.
    pub(crate) last_set_physical: Option<(i32, i32)>,
    pub(crate) ignore_moved_until: Option<Instant>,
    /// Screen edge that holds the tray. Kept while `edge_screen` is the same,
    /// so that the window does not jump between edges.
    pub(crate) edge: Option<Edge>,
    /// The usable area for which `edge` was found.
    pub(crate) edge_screen: [i64; 4],
}

/// Measurements of the page, in logical pixels, from which the native side
/// computes the size and position of the windows.
#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct WindowLayoutRequest {
    pub(crate) mode: String,
    pub(crate) selected_index: usize,
    pub(crate) remote_count: usize,
    pub(crate) browser_items: usize,
    pub(crate) remote_card_top: u32,
    pub(crate) global_search_height: u32,
    pub(crate) browser_search_height: u32,
    pub(crate) remote_chrome_height: u32,
    pub(crate) remote_row_height: u32,
    pub(crate) remote_list_min_height: u32,
    pub(crate) remote_pane_width: u32,
    pub(crate) single_window_width: u32,
    pub(crate) browser_chrome_height: u32,
    pub(crate) browser_row_height: u32,
    pub(crate) browser_width: u32,
    pub(crate) browser_min_height: u32,
    pub(crate) dialog_min_height: u32,
    pub(crate) available_x: f64,
    pub(crate) available_y: f64,
    pub(crate) available_width: f64,
    pub(crate) available_height: f64,
}

/// Remove secrets first with `redact_sensitive_text` if the text can hold any.
pub(crate) fn append_rclone_log(state: &AppState, text: impl Into<String>) {
    if let Ok(mut log) = state.rclone_log.lock() {
        for line in text.into().lines() {
            log.push_back(line.to_string());
        }
        while log.len() > 2_000 {
            log.pop_front();
        }
    }
}

/// Runs `work` on the UI thread and waits for its result.
///
/// For commands that use windows or menus. A synchronous command would block the
/// UI thread, and could deadlock if it then waited for that thread.
pub(crate) async fn run_on_main_async<T, F>(app: tauri::AppHandle, work: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let (sender, receiver) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let _ = sender.send(work());
    })
    .map_err(|error| error.to_string())?;
    receiver
        .await
        .map_err(|_| "The UI thread did not run the request.".into())
}

#[cfg(test)]
mod tests {
    use crate::test_samples::sample_state;

    #[test]
    fn large_folder_is_an_immutable_backend_snapshot() {
        let state = sample_state();
        let folders = state.folders.blocking_read();
        let entries = folders
            .get(&("drive-ehol".into(), "Projects".into()))
            .unwrap();
        assert_eq!(entries.len(), 2500);
        assert_eq!(entries.first().unwrap().name, "Project 0001.txt");
        assert_eq!(entries.last().unwrap().name, "Project 2500.txt");
    }

    #[tokio::test]
    async fn selections_are_constant_size_state_not_folder_rewrites() {
        let state = sample_state();
        let key = ("drive-ehol".to_string(), "Projects".to_string());
        state.selections.write().await.insert(key.clone(), 2499);
        assert_eq!(state.selections.read().await.get(&key), Some(&2499));
        assert_eq!(state.folders.read().await.get(&key).unwrap().len(), 2500);
    }
}
