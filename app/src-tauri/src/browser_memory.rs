//! Where the browser was: the last folder of each remote, and the selected row of
//! each folder. Both windows write it.

use crate::app_state::AppState;
use crate::folders::FolderRequest;
use crate::json_file::{read_json, write_json};
use crate::paths::home_relative;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::Mutex;

/// Held from reading the file until it is replaced.
static WRITE_LOCK: Mutex<()> = Mutex::new(());

fn browser_memory_path() -> Option<PathBuf> {
    home_relative(&[".local", "state", "mountlet", "browser.json"])
}

fn edit(change: impl FnOnce(&mut Map<String, Value>)) -> Result<Value, String> {
    let _write = WRITE_LOCK
        .lock()
        .map_err(|_| "Browser memory lock is unavailable")?;
    let path = browser_memory_path().ok_or("Mountlet state directory is unavailable")?;
    let mut memory = match read_json(Some(path.clone())) {
        Some(Value::Object(memory)) => memory,
        _ => Map::new(),
    };
    change(&mut memory);
    let memory = Value::Object(memory);
    write_json(&path, &memory)?;
    Ok(memory)
}

/// The object below `key`, created if it is missing. `None` if something else is there.
fn object<'a>(parent: &'a mut Map<String, Value>, key: &str) -> Option<&'a mut Map<String, Value>> {
    parent
        .entry(key)
        .or_insert_with(|| json!({}))
        .as_object_mut()
}

#[tauri::command]
pub(crate) fn load_browser_memory() -> Value {
    read_json(browser_memory_path()).unwrap_or_else(|| json!({}))
}

/// Adds what one window knows. What the other window saved for other remotes and
/// folders stays.
#[tauri::command]
pub(crate) fn persist_browser_memory(memory: Value) -> Result<Value, String> {
    edit(|current| {
        if let Some(paths) = memory["paths"].as_object() {
            if let Some(current) = object(current, "paths") {
                current.extend(paths.clone());
            }
        }
        if let Some(selections) = memory["selections"].as_object() {
            if let Some(current) = object(current, "selections") {
                for (remote_id, folders) in selections {
                    if let (Some(current), Some(folders)) =
                        (object(current, remote_id), folders.as_object())
                    {
                        current.extend(folders.clone());
                    }
                }
            }
        }
    })
}

#[tauri::command]
pub(crate) async fn remember_selection(
    request: FolderRequest,
    index: usize,
    item_path: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let FolderRequest { remote_id, path } = request;
    state
        .selections
        .write()
        .await
        .insert((remote_id.clone(), path.clone()), index);
    edit(|memory| {
        if let Some(paths) = object(memory, "paths") {
            paths.insert(remote_id.clone(), json!(path));
        }
        if let Some(folders) =
            object(memory, "selections").and_then(|remotes| object(remotes, &remote_id))
        {
            folders.insert(
                path,
                json!({"path": item_path.unwrap_or_default(), "index": index}),
            );
        }
    })
    .map(|_| ())
}

pub(crate) fn cached_selection_index(remote_id: &str, path: &str) -> Option<usize> {
    load_browser_memory()["selections"][remote_id][path]["index"]
        .as_u64()
        .map(|index| index as usize)
}

pub(crate) fn rename_remote(old: &str, new: &str) -> Result<(), String> {
    edit(|memory| {
        for group in ["paths", "selections"] {
            if let Some(remotes) = object(memory, group) {
                if let Some(value) = remotes.remove(old) {
                    remotes.insert(new.into(), value);
                }
            }
        }
    })
    .map(|_| ())
}

pub(crate) fn forget_remote(remote_id: &str) -> Result<(), String> {
    edit(|memory| {
        for group in ["paths", "selections"] {
            if let Some(remotes) = object(memory, group) {
                remotes.remove(remote_id);
            }
        }
    })
    .map(|_| ())
}
