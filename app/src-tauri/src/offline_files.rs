//! Local copies of remote files: opening a file, dragging it to another program,
//! saving it for offline use, and removing the copies again.
//!
//! People edit these copies in other programs, and `offline_sync.rs` uploads the
//! edits. Until then the copy is the only place that has them.

use crate::app_state::{append_rclone_log, AppState};
use crate::desktop_shell::open_local_path;
use crate::folders::EntryRequest;
use crate::offline_manifest::*;
use crate::rclone_messages::Failure;
use crate::rclone_process::run_rclone;
use crate::remote_paths::checked_remote_path;
use serde::Deserialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExportRequest {
    pub(crate) remote_id: String,
    pub(crate) path: String,
    pub(crate) is_dir: bool,
}

/// Where the copy of a file or folder is, or would be.
fn local_copy(remote_id: &str, path: &str) -> Result<PathBuf, String> {
    Ok(offline_folder(remote_id)?.join(path))
}

/// Copies a file or a folder from a remote to this computer. `keep_existing` skips the
/// files of a folder that are here already.
fn download(
    rclone: &str,
    config: &Path,
    source: &str,
    destination: &Path,
    is_dir: bool,
    keep_existing: bool,
) -> Result<(), Failure> {
    // rclone creates no folder for an empty one.
    let folder = if is_dir {
        Some(destination)
    } else {
        destination.parent()
    };
    if let Some(folder) = folder {
        fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let operation = if is_dir { "copy" } else { "copyto" };
    let mut arguments = vec![source.as_ref(), destination.as_os_str()];
    if keep_existing {
        arguments.insert(0, "--ignore-existing".as_ref());
    }
    run_rclone(rclone, config, operation, &arguments)
}

/// Saves a file or a folder for offline use.
#[tauri::command]
pub(crate) async fn make_offline(
    request: EntryRequest,
    is_dir: bool,
    state: tauri::State<'_, AppState>,
) -> Result<(), Failure> {
    let (rclone, config) = state.rclone_command()?;
    tauri::async_runtime::spawn_blocking(move || {
        save_offline(&rclone, &config, &request.remote_id, &request.path, is_dir)
    })
    .await
    .map_err(|error| error.to_string())?
    .inspect_err(|failure| append_rclone_log(&state, failure.log_text()))
}

pub(crate) fn save_offline(
    rclone: &str,
    config: &Path,
    remote_id: &str,
    path: &str,
    is_dir: bool,
) -> Result<(), Failure> {
    let source = checked_remote_path(remote_id, path)?;
    let destination = local_copy(remote_id, path)?;
    let mut kept = recorded_files(remote_id, path, has_edits)?;
    if kept.is_empty() {
        download(rclone, config, &source, &destination, is_dir, false)?;
    } else if is_dir {
        // A download would replace the edits. The next sync brings the other files up
        // to date.
        kept = recorded_files(remote_id, path, |_, _| true)?;
        download(rclone, config, &source, &destination, is_dir, true)?;
    }
    Ok(record_download(remote_id, path, &destination, true, &kept)?)
}

/// Makes sure that entries are on this computer, and returns the paths of the copies
/// for another program to read.
#[tauri::command]
pub(crate) async fn materialize_entries_for_drag(
    requests: Vec<ExportRequest>,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<String>, Failure> {
    let (rclone, config) = state.rclone_command()?;
    tauri::async_runtime::spawn_blocking(move || {
        requests
            .iter()
            .map(|request| prepare_drag(&rclone, &config, request))
            .collect::<Result<Vec<_>, _>>()
    })
    .await
    .map_err(|error| error.to_string())?
    .inspect_err(|failure| append_rclone_log(&state, failure.log_text()))
}

pub(crate) fn prepare_drag(
    rclone: &str,
    config: &Path,
    request: &ExportRequest,
) -> Result<String, Failure> {
    let ExportRequest {
        remote_id,
        path,
        is_dir,
    } = request;
    let source = checked_remote_path(remote_id, path)?;
    let destination = local_copy(remote_id, path)?;
    if !has_complete_copy(remote_id, path)? {
        let kept = recorded_files(remote_id, path, |_, _| true)?;
        if *is_dir || !destination.exists() {
            download(rclone, config, &source, &destination, *is_dir, *is_dir)?;
        }
        record_download(remote_id, path, &destination, false, &kept)?;
    }
    Ok(destination.to_string_lossy().into_owned())
}

/// Opens a file with the program that the system uses for it. Downloads it first if
/// there is no local copy.
#[tauri::command]
pub(crate) async fn open_entry(
    request: EntryRequest,
    state: tauri::State<'_, AppState>,
) -> Result<(), Failure> {
    let EntryRequest { remote_id, path } = request;
    let local = local_copy(&remote_id, &path)?;
    if local.exists() {
        return Ok(open_local_path(&local)?);
    }
    let Ok((rclone, config)) = state.rclone_command() else {
        return Err("The file is neither mounted nor available locally.".into());
    };
    let source = checked_remote_path(&remote_id, &path)?;
    tauri::async_runtime::spawn_blocking(move || {
        download(&rclone, &config, &source, &local, false, false)?;
        record_download(&remote_id, &path, &local, false, &HashSet::new())?;
        Ok(open_local_path(&local)?)
    })
    .await
    .map_err(|error| error.to_string())?
    .inspect_err(|failure: &Failure| append_rclone_log(&state, failure.log_text()))
}

#[tauri::command]
pub(crate) async fn remove_offline(request: EntryRequest) -> Result<(), String> {
    checked_remote_path(&request.remote_id, &request.path)?;
    run_removal(move || remove_protected(Some(&request.remote_id), Some(&request.path)))
        .await
        .map(|_| ())
}

#[tauri::command]
pub(crate) async fn remove_all_offline(remote_id: Option<String>) -> Result<usize, String> {
    run_removal(move || remove_protected(remote_id.as_deref(), None)).await
}

#[tauri::command]
pub(crate) async fn clear_cache(
    remote_id: Option<String>,
    path: Option<String>,
) -> Result<usize, String> {
    if path.is_some() && remote_id.is_none() {
        return Err("A remote is required when clearing one path".into());
    }
    run_removal(move || clear_cached(remote_id.as_deref(), path.as_deref())).await
}

async fn run_removal(
    work: impl FnOnce() -> Result<usize, String> + Send + 'static,
) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())?
}
