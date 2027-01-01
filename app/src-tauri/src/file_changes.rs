//! Changes that the person makes to files and folders of a remote: create, rename,
//! copy, move, upload and delete.
//!
//! rclone replaces a file that already exists at the destination, without asking.
//! [`transfer_entries`] and [`upload_local_paths`] therefore report names that are
//! taken, and the page asks. For the other changes the page looks at its list first.
//! The page also refreshes the folder afterwards.

use crate::app_state::{append_rclone_log, AppState};
use crate::folders::{list_rclone_folder, EntryRequest};
use crate::offline_files::ExportRequest;
use crate::offline_manifest::{has_edits, is_within, move_copies, recorded_files, remove_copies};
use crate::rclone_messages::{Failure, FailureKind};
use crate::rclone_process::run_rclone;
use crate::remote_paths::checked_remote_path;
use serde::Deserialize;
use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RenameRequest {
    remote_id: String,
    path: String,
    /// Only the name, without a folder.
    new_name: String,
}

/// What happens to items whose names are taken at the destination.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum SameName {
    /// Change nothing, also not the other items, and report the names.
    Ask,
    /// Replace files. Folders are merged.
    Overwrite,
    /// Give the new item another name.
    KeepBoth,
}

/// `remote_id` and `path` are the folder to copy or move to.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TransferRequest {
    pub(crate) remote_id: String,
    pub(crate) path: String,
    pub(crate) entries: Vec<ExportRequest>,
    pub(crate) move_entries: bool,
    pub(crate) same_name: SameName,
}

/// `remote_id` and `path` are the folder to upload to.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UploadRequest {
    pub(crate) remote_id: String,
    pub(crate) path: String,
    pub(crate) local_paths: Vec<String>,
    pub(crate) same_name: SameName,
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

/// An item that is about to arrive in a folder.
struct Incoming {
    name: String,
    is_dir: bool,
    /// A copy within its own folder. It can only be a second one.
    is_here: bool,
}

/// `notes.txt` becomes `notes (2).txt`.
fn numbered_name(name: &str, is_dir: bool, number: usize) -> String {
    match name.rsplit_once('.') {
        Some((stem, suffix)) if !is_dir && !stem.is_empty() => {
            format!("{stem} ({number}).{suffix}")
        }
        _ => format!("{name} ({number})"),
    }
}

/// The names that the items get, in the same order. With [`SameName::Ask`], an error
/// with the names that are taken.
///
/// Two items of one batch never get the same name, whatever the person chose: the
/// second would replace the first. Upper and lower case count as equal, because they
/// are for many services.
fn choose_names(
    items: &[Incoming],
    existing: impl IntoIterator<Item = String>,
    same_name: SameName,
) -> Result<Vec<String>, Vec<String>> {
    let existing: HashSet<String> = existing
        .into_iter()
        .map(|name| name.to_lowercase())
        .collect();
    let exists = |name: &str| existing.contains(&name.to_lowercase());
    if same_name == SameName::Ask {
        let taken = items
            .iter()
            .filter(|item| !item.is_here && exists(&item.name))
            .map(|item| item.name.clone())
            .collect::<Vec<_>>();
        if !taken.is_empty() {
            return Err(taken);
        }
    }
    let mut given = HashSet::new();
    let names = items.iter().map(|item| {
        let replaces = same_name == SameName::Overwrite && !item.is_here;
        let mut name = item.name.clone();
        let mut number = 2;
        while given.contains(&name.to_lowercase())
            || (exists(&name) && !(replaces && name == item.name))
        {
            name = numbered_name(&item.name, item.is_dir, number);
            number += 1;
        }
        given.insert(name.to_lowercase());
        name
    });
    Ok(names.collect())
}

/// Lists the destination now, because the page may show an old state of it or none,
/// and chooses the names.
async fn names_at_destination(
    state: &AppState,
    remote_id: &str,
    folder: &str,
    items: Vec<Incoming>,
    same_name: SameName,
) -> Result<Result<Vec<String>, Vec<String>>, Failure> {
    let (rclone, config) = state.rclone_command()?;
    let provider = provider(state, remote_id);
    let (remote_id, folder) = (remote_id.to_string(), folder.to_string());
    let listed = tauri::async_runtime::spawn_blocking(move || {
        list_rclone_folder(&rclone, &config, &remote_id, &provider, &folder)
    })
    .await
    .map_err(|error| error.to_string())?;
    let existing = match listed {
        Ok(entries) => entries,
        // Some services know a folder only once it holds a file.
        Err(failure) if failure.kind() == Some(FailureKind::NotFound) => Vec::new(),
        Err(failure) => {
            append_rclone_log(state, failure.log_text());
            return Err(failure);
        }
    };
    let existing = existing.into_iter().map(|entry| entry.name);
    Ok(choose_names(&items, existing, same_name))
}

/// Copies or moves entries into a folder, also between two remotes. Returns the names
/// that are taken there, and has then changed nothing.
#[tauri::command]
pub(crate) async fn transfer_entries(
    request: TransferRequest,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<String>, Failure> {
    transfer(&state, request).await
}

/// Handles one entry after the other. Stops at the first error, and keeps what was done
/// before it.
pub(crate) async fn transfer(
    state: &AppState,
    request: TransferRequest,
) -> Result<Vec<String>, Failure> {
    let folder = request.path.trim_matches('/');
    let mut sources = Vec::new();
    let mut items = Vec::new();
    for entry in request.entries {
        let path = entry.path.trim_matches('/').to_string();
        let (parent, name) = path.rsplit_once('/').unwrap_or(("", &path));
        if name.is_empty() {
            return Err("The top folder of a remote cannot be copied or moved.".into());
        }
        let same_remote = entry.remote_id == request.remote_id;
        if same_remote && entry.is_dir && is_within(folder, &path) {
            return Err(format!("The folder {name} cannot be copied or moved into itself.").into());
        }
        let is_here = same_remote && parent == folder;
        if request.move_entries {
            if is_here {
                continue;
            }
            check_change(&provider(state, &entry.remote_id), &path, Change::Move)?;
        }
        items.push(Incoming {
            name: name.into(),
            is_dir: entry.is_dir,
            is_here,
        });
        sources.push((entry.remote_id, path));
    }
    let destination = |name: &str| format!("{folder}/{name}").trim_matches('/').to_string();
    if provider(state, &request.remote_id) == "gphotos"
        && !items
            .iter()
            .all(|item| gphotos_album_writable(&destination(&item.name)))
    {
        return Err(
            "Google Photos can receive media only in albums created through rclone.".into(),
        );
    }
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let names =
        match names_at_destination(state, &request.remote_id, folder, items, request.same_name)
            .await?
        {
            Ok(names) => names,
            Err(taken) => return Ok(taken),
        };
    for (source, name) in sources.into_iter().zip(names) {
        let target = (request.remote_id.clone(), destination(&name));
        if request.move_entries {
            move_item(state, source, target).await?;
        } else {
            let addresses = vec![
                checked_remote_path(&source.0, &source.1)?,
                checked_remote_path(&target.0, &target.1)?,
            ];
            change_remote(state, "copyto", addresses).await?;
        }
    }
    Ok(Vec::new())
}

/// Uploads files and folders of this computer into a folder. Returns the names that are
/// taken there, and has then changed nothing.
#[tauri::command]
pub(crate) async fn upload_local_paths(
    request: UploadRequest,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<String>, Failure> {
    upload(&state, request).await
}

/// Uploads one item after the other. Stops at the first error, and keeps what was
/// uploaded before it.
pub(crate) async fn upload(
    state: &AppState,
    request: UploadRequest,
) -> Result<Vec<String>, Failure> {
    let mut items = Vec::new();
    for local in &request.local_paths {
        let source = Path::new(local);
        if !source.exists() {
            return Err(format!("Local item does not exist: {local}").into());
        }
        let name = source
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| format!("Invalid local filename: {local}"))?;
        items.push(Incoming {
            name: name.into(),
            is_dir: source.is_dir(),
            is_here: false,
        });
    }
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let UploadRequest {
        remote_id,
        path,
        local_paths,
        same_name,
    } = request;
    let names = match names_at_destination(state, &remote_id, &path, items, same_name).await? {
        Ok(names) => names,
        Err(taken) => return Ok(taken),
    };
    let (rclone, config) = state.rclone_command()?;
    tauri::async_runtime::spawn_blocking(move || {
        for (local, name) in local_paths.into_iter().zip(names) {
            let source = PathBuf::from(local);
            let destination = checked_remote_path(&remote_id, &format!("{path}/{name}"))?;
            let operation = if source.is_dir() { "copy" } else { "copyto" };
            run_rclone(
                &rclone,
                &config,
                operation,
                &[source.as_os_str(), destination.as_ref()],
            )?;
        }
        Ok(Vec::new())
    })
    .await
    .map_err(|error| error.to_string())?
    .inspect_err(|failure: &Failure| append_rclone_log(state, failure.log_text()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_are_taken_are_reported_replaced_or_numbered() {
        let item = |name: &str, is_dir, is_here| Incoming {
            name: name.into(),
            is_dir,
            is_here,
        };
        let choose = |items: &[Incoming], existing: &[&str], same_name| {
            choose_names(
                items,
                existing.iter().map(|name| name.to_string()),
                same_name,
            )
        };
        let names =
            |names: &[&str]| -> Vec<String> { names.iter().map(|name| name.to_string()).collect() };
        use SameName::*;

        let items = [
            item("Notes.txt", false, false),
            item("v1.2", true, false),
            item(".env", false, false),
            item("new.txt", false, false),
        ];
        let existing = ["notes.txt", "notes (2).txt", "v1.2", ".env"];
        assert_eq!(
            choose(&items, &existing, Ask),
            Err(names(&["Notes.txt", "v1.2", ".env"]))
        );
        assert_eq!(
            choose(&items, &existing, Overwrite),
            Ok(names(&["Notes.txt", "v1.2", ".env", "new.txt"]))
        );
        assert_eq!(
            choose(&items, &existing, KeepBoth),
            Ok(names(&["Notes (3).txt", "v1.2 (2)", ".env (2)", "new.txt"]))
        );

        // From two folders of this computer.
        let twice = [item("a.txt", false, false), item("a.txt", false, false)];
        for same_name in [Ask, Overwrite, KeepBoth] {
            assert_eq!(
                choose(&twice, &[], same_name),
                Ok(names(&["a.txt", "a (2).txt"]))
            );
        }
        // Copied into its own folder.
        for same_name in [Ask, Overwrite, KeepBoth] {
            assert_eq!(
                choose(&[item("a.txt", false, true)], &["a.txt"], same_name),
                Ok(names(&["a (2).txt"]))
            );
        }
    }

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
