//! The list of local copies, `offline_manifest.json`: which files and folders of
//! each remote are on this computer, in `<base>/offline/<slug>`.
//!
//! A record that is `protected` was saved for offline use. The others are the
//! cache that opening a file leaves behind.
//!
//! `local_sha256` is the baseline: the content that the computer and the cloud last
//! had in common. The sync compares both sides with it. Never take it from a file
//! whose edits are not uploaded. The next sync would then take the cloud for the
//! newer side and overwrite them.

use crate::app_state::CacheState;
use crate::json_file::write_json;
use crate::paths::{home_relative, mount_slug, offline_root};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::SystemTime;

/// Records by path in the remote.
pub(crate) type Records = serde_json::Map<String, Value>;

/// Held while the file is read, changed and written. Two changes at once would lose
/// one of them.
static CHANGES: Mutex<()> = Mutex::new(());

pub(crate) fn offline_manifest_path() -> Option<PathBuf> {
    home_relative(&[".local", "state", "mountlet", "offline_manifest.json"])
}

fn empty_manifest() -> Value {
    json!({"version": 1, "remotes": {}})
}

fn read_manifest(path: &Path) -> Result<Value, String> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).map_err(|error| error.to_string()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(empty_manifest()),
        Err(error) => Err(error.to_string()),
    }
}

/// Changes the records of all remotes, by remote ID. Writes the file only if
/// something changed.
///
/// Can wait for another change, so do not call this on the UI thread. Do slow work,
/// such as reading large files, before the call.
pub(crate) fn edit_manifest<T>(
    change: impl FnOnce(&mut Records) -> Result<T, String>,
) -> Result<T, String> {
    let _guard = CHANGES.lock().unwrap_or_else(PoisonError::into_inner);
    let path = offline_manifest_path().ok_or("Could not resolve offline manifest")?;
    let manifest = read_manifest(&path)?;
    change_and_write(&path, manifest, change)
}

fn change_and_write<T>(
    path: &Path,
    mut manifest: Value,
    change: impl FnOnce(&mut Records) -> Result<T, String>,
) -> Result<T, String> {
    let remotes = manifest
        .as_object_mut()
        .ok_or("Invalid offline manifest")?
        .entry("remotes")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or("Invalid offline manifest")?;
    let before = remotes.clone();
    let result = change(remotes)?;
    if *remotes != before {
        write_json(path, &manifest)?;
    }
    Ok(result)
}

/// Every record. Empty if the file is missing or damaged.
pub(crate) fn all_records() -> Records {
    offline_manifest_path()
        .and_then(|path| read_manifest(&path).ok())
        .and_then(|mut manifest| match manifest.get_mut("remotes")?.take() {
            Value::Object(remotes) => Some(remotes),
            _ => None,
        })
        .unwrap_or_default()
}

pub(crate) fn offline_records(remote_id: &str) -> Records {
    match all_records().remove(remote_id) {
        Some(Value::Object(records)) => records,
        _ => Records::new(),
    }
}

fn flag(record: &Value, name: &str) -> Option<bool> {
    record.get(name)?.as_bool()
}

pub(crate) fn is_protected(record: &Value) -> bool {
    flag(record, "protected").unwrap_or(false)
}

pub(crate) fn is_folder(record: &Value) -> bool {
    flag(record, "is_dir").unwrap_or(false)
}

/// Whether the sync looks after this record.
pub(crate) fn is_complete_file(record: &Value) -> bool {
    !is_folder(record) && flag(record, "complete").unwrap_or(true)
}

/// Whether `path` is `folder` or inside it. The empty path contains everything.
pub(crate) fn is_within(path: &str, folder: &str) -> bool {
    let rest = path.strip_prefix(folder);
    folder.is_empty() || rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// The local copies of a remote. The folder may not exist.
pub(crate) fn offline_folder(remote_id: &str) -> Result<PathBuf, String> {
    Ok(offline_root()
        .ok_or("Could not resolve offline folder")?
        .join(mount_slug(remote_id)))
}

/// Where the copy of a file or folder is, or would be.
///
/// The path comes from the page or from the cloud. Refuses one that leads out of the
/// folder. On Windows a file name from the cloud can do that too, such as `..\x`.
pub(crate) fn offline_copy(remote_id: &str, path: &str) -> Result<PathBuf, String> {
    let relative = Path::new(path.trim_start_matches('/'));
    if !relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
    {
        return Err("Invalid cached path".into());
    }
    Ok(offline_folder(remote_id)?.join(relative))
}

/// What a record says about the local file.
#[derive(Default)]
struct LocalFile {
    size: u64,
    /// Nanoseconds since 1970.
    modified: u64,
    sha256: String,
}

impl LocalFile {
    fn read(path: &Path) -> Result<Self, String> {
        let metadata = path.metadata().map_err(|error| error.to_string())?;
        Ok(Self {
            size: metadata.len(),
            modified: modified_ns(&metadata),
            sha256: file_sha256(path)?,
        })
    }
}

fn modified_ns(metadata: &fs::Metadata) -> u64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|time| time.as_nanos().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}

pub(crate) fn file_sha256(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|error| error.to_string())?;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 128 * 1024];
    loop {
        let count = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    Ok(hex::encode(digest.finalize()))
}

/// Whether a file was edited since its record was written. Compares size and time
/// only, because this runs every two seconds for all files.
pub(crate) fn offline_record_changed(record: &Value, metadata: &fs::Metadata) -> bool {
    let differs = |name: &str, now: u64| {
        let recorded = record.get(name).and_then(Value::as_u64);
        recorded.is_some_and(|recorded| recorded != now)
    };
    differs("local_size", metadata.len()) || differs("local_mtime_ns", modified_ns(metadata))
}

/// Whether a copy has content that the cloud does not have yet.
pub(crate) fn has_edits(record: &Value, copy: &Path) -> bool {
    let changed = copy
        .metadata()
        .is_ok_and(|metadata| metadata.is_file() && offline_record_changed(record, &metadata));
    let baseline = record.get("local_sha256").and_then(Value::as_str);
    // Saving a file without a change gives it a new time only.
    changed && file_sha256(copy).map_or(true, |now| Some(now.as_str()) != baseline)
}

/// Recorded files at or below `path` that are on this computer and that `wanted`
/// accepts.
pub(crate) fn recorded_files(
    remote_id: &str,
    path: &str,
    wanted: impl Fn(&Value, &Path) -> bool,
) -> Result<HashSet<String>, String> {
    let root = offline_folder(remote_id)?;
    let files = offline_records(remote_id)
        .into_iter()
        .filter(|(candidate, record)| {
            let copy = root.join(candidate);
            is_within(candidate, path)
                && !is_folder(record)
                && copy.is_file()
                && wanted(record, &copy)
        })
        .map(|(candidate, _)| candidate);
    Ok(files.collect())
}

/// Whether everything that belongs to a file or folder is on this computer.
pub(crate) fn has_complete_copy(remote_id: &str, path: &str) -> Result<bool, String> {
    let root = offline_folder(remote_id)?;
    let records = offline_records(remote_id);
    // Opening a file from a folder records the file, but not the folder.
    let complete = records
        .get(path)
        .is_some_and(|record| flag(record, "complete").unwrap_or(true));
    Ok(complete
        && records
            .keys()
            .filter(|candidate| is_within(candidate, path))
            .all(|candidate| root.join(candidate).exists()))
}

/// Records a downloaded file, or a folder with everything in it. Its present content
/// becomes the baseline, except for the files in `kept`, which were not downloaded.
/// `protect` false keeps the protection that a record has.
pub(crate) fn record_download(
    remote_id: &str,
    path: &str,
    local: &Path,
    protect: bool,
    kept: &HashSet<String>,
) -> Result<(), String> {
    // Hash before taking the lock, because that can take long.
    let mut found = Vec::new();
    let mut pending = vec![(path.to_string(), local.to_path_buf())];
    while let Some((path, local)) = pending.pop() {
        let is_dir = local.is_dir();
        let state = if is_dir {
            let metadata = local.metadata().map_err(|error| error.to_string())?;
            LocalFile {
                modified: modified_ns(&metadata),
                ..LocalFile::default()
            }
        } else {
            LocalFile::read(&local).unwrap_or_default()
        };
        if is_dir {
            for child in fs::read_dir(&local).map_err(|error| error.to_string())? {
                let child = child.map_err(|error| error.to_string())?;
                let name = child.file_name().to_string_lossy().into_owned();
                let child_path = format!("{}/{name}", path.trim_end_matches('/'));
                pending.push((child_path.trim_matches('/').into(), child.path()));
            }
        }
        found.push((path, is_dir, state));
    }
    let _guard = CHANGES.lock().unwrap_or_else(PoisonError::into_inner);
    let manifest_path = offline_manifest_path().ok_or("Could not resolve offline manifest")?;
    // Unlike the other changes, this one starts a new list if the file is damaged.
    // No file could be opened otherwise.
    let manifest = read_manifest(&manifest_path).unwrap_or_else(|_| empty_manifest());
    change_and_write(&manifest_path, manifest, |remotes| {
        let records = remotes
            .entry(remote_id)
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or("Invalid remote manifest")?;
        for (path, is_dir, state) in found {
            if let Some(record) = records.get_mut(&path).filter(|_| kept.contains(&path)) {
                if protect {
                    record["protected"] = true.into();
                }
                continue;
            }
            let protected = protect || records.get(&path).is_some_and(is_protected);
            let record = json!({
                "is_dir": is_dir, "size": state.size, "modified": "", "cached_at": "",
                "protected": protected, "complete": true, "local_size": state.size,
                "local_mtime_ns": state.modified, "local_sha256": state.sha256
            });
            records.insert(path, record);
        }
        Ok(())
    })
}

/// Makes the present content of a file the baseline, after both sides became equal.
pub(crate) fn update_baseline(remote_id: &str, path: &str, local: &Path) -> Result<(), String> {
    let state = LocalFile::read(local)?;
    edit_manifest(|remotes| {
        let record = remotes
            .get_mut(remote_id)
            .and_then(|records| records.get_mut(path)?.as_object_mut())
            .ok_or("Offline record is missing")?;
        record.insert("local_sha256".into(), state.sha256.into());
        record.insert("local_size".into(), state.size.into());
        record.insert("size".into(), state.size.into());
        record.insert("local_mtime_ns".into(), state.modified.into());
        Ok(())
    })
}

/// Deletes the copies that were saved for offline use, of one remote or of all, and
/// returns the number of files. Cached files stay.
pub(crate) fn remove_protected(
    remote_id: Option<&str>,
    folder: Option<&str>,
) -> Result<usize, String> {
    edit_records(remote_id, |root, records| {
        let folder = folder.unwrap_or("").trim_matches('/');
        let paths = deepest_first(records, |path, record| {
            is_within(path, folder) && is_protected(record)
        });
        let mut removed = 0;
        for path in paths {
            let target = root.join(&path);
            if records.get(&path).is_some_and(is_folder) {
                // Fails for a folder that still holds cached files, which must stay.
                let _ = fs::remove_dir(&target);
            } else if target.exists() {
                fs::remove_file(&target).map_err(|error| error.to_string())?;
                removed += 1;
            }
            forget_copy(records, &path);
        }
        Ok(removed)
    })
}

/// Deletes cached copies, of one remote or of all, and returns the number of records.
/// Files stay if they were saved for offline use or have edits that are not in the
/// cloud yet. So do the folders that hold them.
pub(crate) fn clear_cached(remote_id: Option<&str>, folder: Option<&str>) -> Result<usize, String> {
    edit_records(remote_id, |root, records| {
        let folder = folder.unwrap_or("").trim_matches('/');
        let kept: HashSet<String> = records
            .iter()
            .filter(|(path, record)| is_protected(record) || has_edits(record, &root.join(path)))
            .flat_map(|(path, _)| with_parents(path))
            .collect();
        let paths = deepest_first(records, |path, _| {
            is_within(path, folder) && !kept.contains(path)
        });
        for path in &paths {
            remove_copy(root, path)?;
            forget_copy(records, path);
        }
        Ok(paths.len())
    })
}

/// Changes the records of one remote or of all, and adds up the results. `change`
/// also gets the folder with the copies.
fn edit_records(
    remote_id: Option<&str>,
    change: impl Fn(&Path, &mut Records) -> Result<usize, String>,
) -> Result<usize, String> {
    edit_manifest(|remotes| {
        let ids = match remote_id {
            Some(id) => vec![id.to_string()],
            None => remotes.keys().cloned().collect(),
        };
        let mut total = 0;
        for id in ids {
            let Some(records) = remotes.get_mut(&id).and_then(Value::as_object_mut) else {
                continue;
            };
            total += change(&offline_folder(&id)?, records)?;
            if records.is_empty() {
                remotes.remove(&id);
            }
        }
        Ok(total)
    })
}

fn deepest_first(records: &Records, wanted: impl Fn(&str, &Value) -> bool) -> Vec<String> {
    let mut paths: Vec<String> = records
        .iter()
        .filter(|(path, record)| wanted(path, record))
        .map(|(path, _)| path.clone())
        .collect();
    paths.sort_by_key(|path| std::cmp::Reverse(path.matches('/').count()));
    paths
}

/// `a/b/c`, `a/b` and `a`.
fn with_parents(path: &str) -> Vec<String> {
    let parents = path.match_indices('/').map(|(end, _)| path[..end].into());
    parents.chain([path.into()]).collect()
}

/// Removes a record. The folders around it are then no longer complete.
fn forget_copy(records: &mut Records, path: &str) {
    records.remove(path);
    for folder in with_parents(path) {
        if let Some(record) = records.get_mut(&folder) {
            record["complete"] = false.into();
        }
    }
}

fn remove_copy(root: &Path, relative: &str) -> Result<(), String> {
    if relative.split('/').any(|part| part == "..") {
        return Err("Invalid cached path".into());
    }
    let target = root.join(relative);
    if target.is_dir() {
        // Fails if other programs put files there, which are nowhere else.
        let _ = fs::remove_dir(target);
    } else if target.exists() {
        fs::remove_file(target).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Lets the copies follow an entry that was moved in the cloud, also to another
/// remote. Each place is a remote ID and a path.
///
/// Replaces copies at the new place, as rclone replaced the files there. A copy that
/// cannot be moved keeps its record, and the result is an error.
pub(crate) fn move_copies(from: (&str, &str), to: (&str, &str)) -> Result<(), String> {
    let (source, destination) = (offline_folder(from.0)?, offline_folder(to.0)?);
    let failed = edit_manifest(|remotes| {
        let Some(records) = remotes.get_mut(from.0).and_then(Value::as_object_mut) else {
            return Ok(None);
        };
        let mut failed = None;
        let mut moved = Vec::new();
        let paths = deepest_first(records, |path, _| is_within(path, from.1));
        for path in &paths {
            let new_path = format!("{}{}", to.1, &path[from.1.len()..]);
            let (old, new) = (source.join(path), destination.join(&new_path));
            let is_folder = records.get(path).is_some_and(is_folder);
            let result = if is_folder {
                fs::create_dir_all(&new).map(|_| {
                    // Fails if something is left in it. That can stay.
                    let _ = fs::remove_dir(&old);
                })
            } else if old.exists() {
                new.parent()
                    .map_or(Ok(()), fs::create_dir_all)
                    .and_then(|_| fs::rename(&old, &new))
            } else {
                Ok(())
            };
            match result {
                Ok(()) => moved.extend(records.remove(path).map(|record| (new_path, record))),
                Err(error) => failed = Some(error.to_string()),
            }
        }
        if records.is_empty() {
            remotes.remove(from.0);
        }
        if !moved.is_empty() {
            let records = remotes
                .entry(to.0)
                .or_insert_with(|| json!({}))
                .as_object_mut()
                .ok_or("Invalid remote manifest")?;
            records.extend(moved);
        }
        Ok(failed)
    })?;
    failed.map_or(Ok(()), Err)
}

/// Removes the copies of an entry that was deleted in the cloud, also those that were
/// saved for offline use.
pub(crate) fn remove_copies(remote_id: &str, path: &str) -> Result<(), String> {
    edit_records(Some(remote_id), |root, records| {
        let paths = deepest_first(records, |candidate, _| is_within(candidate, path));
        for path in &paths {
            // Without a record, a copy that is still open somewhere does no harm.
            let _ = remove_copy(root, path);
            records.remove(path);
        }
        Ok(paths.len())
    })
    .map(|_| ())
}

/// Keeps the records and copies of a remote when its ID changes.
pub(crate) fn rename_remote(old: &str, new: &str) -> Result<(), String> {
    edit_manifest(|remotes| {
        if let Some(records) = remotes.remove(old) {
            remotes.insert(new.into(), records);
        }
        Ok(())
    })?;
    let (source, destination) = (offline_folder(old)?, offline_folder(new)?);
    if source.exists() && !destination.exists() {
        fs::rename(source, destination).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The mark that the browser shows. `root` is the folder with the copies.
pub(crate) fn cache_state(
    records: &Records,
    root: Option<&Path>,
    path: &str,
    is_dir: bool,
) -> CacheState {
    if is_dir {
        let mut inside = records
            .iter()
            .filter(|(candidate, _)| is_within(candidate, path))
            .peekable();
        let any = inside.peek().is_some();
        let offline = any && inside.all(|(_, record)| is_protected(record));
        return CacheState {
            cached: any,
            offline,
            partial: any && !offline,
        };
    }
    let record = records.get(path);
    // The filesystem is authoritative for temporary cache visibility.
    // Older/interrupted writes may leave a valid local file before its
    // manifest record reaches disk.
    let cached = root.is_some_and(|root| root.join(path).is_file())
        && record
            .and_then(|record| flag(record, "complete"))
            .unwrap_or(true);
    CacheState {
        cached,
        offline: cached && record.is_some_and(is_protected),
        partial: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    #[test]
    fn offline_change_detection_uses_integer_file_state() {
        let path = env::temp_dir().join(format!("mountlet-offline-state-{}", std::process::id()));
        fs::write(&path, b"baseline").unwrap();
        let metadata = fs::metadata(&path).unwrap();
        let modified = metadata
            .modified()
            .unwrap()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
            .min(u64::MAX as u128) as u64;
        let record = serde_json::json!({"local_size": metadata.len(), "local_mtime_ns": modified});
        assert!(!offline_record_changed(&record, &metadata));
        fs::write(&path, b"changed and larger").unwrap();
        assert!(offline_record_changed(
            &record,
            &fs::metadata(&path).unwrap()
        ));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn cache_badge_follows_an_existing_local_file() {
        let root = env::temp_dir().join(format!("mountlet-cache-badge-{}", std::process::id()));
        fs::create_dir_all(root.join("folder")).unwrap();
        fs::write(root.join("folder/document.txt"), b"cached").unwrap();
        let state = cache_state(
            &serde_json::Map::new(),
            Some(&root),
            "folder/document.txt",
            false,
        );
        assert!(state.cached);
        assert!(!state.offline);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn temporary_cache_files_participate_in_sync_and_conflict_detection() {
        assert!(is_complete_file(
            &serde_json::json!({"is_dir": false, "protected": false, "complete": true})
        ));
        assert!(is_complete_file(
            &serde_json::json!({"is_dir": false, "protected": true, "complete": true})
        ));
        assert!(!is_complete_file(
            &serde_json::json!({"is_dir": true, "protected": false, "complete": true})
        ));
        assert!(!is_complete_file(
            &serde_json::json!({"is_dir": false, "protected": false, "complete": false})
        ));
    }

    #[test]
    fn copies_stay_inside_the_folder_of_their_remote() {
        for path in ["../x", "a/../../x", "a/..", "/../x", ".."] {
            assert!(offline_copy("drive", path).is_err(), "{path}");
        }
        let folder = offline_folder("drive").unwrap();
        for path in ["/etc/passwd", "etc/passwd"] {
            assert_eq!(
                offline_copy("drive", path).unwrap(),
                folder.join("etc/passwd")
            );
        }
        assert_eq!(offline_copy("drive", "").unwrap(), folder);
        #[cfg(windows)]
        for path in ["C:\\x", "C:x", "..\\x"] {
            assert!(offline_copy("drive", path).is_err(), "{path}");
        }
    }

    #[test]
    fn file_hashes_are_stable_and_content_sensitive() {
        let path = env::temp_dir().join(format!("mountlet-hash-{}", std::process::id()));
        fs::write(&path, b"one").unwrap();
        let first = file_sha256(&path).unwrap();
        assert_eq!(first, file_sha256(&path).unwrap());
        fs::write(&path, b"two").unwrap();
        assert_ne!(first, file_sha256(&path).unwrap());
        let _ = fs::remove_file(path);
    }
}
