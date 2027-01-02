//! Local copies of remote files: opening a file, dragging it to another program,
//! saving it for offline use, and removing the copies again.
//!
//! People edit these copies in other programs, and `offline_sync.rs` uploads the
//! edits. Until then the copy is the only place that has them.

use crate::app_state::{append_rclone_log, AppState};
use crate::child_process::Command;
use crate::desktop_shell::open_local_path;
use crate::folders::EntryRequest;
use crate::offline_manifest::*;
use crate::offline_sync::forget_snapshots;
use crate::paths::offline_root;
use crate::rclone_messages::Failure;
use crate::rclone_process::run_to_end;
use crate::remote_paths::checked_remote_path;
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExportRequest {
    pub(crate) remote_id: String,
    pub(crate) path: String,
    /// Files that an older version cut or copied have no such mark.
    #[serde(default)]
    pub(crate) is_dir: bool,
}

/// Gets a file or a folder from a remote.
///
/// rclone writes beside the copies, and each file goes to its place at the end. A file that
/// the person edited before or meanwhile stays as it is. `replace` false also leaves the
/// other files that are here already.
fn download(
    rclone: &str,
    config: &Path,
    remote_id: &str,
    path: &str,
    is_dir: bool,
    replace: bool,
) -> Result<Downloaded, Failure> {
    let source = checked_remote_path(remote_id, path)?;
    let destination = offline_copy(remote_id, path)?;
    // In this order, so that an edit is found by one of the two.
    let before = file_stamps(&destination);
    let edited = recorded_files(remote_id, path, has_edits)?;
    let staging = new_staging_folder()?;
    // The name matters, because rclone looks for it beside the copy.
    let arrived = staging.join(destination.file_name().unwrap_or_default());
    let operation = if is_dir { "copy" } else { "copyto" };
    let mut arguments = vec![source.as_ref(), arrived.as_os_str()];
    let present = if is_dir {
        Some(destination.as_path())
    } else {
        destination.parent()
    };
    if let Some(present) = present.filter(|_| destination.exists()) {
        // Files that are the same here need no download.
        arguments.extend(["--compare-dest".as_ref(), present.as_os_str()]);
    }
    let mut command = Command::new(rclone);
    command
        .arg("--config")
        .arg(config)
        .arg(operation)
        .args(arguments)
        // rclone creates no folder in which nothing is new, and would fail to set its time.
        // Not an argument, because older versions do not know it.
        .env("RCLONE_NO_UPDATE_DIR_MODTIME", "true");
    let result = run_to_end(&mut command);
    let mut downloaded = Downloaded::default();
    let mut put_in_place = || -> std::io::Result<()> {
        // rclone creates no folder for an empty one.
        if let Some(folder) = present {
            fs::create_dir_all(folder)?;
        }
        for (inside, _) in file_stamps(&arrived) {
            if result.is_err() && inside.extension().is_some_and(|end| end == "partial") {
                continue;
            }
            let names = inside.iter().map(|name| name.to_string_lossy());
            let path = std::iter::once(path.trim_matches('/').into())
                .chain(names)
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join("/");
            let (from, to) = (below(&arrived, &inside), below(&destination, &inside));
            let state = LocalFile::read(&from).map_err(std::io::Error::other)?;
            if let Some(folder) = to.parent() {
                fs::create_dir_all(folder)?;
            }
            let now = to.metadata().ok().map(|file| file_stamp(&file));
            let untouched = now.as_ref() == before.get(&inside);
            if untouched && (now.is_none() || (replace && !edited.contains(&path))) {
                fs::rename(from, to)?;
            } else {
                downloaded.kept.insert(path.clone());
                if untouched {
                    // Nobody edited it now. Without a record it can be an old version, which
                    // must not look like an edit of the one in the cloud.
                    continue;
                }
            }
            downloaded.files.insert(path, state);
        }
        Ok(())
    };
    let placed = put_in_place();
    let _ = fs::remove_dir_all(&staging);
    // After a failure too, so that the next attempt needs only the other files.
    result?;
    placed.map_err(|error| error.to_string())?;
    // What did not arrive is the same as in the cloud, or has an edit.
    let recorded = recorded_files(remote_id, path, |record, _| is_complete_file(record))?;
    let missing = recorded
        .into_iter()
        .filter(|path| !downloaded.files.contains_key(path));
    downloaded.kept.extend(missing.collect::<Vec<_>>());
    Ok(downloaded)
}

/// `path` itself if `inside` is empty, without a separator at its end.
fn below(path: &Path, inside: &Path) -> PathBuf {
    if inside.as_os_str().is_empty() {
        path.into()
    } else {
        path.join(inside)
    }
}

/// All files of a folder, by their path in it. The path of a single file is empty.
fn file_stamps(path: &Path) -> HashMap<PathBuf, (u64, u64)> {
    let mut found = HashMap::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(inside) = pending.pop() {
        let here = below(path, &inside);
        if here.is_dir() {
            for entry in fs::read_dir(here).into_iter().flatten().flatten() {
                pending.push(inside.join(entry.file_name()));
            }
        } else if let Ok(file) = here.metadata() {
            found.insert(inside, file_stamp(&file));
        }
    }
    found
}

/// On the same drive as the copies, so that a file moves to its place in one step.
fn new_staging_folder() -> Result<PathBuf, String> {
    let root = offline_root()
        .ok_or("Could not resolve offline folder")?
        .join(".incoming");
    // One Mountlet runs at a time, so the others are from a run that was interrupted.
    let own = format!("{}-", std::process::id());
    for entry in fs::read_dir(&root).into_iter().flatten().flatten() {
        if !entry.file_name().to_string_lossy().starts_with(&own) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    let folder = root.join(format!("{own}{:016x}", rand::random::<u64>()));
    fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    Ok(folder)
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
    let destination = offline_copy(remote_id, path)?;
    let edited = recorded_files(remote_id, path, has_edits)?;
    let downloaded = if is_dir || edited.is_empty() {
        download(rclone, config, remote_id, path, is_dir, true)?
    } else {
        Downloaded {
            kept: edited,
            ..Downloaded::default()
        }
    };
    Ok(record_download(
        remote_id,
        path,
        &destination,
        true,
        downloaded,
    )?)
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
    let destination = offline_copy(remote_id, path)?;
    if !has_complete_copy(remote_id, path)? {
        let downloaded = if *is_dir || !destination.exists() {
            download(rclone, config, remote_id, path, *is_dir, false)?
        } else {
            Downloaded {
                kept: recorded_files(remote_id, path, |_, _| true)?,
                ..Downloaded::default()
            }
        };
        record_download(remote_id, path, &destination, false, downloaded)?;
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
    let local = offline_copy(&remote_id, &path)?;
    if local.exists() {
        return Ok(open_local_path(&local)?);
    }
    let Ok((rclone, config)) = state.rclone_command() else {
        return Err("The file is neither mounted nor available locally.".into());
    };
    tauri::async_runtime::spawn_blocking(move || {
        let downloaded = download(&rclone, &config, &remote_id, &path, false, false)?;
        record_download(&remote_id, &path, &local, false, downloaded)?;
        Ok(open_local_path(&local)?)
    })
    .await
    .map_err(|error| error.to_string())?
    .inspect_err(|failure: &Failure| append_rclone_log(&state, failure.log_text()))
}

/// Copies with edits that are not in the cloud yet, for a question before they are
/// removed: of one remote or of all, and only at or below `paths` if there are any.
/// `with_cache` adds those that were not saved for offline use.
#[tauri::command]
pub(crate) async fn unsynced_copies(
    remote_id: Option<String>,
    paths: Option<Vec<String>>,
    with_cache: bool,
) -> Result<Vec<EntryRequest>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        edited_copies(remote_id.as_deref(), paths.as_deref(), with_cache)
    })
    .await
    .map_err(|error| error.to_string())?
}

pub(crate) fn edited_copies(
    remote_id: Option<&str>,
    paths: Option<&[String]>,
    with_cache: bool,
) -> Result<Vec<EntryRequest>, String> {
    let remote_ids = match remote_id {
        Some(id) => vec![id.to_string()],
        None => all_records().keys().cloned().collect(),
    };
    let everything = [String::new()];
    let mut edited = Vec::new();
    for remote_id in remote_ids {
        let mut found = BTreeSet::new();
        for path in paths.unwrap_or(&everything) {
            found.extend(recorded_files(&remote_id, path, |record, copy| {
                (with_cache || is_protected(record)) && has_edits(record, copy)
            })?);
        }
        edited.extend(found.into_iter().map(|path| EntryRequest {
            remote_id: remote_id.clone(),
            path,
        }));
    }
    Ok(edited)
}

/// Removes everything that this computer keeps of a remote, also edits. Files that
/// Mountlet does not know stay, because they may be nowhere else.
pub(crate) fn remove_all_copies(remote_id: &str) -> Result<(), String> {
    remove_copies(remote_id, "")?;
    remove_empty_folders(&offline_folder(remote_id)?);
    forget_snapshots(remote_id);
    Ok(())
}

fn remove_empty_folders(folder: &Path) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        // False for a link, which can lead anywhere.
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove_empty_folders(&entry.path());
        }
    }
    // Fails if something is left in it.
    let _ = fs::remove_dir(folder);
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
