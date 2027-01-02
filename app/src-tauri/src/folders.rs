//! Listing folders for the browser.
//!
//! A folder opens at once with what is known, and rclone refreshes it in the
//! background. The page then gets a `folder-updated` event. Never make a listing
//! wait for rclone, or the browser would stop at every folder.

use crate::app_state::{append_rclone_log, AppState, FileEntry};
use crate::browser_memory::cached_selection_index;
use crate::child_process::Command;
use crate::metadata_index::{indexed_folder, store_indexed_folder};
use crate::offline_manifest::{cache_state, offline_folder, offline_records};
use crate::rclone_messages::{Failure, FailureKind};
use crate::rclone_process::{output_within, ListedEntry};
use crate::remote_paths::checked_remote_path;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;
use tauri::{Emitter, Manager};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FolderSnapshot {
    remote_id: String,
    path: String,
    revision: u64,
    selected_index: usize,
    entries: Vec<FileEntry>,
}

/// A folder, by remote ID and path. The path of the top folder is empty.
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FolderRequest {
    pub(crate) remote_id: String,
    pub(crate) path: String,
}

/// The same for a file or a folder.
#[derive(Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EntryRequest {
    pub(crate) remote_id: String,
    pub(crate) path: String,
}

/// Returns what is known about a folder, and starts a refresh.
///
/// `cached_only` leaves out the refresh. The page uses it to read the result of the
/// last one, which would otherwise start the next.
#[tauri::command]
pub(crate) async fn list_folder(
    request: FolderRequest,
    cached_only: Option<bool>,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<FolderSnapshot, String> {
    let FolderRequest { remote_id, path } = request.clone();
    let key = (remote_id.clone(), path.clone());
    let cached = state.folders.read().await.get(&key).cloned();
    let mut entries = if let Some(entries) = cached {
        entries
    } else {
        let (remote_id, path) = key.clone();
        tauri::async_runtime::spawn_blocking(move || indexed_folder(&remote_id, &path))
            .await
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())?
    };
    // Folder snapshots cache remote metadata, not local availability. External
    // editors can close and trigger a repaint long before the next remote
    // listing, so always derive badges from the manifest and actual files.
    let records = offline_records(&remote_id);
    let local_root = offline_folder(&remote_id).ok();
    for entry in &mut entries {
        entry.cache = cache_state(&records, local_root.as_deref(), &entry.path, entry.is_dir);
    }
    if !cached_only.unwrap_or(false) {
        start_refresh(app, &state, request, file_bytes(&entries));
    }
    let selected_index = state
        .selections
        .read()
        .await
        .get(&key)
        .copied()
        .or_else(|| cached_selection_index(&remote_id, &path))
        .unwrap_or(0);
    Ok(FolderSnapshot {
        remote_id,
        path,
        revision: 1,
        selected_index,
        entries,
    })
}

fn file_bytes(entries: &[FileEntry]) -> u64 {
    entries
        .iter()
        .filter(|entry| !entry.is_dir)
        .map(|entry| entry.size)
        .sum()
}

/// Lists a folder with rclone in the background, unless that is happening already.
///
/// `known_bytes` is the size of the files that the page has now. If it changes, the
/// storage use on the card is out of date too.
fn start_refresh(
    app: tauri::AppHandle,
    state: &AppState,
    request: FolderRequest,
    known_bytes: u64,
) {
    let Ok((rclone, config)) = state.rclone_command() else {
        return;
    };
    let key = (request.remote_id.clone(), request.path.clone());
    let started = state
        .folder_refreshes
        .lock()
        .is_ok_and(|mut pending| begin_refresh(&mut pending, &key));
    if !started {
        return;
    }
    let remote = state.require_remote(&request.remote_id).ok();
    let provider = remote
        .as_ref()
        .map(|remote| remote.provider.clone())
        .unwrap_or_default();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let listed = loop {
            let (remote_id, path) = key.clone();
            let (rclone, config, provider) = (rclone.clone(), config.clone(), provider.clone());
            let listed = tauri::async_runtime::spawn_blocking(move || {
                list_rclone_folder(&rclone, &config, &remote_id, &provider, &path)
            })
            .await;
            // A change can be missing in a listing that started before it.
            let current = listed
                .as_ref()
                .ok()
                .filter(|_| !changed_since(&state, &key));
            if let Some(Ok(entries)) = current {
                let mut folders = state.folders.write().await;
                folders.insert(key.clone(), entries.clone());
                drop(folders);
                if let Some(remote) = remote.clone() {
                    let (path, entries) = (request.path.clone(), entries.clone());
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        store_indexed_folder(&remote, &path, &entries)
                    })
                    .await;
                }
            }
            if end_refresh(&state, &key) {
                break listed;
            }
        };
        match listed {
            Ok(Ok(entries)) => {
                let _ = app.emit("folder-updated", &request);
                if file_bytes(&entries) != known_bytes {
                    let _ = app.emit("remote-usage-dirty", &request.remote_id);
                }
            }
            Ok(Err(failure)) => {
                append_rclone_log(&state, failure.log_text());
                if failure.kind() != Some(FailureKind::OnlyNotices) {
                    let attention = serde_json::json!({
                        "remoteId": request.remote_id,
                        "failure": failure,
                    });
                    let _ = app.emit("remote-attention", attention);
                }
            }
            Err(_) => {}
        }
    });
}

type Refreshes = HashMap<(String, String), bool>;

/// False if the folder is being listed already.
fn begin_refresh(pending: &mut Refreshes, key: &(String, String)) -> bool {
    if pending.contains_key(key) {
        return false;
    }
    pending.insert(key.clone(), false);
    true
}

/// Has to follow every change in a folder, after it is complete.
fn mark_changed(state: &AppState, key: &(String, String)) {
    if let Ok(mut pending) = state.folder_refreshes.lock() {
        if let Some(changed) = pending.get_mut(key) {
            *changed = true;
        }
    }
}

fn changed_since(state: &AppState, key: &(String, String)) -> bool {
    let pending = state.folder_refreshes.lock();
    pending.is_ok_and(|pending| pending.get(key) == Some(&true))
}

/// False if the folder changed meanwhile and has to be listed again.
fn end_refresh(state: &AppState, key: &(String, String)) -> bool {
    let Ok(mut pending) = state.folder_refreshes.lock() else {
        return true;
    };
    if let Some(changed) = pending.get_mut(key).filter(|changed| **changed) {
        *changed = false;
        return false;
    }
    pending.remove(key);
    true
}

/// The date of a Google Photos folder such as `media/by-month/2024/2024-05`, as
/// files in it start their time with.
fn google_photos_date(path: &str) -> Option<&str> {
    match path.split('/').collect::<Vec<_>>()[..] {
        ["media", "by-year", year] => Some(year),
        ["media", "by-month" | "by-day", _, date] => Some(date),
        _ => None,
    }
}

/// Lists a folder: folders first, then by name. The offline marks are not filled in.
pub(crate) fn list_rclone_folder(
    rclone: &str,
    config: &Path,
    remote_id: &str,
    provider: &str,
    path: &str,
) -> Result<Vec<FileEntry>, Failure> {
    let relative = path.trim_matches('/');
    let google_photos = provider == "gphotos";
    // A folder for one date shows the files of that date from `media/all`.
    let date = google_photos_date(relative).filter(|_| google_photos);
    let target = checked_remote_path(remote_id, date.map_or(path, |_| "media/all"))?;
    let in_album = relative.starts_with("album/") || relative.starts_with("feature/");
    let timeout = Duration::from_secs(if google_photos && in_album { 30 } else { 60 });
    let mut command = Command::new(rclone);
    command
        .arg("--config")
        .arg(config)
        .args(["lsjson", &target, "--no-mimetype"]);
    let Some(output) = output_within(&mut command, timeout)? else {
        let seconds = timeout.as_secs();
        return Err(if google_photos {
            format!("Google Photos did not return this virtual folder within {seconds} seconds. Try Google Photos in your browser instead.").into()
        } else {
            Failure::Rclone {
                kind: FailureKind::TimedOut,
                output: format!("Folder listing timed out after {seconds} seconds"),
            }
        });
    };
    if !output.status.success() {
        let failure = Failure::from_rclone(String::from_utf8_lossy(&output.stderr).trim());
        return match failure.kind() {
            Some(FailureKind::TooManyRequests) if google_photos => Err(Failure::Rclone {
                kind: FailureKind::GooglePhotosQuota,
                output: failure.log_text().into(),
            }),
            // This folder can be missing. Show it as empty.
            Some(FailureKind::NotFound)
                if google_photos && relative.eq_ignore_ascii_case("upload") =>
            {
                Ok(Vec::new())
            }
            _ => Err(failure),
        };
    }
    let mut listed: Vec<ListedEntry> =
        serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())?;
    if let Some(date) = date {
        listed.retain(|entry| !entry.is_dir && entry.mod_time.starts_with(date));
    }
    listed.sort_by_cached_key(|entry| (!entry.is_dir, entry.name.to_lowercase()));
    Ok(listed
        .into_iter()
        .map(|entry| {
            let path = if date.is_some() {
                format!("media/all/{}", entry.name)
            } else if path.is_empty() {
                entry.path.clone()
            } else {
                format!("{path}/{}", entry.name)
            };
            entry.into_file_entry(remote_id, path)
        })
        .collect())
}

/// Forgets the listing of a folder after a change or when the person asks for a
/// refresh. The next [`list_folder`] still starts with the search index.
#[tauri::command]
pub(crate) async fn invalidate_folder(
    request: FolderRequest,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        use crate::remote_paths::{path_is_mounted, remote_mount_path, remote_source};
        let remote_id = request.remote_id.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            if let Ok(path) = remote_mount_path(&remote_id) {
                if path_is_mounted(&path) {
                    // A mount forgets its own listings on this signal. File managers
                    // then see the change too.
                    let _ = crate::mounts::signal_mount(&remote_source(&remote_id), &path, "-HUP");
                }
            }
        })
        .await;
    }
    let key = (request.remote_id, request.path);
    mark_changed(&state, &key);
    state.folders.write().await.remove(&key);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_during_a_refresh_leads_to_another_one() {
        let state = AppState::default();
        let key = ("drive".to_string(), "docs".to_string());
        let begin = || begin_refresh(&mut state.folder_refreshes.lock().unwrap(), &key);
        // Without a refresh there is nothing to repeat.
        mark_changed(&state, &key);
        assert!(begin() && !begin());
        assert!(!changed_since(&state, &key));
        mark_changed(&state, &key);
        assert!(changed_since(&state, &key));
        assert!(!end_refresh(&state, &key));
        // The second listing started after the change.
        assert!(!changed_since(&state, &key) && !begin());
        assert!(end_refresh(&state, &key));
        assert!(begin());
    }

    #[test]
    fn date_folders_of_google_photos_are_recognized() {
        for (path, date) in [
            ("media/by-year/2024", Some("2024")),
            ("media/by-month/2024/2024-05", Some("2024-05")),
            ("media/by-day/2024/2024-05-06", Some("2024-05-06")),
            ("media/by-year", None),
            ("media/by-month/2024", None),
            ("media/all", None),
            ("album/by-year/2024", None),
            ("", None),
        ] {
            assert_eq!(google_photos_date(path), date, "{path}");
        }
    }
}
