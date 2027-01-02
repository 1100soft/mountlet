//! Keeps local copies and the cloud equal.
//!
//! Both sides are compared with the baseline, the content that they last had in
//! common. If only one side changed, it replaces the other. If both changed, the
//! person decides, and nothing is replaced before that.
//!
//! The page starts a sync when it finds an edited copy (it looks every two
//! seconds), when a listing shows a changed file, or when the person asks for it.

use crate::app_state::{append_rclone_log, AppState};
use crate::offline_manifest::*;
use crate::paths::{mount_slug, offline_root};
use crate::rclone_messages::{Failure, FailureKind};
use crate::rclone_process::run_rclone;
use crate::remote_paths::checked_remote_path;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

/// A file that changed on both sides. The times are in seconds since 1970.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OfflineConflict {
    pub(crate) remote_id: String,
    pub(crate) path: String,
    pub(crate) local_modified: i64,
    pub(crate) cloud_modified: i64,
}

/// One entry of a listing that the page shows.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RemoteMetadataEntry {
    pub(crate) path: String,
    pub(crate) size: u64,
    pub(crate) modified: String,
}

/// Files that a listing shows with another size or time than before, so that the page
/// syncs them. `accept` stores the new values. The page passes it after the sync.
#[tauri::command]
pub(crate) async fn detect_remote_cache_changes(
    remote_id: String,
    entries: Vec<RemoteMetadataEntry>,
    accept: bool,
) -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(move || cloud_changes(&remote_id, entries, accept))
        .await
        .map_err(|error| error.to_string())?
}

pub(crate) fn cloud_changes(
    remote_id: &str,
    entries: Vec<RemoteMetadataEntry>,
    accept: bool,
) -> Result<Vec<String>, String> {
    edit_manifest(|remotes| {
        let mut changed = Vec::new();
        let Some(records) = remotes.get_mut(remote_id).and_then(Value::as_object_mut) else {
            return Ok(changed);
        };
        for entry in entries {
            let Some(record) = records.get_mut(&entry.path) else {
                continue;
            };
            if !is_complete_file(record) {
                continue;
            }
            let Some(record) = record.as_object_mut() else {
                continue;
            };
            let old_size = record.get("remote_size").and_then(Value::as_u64);
            let old_modified = record.get("remote_modified").and_then(Value::as_str);
            let is_new = old_size.is_none();
            if !is_new
                && (old_size != Some(entry.size) || old_modified != Some(entry.modified.as_str()))
            {
                changed.push(entry.path);
            }
            if accept || is_new {
                record.insert("remote_size".into(), entry.size.into());
                record.insert("remote_modified".into(), entry.modified.into());
            }
        }
        Ok(changed)
    })
}

/// Remotes with a copy that was edited on this computer. Leaves out files for some time after
/// they could not be synced.
#[tauri::command]
pub(crate) async fn changed_offline_remotes() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(edited_remotes)
        .await
        .map_err(|error| error.to_string())?
}

/// A file that could not be synced.
struct Retry {
    after: Instant,
    wait: Duration,
    /// An edit since then is a reason to try again at once.
    stamp: Option<(u64, u64)>,
}

/// By remote and path. The page looks for edits every two seconds, and would otherwise start
/// rclone each time for a file that cannot be synced.
static RETRIES: Mutex<BTreeMap<(String, String), Retry>> = Mutex::new(BTreeMap::new());

fn stamp(local: &Path) -> Option<(u64, u64)> {
    local.metadata().ok().map(|metadata| file_stamp(&metadata))
}

/// Waits for 10 seconds at first, and up to 5 minutes after more failures.
fn note_result(remote_id: &str, path: &str, local: &Path, failed: bool) {
    let Ok(mut retries) = RETRIES.lock() else {
        return;
    };
    let key = (remote_id.to_string(), path.to_string());
    let last = retries.remove(&key);
    if failed {
        let wait = last.map_or(10, |last| (last.wait.as_secs() * 2).min(300));
        let wait = Duration::from_secs(wait);
        let after = Instant::now() + wait;
        let stamp = stamp(local);
        retries.insert(key, Retry { after, wait, stamp });
    }
}

fn has_to_wait(remote_id: &str, path: &str, local: &Path) -> bool {
    let key = (remote_id.to_string(), path.to_string());
    RETRIES.lock().is_ok_and(|retries| {
        retries
            .get(&key)
            .is_some_and(|retry| Instant::now() < retry.after && retry.stamp == stamp(local))
    })
}

pub(crate) fn edited_remotes() -> Result<Vec<String>, String> {
    let mut edited = Vec::new();
    for (remote_id, records) in all_records() {
        let root = offline_folder(&remote_id)?;
        let is_edited = |(path, record): (&String, &Value)| {
            is_complete_file(record)
                && root
                    .join(path)
                    .metadata()
                    .is_ok_and(|metadata| offline_record_changed(record, &metadata))
                && !has_to_wait(&remote_id, path, &root.join(path))
        };
        if records.as_object().into_iter().flatten().any(is_edited) {
            edited.push(remote_id);
        }
    }
    Ok(edited)
}

/// The result of a sync for the page. Both can be there: a file that cannot be synced must
/// not hide a conflict of another one.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SyncReport {
    conflicts: Vec<OfflineConflict>,
    failure: Option<Failure>,
}

/// Syncs all copies of a remote.
#[tauri::command]
pub(crate) async fn sync_offline(
    remote_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<SyncReport, Failure> {
    /// The background sync tries again and again. Without this, one failing file would fill
    /// the log and push out everything else.
    static LAST_LOGGED: Mutex<Option<String>> = Mutex::new(None);

    checked_remote_path(&remote_id, "")?;
    let (rclone, config) = state.rclone_command()?;
    let synced =
        tauri::async_runtime::spawn_blocking(move || sync_remote(&rclone, &config, &remote_id))
            .await
            .map_err(|error| error.to_string())??;
    let failure = synced.failure();
    if let Ok(mut last) = LAST_LOGGED.lock() {
        let message = failure
            .as_ref()
            .map(|failure| failure.message().to_string());
        if message.is_some() && *last != message {
            append_rclone_log(&state, synced.log_text());
        }
        *last = message;
    }
    Ok(SyncReport {
        conflicts: synced.conflicts,
        failure,
    })
}

/// What a sync left to do.
#[derive(Default)]
pub(crate) struct Synced {
    pub(crate) conflicts: Vec<OfflineConflict>,
    /// Files that could not be synced, by path.
    pub(crate) failures: Vec<(String, Failure)>,
}

impl Synced {
    /// One failure for all files. A missing sign-in stops every file, so the page is
    /// told about that rather than about one file.
    fn failure(&self) -> Option<Failure> {
        let (path, first) = self.failures.first()?;
        let sign_in = self
            .failures
            .iter()
            .find(|(_, failure)| failure.kind() == Some(FailureKind::SignInRequired));
        if let Some((_, failure)) = sign_in {
            return Some(failure.clone());
        }
        let files = match self.failures.len() {
            1 => path.clone(),
            count => format!("{path} and {} more", count - 1),
        };
        Some(format!("Could not sync {files}. {}", first.message()).into())
    }

    fn log_text(&self) -> String {
        let lines = self.failures.iter();
        lines
            .map(|(path, failure)| format!("Could not sync {path}: {}", failure.log_text()))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub(crate) fn sync_remote(rclone: &str, config: &Path, remote_id: &str) -> Result<Synced, Failure> {
    let root = offline_folder(remote_id)?;
    let mut synced = Synced::default();
    for (path, record) in offline_records(remote_id) {
        let local = root.join(&path);
        if !is_complete_file(&record) || !local.is_file() {
            continue;
        }
        let baseline = record.get("local_sha256").and_then(Value::as_str);
        let result = sync_file(rclone, config, remote_id, &path, baseline, &local);
        note_result(remote_id, &path, &local, result.is_err());
        match result {
            Ok(conflict) => synced.conflicts.extend(conflict),
            // One file must not keep the others from being synced.
            Err(failure) => synced.failures.push((path, failure)),
        }
    }
    Ok(synced)
}

fn sync_file(
    rclone: &str,
    config: &Path,
    remote_id: &str,
    path: &str,
    baseline: Option<&str>,
    local: &Path,
) -> Result<Option<OfflineConflict>, Failure> {
    let Some(baseline) = baseline.filter(|hash| !hash.is_empty()) else {
        // Nothing to compare with yet. From now on, edits are found.
        update_baseline(remote_id, path, &LocalFile::read(local)?)?;
        return Ok(None);
    };
    let source = checked_remote_path(remote_id, path)?;
    let cloud = cloud_snapshot(remote_id, path)?;
    if let Some(parent) = cloud.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    run_rclone(
        rclone,
        config,
        "copyto",
        &[source.as_ref(), cloud.as_os_str()],
    )?;
    let cloud_hash = file_sha256(&cloud)?;
    // Only now, because the person can edit the file while the other version arrives.
    let mut state = LocalFile::read(local)?;
    match (state.sha256 != baseline, cloud_hash != baseline) {
        (false, true) => {
            fs::copy(&cloud, local).map_err(|error| error.to_string())?;
            state = LocalFile::read(local)?;
        }
        (true, false) => {
            run_rclone(
                rclone,
                config,
                "copyto",
                &[local.as_os_str(), source.as_ref()],
            )?;
        }
        (true, true) if state.sha256 != cloud_hash => {
            // The snapshot stays for `resolve_offline_conflict`.
            return Ok(Some(OfflineConflict {
                remote_id: remote_id.into(),
                path: path.into(),
                local_modified: modified_seconds(local),
                cloud_modified: modified_seconds(&cloud),
            }));
        }
        _ => {
            let _ = fs::remove_file(&cloud);
        }
    }
    update_baseline(remote_id, path, &state)?;
    Ok(None)
}

/// Where a sync puts the version from the cloud, to compare it.
fn cloud_snapshot(remote_id: &str, path: &str) -> Result<PathBuf, String> {
    Ok(offline_root()
        .ok_or("Could not resolve offline folder")?
        .join(".current")
        .join(mount_slug(remote_id))
        .join(path))
}

/// For a remote that is deleted.
pub(crate) fn forget_snapshots(remote_id: &str) {
    if let Ok(folder) = cloud_snapshot(remote_id, "") {
        let _ = fs::remove_dir_all(folder);
    }
}

fn modified_seconds(path: &Path) -> i64 {
    path.metadata()
        .ok()
        .and_then(|metadata| metadata.modified().ok())
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|time| time.as_secs() as i64)
        .unwrap_or(0)
}

/// Ends a conflict as the person chose: `newer`, `older` or `keep_both`.
#[tauri::command]
pub(crate) async fn resolve_offline_conflict(
    conflict: OfflineConflict,
    choice: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), Failure> {
    let (rclone, config) = state.rclone_command()?;
    tauri::async_runtime::spawn_blocking(move || resolve(&rclone, &config, &conflict, &choice))
        .await
        .map_err(|error| error.to_string())?
        .inspect_err(|failure| append_rclone_log(&state, failure.log_text()))
}

pub(crate) fn resolve(
    rclone: &str,
    config: &Path,
    conflict: &OfflineConflict,
    choice: &str,
) -> Result<(), Failure> {
    let OfflineConflict {
        remote_id, path, ..
    } = conflict;
    let local_is_newer = conflict.local_modified >= conflict.cloud_modified;
    // Where the local version goes. `None`: the version from the cloud replaces it.
    let upload_to = match choice {
        "newer" => local_is_newer.then(|| path.clone()),
        "older" => (!local_is_newer).then(|| path.clone()),
        "keep_both" => Some(copy_name(path)),
        _ => return Err("Unknown offline conflict choice".into()),
    };
    let local = offline_copy(remote_id, path)?;
    let cloud = cloud_snapshot(remote_id, path)?;
    if !local.is_file() || !cloud.is_file() {
        return Err("The conflict copies are no longer available".into());
    }
    let mut state = LocalFile::read(&local)?;
    if let Some(destination) = &upload_to {
        let destination = checked_remote_path(remote_id, destination)?;
        run_rclone(
            rclone,
            config,
            "copyto",
            &[local.as_os_str(), destination.as_ref()],
        )?;
    }
    if upload_to.as_ref() != Some(path) {
        if file_sha256(&local)? != state.sha256 {
            return Err("The file was edited meanwhile. Choose again.".into());
        }
        fs::copy(&cloud, &local).map_err(|error| error.to_string())?;
        state = LocalFile::read(&local)?;
    }
    update_baseline(remote_id, path, &state)?;
    let _ = fs::remove_file(cloud);
    Ok(())
}

/// `a/notes.txt` becomes `a/notes (Mountlet offline 1790000000).txt`.
fn copy_name(path: &str) -> String {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let (stem, suffix) = name
        .rsplit_once('.')
        .map_or((name, String::new()), |(stem, suffix)| {
            (stem, format!(".{suffix}"))
        });
    let folder = if folder.is_empty() {
        String::new()
    } else {
        format!("{folder}/")
    };
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    format!("{folder}{stem} (Mountlet offline {now}){suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_failure_names_a_file_unless_signing_in_would_help() {
        let failed = |outputs: &[&str]| Synced {
            failures: outputs
                .iter()
                .enumerate()
                .map(|(index, output)| (format!("{index}.txt"), Failure::from_rclone(*output)))
                .collect(),
            ..Synced::default()
        };
        assert_eq!(failed(&[]).failure(), None);
        let missing = "ERROR : object not found";
        let one = failed(&[missing]).failure().unwrap();
        assert!(one.message().starts_with("Could not sync 0.txt. The file"));
        let several = failed(&[missing, missing, missing]);
        let message = several.failure().unwrap().message().to_string();
        assert!(message.starts_with("Could not sync 0.txt and 2 more. The file"));
        assert_eq!(several.log_text().lines().count(), 3);
        let signed_out = failed(&[missing, "ERROR : empty token"]).failure().unwrap();
        assert_eq!(signed_out.kind(), Some(FailureKind::SignInRequired));
    }

    #[test]
    fn conflict_copy_keeps_folder_and_extension() {
        for (path, start, end) in [
            (
                "a/b/notes.old.txt",
                "a/b/notes.old (Mountlet offline ",
                ").txt",
            ),
            ("README", "README (Mountlet offline ", ")"),
        ] {
            let name = copy_name(path);
            assert!(name.starts_with(start) && name.ends_with(end), "{name}");
        }
    }
}
