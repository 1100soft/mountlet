//! Changes that the person makes to files and folders of a remote: create, rename,
//! copy, move, upload and delete.
//!
//! rclone replaces a file that already exists at the destination, without asking.
//! The page must ask first. It also refreshes the folder afterwards.

use crate::app_state::{append_rclone_log, AppState};
use crate::folders::EntryRequest;
use crate::offline_manifest::{has_edits, move_copies, recorded_files, remove_copies};
use crate::rclone_messages::Failure;
use crate::rclone_process::run_rclone;
use crate::remote_paths::checked_remote_path;
use serde::Deserialize;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RenameRequest {
    remote_id: String,
    path: String,
    /// Only the name, without a folder.
    new_name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TransferRequest {
    source_remote_id: String,
    source_path: String,
    destination_remote_id: String,
    /// With the name of the copy, not only its folder.
    destination_path: String,
    move_entry: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UploadRequest {
    remote_id: String,
    destination_path: String,
    local_paths: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateFileRequest {
    remote_id: String,
    path: String,
    contents: String,
}

/// Google Photos takes files only inside an album.
fn gphotos_album_writable(path: &str) -> bool {
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    let first = parts.next();
    first.is_some_and(|part| part.eq_ignore_ascii_case("album")) && parts.next().is_some()
}

#[derive(Clone, Copy)]
enum Change {
    CreateFile,
    CreateFolder,
    Move,
    Delete,
}

/// Google Photos allows few changes. Refuses the others with a reason, which rclone
/// would not give.
fn check_change(provider: &str, path: &str, change: Change) -> Result<(), String> {
    if provider != "gphotos" {
        return Ok(());
    }
    let refusal = match change {
        Change::CreateFile => "Google Photos does not support creating ordinary files.",
        Change::CreateFolder => {
            let path = path.trim_matches('/');
            let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
            if [path, parent]
                .iter()
                .any(|part| part.eq_ignore_ascii_case("album"))
            {
                return Ok(());
            }
            "Albums can be created only inside the album folder."
        }
        _ if gphotos_album_writable(path) => return Ok(()),
        Change::Delete => "Google Photos can remove media only from albums created through rclone.",
        Change::Move => "Google Photos media can be moved only from albums created through rclone.",
    };
    Err(refusal.into())
}

fn provider(state: &AppState, remote_id: &str) -> String {
    state
        .require_remote(remote_id)
        .map(|remote| remote.provider)
        .unwrap_or_default()
}

/// Moves an entry to another path or remote, with its copies on this computer. Each
/// place is a remote ID and a path.
pub(crate) async fn move_item(
    state: &AppState,
    from: (String, String),
    to: (String, String),
) -> Result<(), Failure> {
    let addresses = vec![
        checked_remote_path(&from.0, &from.1)?,
        checked_remote_path(&to.0, &to.1)?,
    ];
    if [&from.1, &to.1]
        .iter()
        .any(|path| path.trim_matches('/').is_empty())
    {
        return Err("The top folder of a remote cannot be moved.".into());
    }
    if !recorded_files(&to.0, &to.1, has_edits)?.is_empty() {
        return Err(format!("The copy of {} on this computer has changes that are not in the cloud yet. Sync it first.", to.1).into());
    }
    change_remote(state, "moveto", addresses).await?;
    tauri::async_runtime::spawn_blocking(move || move_copies((&from.0, &from.1), (&to.0, &to.1)))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| {
            format!("Moved in the cloud, but not the copy on this computer: {error}").into()
        })
}

pub(crate) async fn delete_item(
    state: &AppState,
    remote_id: String,
    path: String,
    is_dir: bool,
) -> Result<(), Failure> {
    let target = checked_remote_path(&remote_id, &path)?;
    let operation = if is_dir { "purge" } else { "deletefile" };
    if path.trim_matches('/').is_empty() {
        return Err("The top folder of a remote cannot be deleted.".into());
    }
    change_remote(state, operation, vec![target]).await?;
    tauri::async_runtime::spawn_blocking(move || remove_copies(&remote_id, &path))
        .await
        .map_err(|error| error.to_string())??;
    Ok(())
}

/// Runs an rclone command on one or two addresses, and notes it in the rclone log.
async fn change_remote(
    state: &AppState,
    operation: &'static str,
    addresses: Vec<String>,
) -> Result<(), Failure> {
    let (rclone, config) = state.rclone_command()?;
    append_rclone_log(state, format!("$ rclone {operation} {}", addresses[0]));
    tauri::async_runtime::spawn_blocking(move || {
        run_rclone(&rclone, &config, operation, &addresses)
    })
    .await
    .map_err(|error| error.to_string())?
    .inspect_err(|failure| append_rclone_log(state, failure.log_text()))
}

#[tauri::command]
pub(crate) async fn rename_entry(
    request: RenameRequest,
    state: tauri::State<'_, AppState>,
) -> Result<(), Failure> {
    let name = request.new_name.trim();
    if name.is_empty() || name.contains('/') || matches!(name, "." | "..") {
        return Err("Enter a valid file or folder name".into());
    }
    let provider = provider(&state, &request.remote_id);
    check_change(&provider, &request.path, Change::Move)?;
    let destination = match request.path.rsplit_once('/') {
        Some((parent, _)) if !parent.is_empty() => format!("{parent}/{name}"),
        _ => name.to_string(),
    };
    let from = (request.remote_id.clone(), request.path);
    move_item(&state, from, (request.remote_id, destination)).await
}

#[tauri::command]
pub(crate) async fn create_folder(
    request: EntryRequest,
    state: tauri::State<'_, AppState>,
) -> Result<(), Failure> {
    let provider = provider(&state, &request.remote_id);
    check_change(&provider, &request.path, Change::CreateFolder)?;
    let target = checked_remote_path(&request.remote_id, &request.path)?;
    change_remote(&state, "mkdir", vec![target]).await
}

#[tauri::command]
pub(crate) async fn create_file(
    request: CreateFileRequest,
    state: tauri::State<'_, AppState>,
) -> Result<(), Failure> {
    if request.path.trim_matches('/').is_empty() || request.contents.len() > 1_000_000 {
        return Err("Enter a valid file name".into());
    }
    let provider = provider(&state, &request.remote_id);
    check_change(&provider, &request.path, Change::CreateFile)?;
    let destination = checked_remote_path(&request.remote_id, &request.path)?;
    let (rclone, config) = state.rclone_command()?;
    tauri::async_runtime::spawn_blocking(move || {
        let path = env::temp_dir().join(format!(
            "mountlet-new-file-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::write(&path, request.contents).map_err(|error| error.to_string())?;
        let result = run_rclone(
            &rclone,
            &config,
            "copyto",
            &[path.as_os_str(), destination.as_ref()],
        );
        let _ = fs::remove_file(path);
        result
    })
    .await
    .map_err(|error| error.to_string())?
    .inspect_err(|failure: &Failure| append_rclone_log(&state, failure.log_text()))
}

#[tauri::command]
pub(crate) async fn delete_entry(
    request: EntryRequest,
    is_dir: bool,
    state: tauri::State<'_, AppState>,
) -> Result<(), Failure> {
    let provider = provider(&state, &request.remote_id);
    check_change(&provider, &request.path, Change::Delete)?;
    delete_item(&state, request.remote_id, request.path, is_dir).await
}

/// Copies or moves an entry, also between two remotes.
#[tauri::command]
pub(crate) async fn transfer_entry(
    request: TransferRequest,
    state: tauri::State<'_, AppState>,
) -> Result<(), Failure> {
    if request.move_entry {
        let provider = provider(&state, &request.source_remote_id);
        check_change(&provider, &request.source_path, Change::Move)?;
    }
    if provider(&state, &request.destination_remote_id) == "gphotos"
        && !gphotos_album_writable(&request.destination_path)
    {
        return Err(
            "Google Photos can receive media only in albums created through rclone.".into(),
        );
    }
    let source = (request.source_remote_id, request.source_path);
    let destination = (request.destination_remote_id, request.destination_path);
    if request.move_entry {
        return move_item(&state, source, destination).await;
    }
    let addresses = vec![
        checked_remote_path(&source.0, &source.1)?,
        checked_remote_path(&destination.0, &destination.1)?,
    ];
    change_remote(&state, "copyto", addresses).await
}

/// Uploads one item after the other. Stops at the first error, and keeps what was
/// uploaded before it.
#[tauri::command]
pub(crate) async fn upload_local_paths(
    request: UploadRequest,
    state: tauri::State<'_, AppState>,
) -> Result<(), Failure> {
    if request.local_paths.is_empty() {
        return Ok(());
    }
    let (rclone, config) = state.rclone_command()?;
    tauri::async_runtime::spawn_blocking(move || {
        for local in request.local_paths {
            let source = PathBuf::from(&local);
            if !source.exists() {
                return Err(format!("Local item does not exist: {local}").into());
            }
            let name = source
                .file_name()
                .and_then(|value| value.to_str())
                .ok_or_else(|| format!("Invalid local filename: {local}"))?;
            let destination = checked_remote_path(
                &request.remote_id,
                &format!("{}/{name}", request.destination_path),
            )?;
            let operation = if source.is_dir() { "copy" } else { "copyto" };
            run_rclone(
                &rclone,
                &config,
                operation,
                &[source.as_os_str(), destination.as_ref()],
            )?;
        }
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?
    .inspect_err(|failure: &Failure| append_rclone_log(&state, failure.log_text()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_photos_albums_are_writable_only_inside_album() {
        assert!(gphotos_album_writable("album/Vacation"));
        assert!(gphotos_album_writable("/album/Vacation/file.jpg"));
        assert!(!gphotos_album_writable("album"));
        assert!(!gphotos_album_writable("media/all/file.jpg"));
        assert!(!gphotos_album_writable(""));
    }

    #[test]
    fn google_photos_allows_changes_only_in_albums() {
        let allowed = |provider, path, change| check_change(provider, path, change).is_ok();
        for change in [
            Change::CreateFile,
            Change::CreateFolder,
            Change::Move,
            Change::Delete,
        ] {
            assert!(allowed("drive", "media/all/a.jpg", change));
            assert!(!allowed("gphotos", "media/all/a.jpg", change));
        }
        assert!(!allowed("gphotos", "album/Trip/a.txt", Change::CreateFile));
        assert!(allowed("gphotos", "album/Trip/a.jpg", Change::Move));
        assert!(allowed("gphotos", "album/Trip/a.jpg", Change::Delete));
        assert!(!allowed("gphotos", "album", Change::Delete));
        for (path, expected) in [
            ("album", true),
            ("/Album/Trip/", true),
            ("album/Trip/Day 1", false),
            ("Trip", false),
        ] {
            assert_eq!(
                allowed("gphotos", path, Change::CreateFolder),
                expected,
                "{path}"
            );
        }
    }
}
