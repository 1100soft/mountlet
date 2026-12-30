//! Copies the settings and `rclone.conf` to a remote or a file, and back.
//!
//! The copy is an encrypted bundle, see `config_bundle.rs`.

use crate::app_settings::app_settings;
use crate::app_state::{append_rclone_log, AppState};
use crate::child_process::Command;
use crate::config_bundle;
use crate::json_file::{read_json, write_json};
use crate::paths::{app_config_path, mountlet_config_dir, mountlet_state_dir, user_path};
use crate::rclone_messages::Failure;
use crate::rclone_process::output_text;
use crate::remotes::refresh_remote_state;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConfigSyncStatus {
    pub(crate) local_changed: bool,
    pub(crate) remote_changed: bool,
}

/// Whether the settings here or the synced copy changed since the last sync.
#[tauri::command]
pub(crate) async fn config_sync_status(
    state: tauri::State<'_, AppState>,
) -> Result<ConfigSyncStatus, String> {
    let Some(source) = sync_address() else {
        return Ok(ConfigSyncStatus::default());
    };
    let (rclone, config) = state.rclone_command()?;
    let mut saved = config_sync_state();
    let local_changed =
        config_fingerprint_changed(saved["fingerprint"].as_str(), &config_fingerprint(&config));
    // The remote can be offline. That is not a change.
    let signature = tauri::async_runtime::spawn_blocking(move || {
        remote_config_signature(&rclone, &config, &source).ok()
    })
    .await
    .map_err(|error| error.to_string())?;
    let mut remote_changed = false;
    if let Some(signature) = signature {
        match saved["remote_signature"].as_str() {
            Some(previous) => remote_changed = previous != signature,
            None => {
                saved["remote_signature"] = json!(signature);
                let _ = save_config_sync_state(&saved);
            }
        }
    }
    Ok(ConfigSyncStatus {
        local_changed,
        remote_changed,
    })
}

/// Where the synced copy is, for rclone. `None` if the person has not set it up.
fn sync_address() -> Option<String> {
    let settings = app_settings();
    let (remote, path) = (settings.config_sync_remote, settings.config_sync_path);
    (!remote.is_empty() && !path.is_empty())
        .then(|| format!("{remote}:{}", path.trim_start_matches('/')))
}

fn required_sync_address() -> Result<String, String> {
    sync_address()
        .ok_or_else(|| "Set a config sync remote and path in App configuration first.".into())
}

fn temporary_bundle() -> PathBuf {
    env::temp_dir().join(format!(
        "mountlet-config-sync-{}.mountlet",
        std::process::id()
    ))
}

fn copy_with_rclone(
    rclone: &str,
    config: &Path,
    source: impl AsRef<OsStr>,
    destination: impl AsRef<OsStr>,
) -> Result<(), Failure> {
    let output = Command::new(rclone)
        .args(["--config"])
        .arg(config)
        .arg("copyto")
        .arg(source)
        .arg(destination)
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(Failure::from_rclone(output_text(&output)));
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn push_config_sync(
    password: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), Failure> {
    let destination = required_sync_address()?;
    let (rclone, config) = state.rclone_command()?;
    tauri::async_runtime::spawn_blocking(move || {
        let temporary = temporary_bundle();
        let copied = config_bundle::export(&temporary, &config, &password, false)
            .map_err(Failure::from)
            .and_then(|_| copy_with_rclone(&rclone, &config, &temporary, &destination));
        let _ = fs::remove_file(temporary);
        copied?;
        let signature = remote_config_signature(&rclone, &config, &destination).ok();
        record_config_sync(&config, signature.as_deref())?;
        Ok(())
    })
    .await
    .map_err(|error| error.to_string())?
    .inspect_err(|failure: &Failure| append_rclone_log(&state, failure.log_text()))
}

/// Replaces the settings here with the synced copy. Returns the path of the backup.
#[tauri::command]
pub(crate) async fn pull_config_sync(
    password: String,
    state: tauri::State<'_, AppState>,
) -> Result<String, Failure> {
    let source = required_sync_address()?;
    let (rclone, config) = state.rclone_command()?;
    let backup = tauri::async_runtime::spawn_blocking(move || {
        let temporary = temporary_bundle();
        let imported = copy_with_rclone(&rclone, &config, &source, &temporary)
            .and_then(|_| Ok(config_bundle::import(&temporary, &config, &password)?));
        let _ = fs::remove_file(temporary);
        let backup = imported?;
        let signature = remote_config_signature(&rclone, &config, &source).ok();
        record_config_sync(&config, signature.as_deref())?;
        Ok::<_, Failure>(backup)
    })
    .await
    .map_err(|error| error.to_string())?
    .inspect_err(|failure| append_rclone_log(&state, failure.log_text()))?;
    refresh_remote_state(&state)?;
    Ok(display_path(backup))
}

fn display_path(path: Option<PathBuf>) -> String {
    path.map(|path| path.display().to_string())
        .unwrap_or_default()
}

#[tauri::command]
pub(crate) fn export_config_bundle(
    destination: String,
    password: String,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    let destination = user_path(&destination)?;
    config_bundle::export(&destination, state.config_file()?, &password, false)
        .map(|path| path.display().to_string())
}

/// Returns the path of the backup of the replaced settings.
#[tauri::command]
pub(crate) fn import_config_bundle(
    source: String,
    password: String,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    let backup = config_bundle::import(&user_path(&source)?, state.config_file()?, &password)?;
    refresh_remote_state(&state)?;
    Ok(display_path(backup))
}

/// Changes when the synced copy changes. Does not download it.
fn remote_config_signature(rclone: &str, config: &Path, source: &str) -> Result<String, Failure> {
    let output = Command::new(rclone)
        .args(["--config"])
        .arg(config)
        .args(["lsjson", source, "--stat", "--hash"])
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(Failure::from_rclone(output_text(&output)));
    }
    let value: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "The synced configuration metadata is invalid.")?;
    Ok(json!({
        "size": value.get("Size"),
        "modified": value.get("ModTime"),
        "hashes": value.get("Hashes"),
    })
    .to_string())
}

/// Changes when a file changes that the bundle contains.
fn config_fingerprint(config: &Path) -> String {
    let mut digest = Sha256::new();
    let mut paths = [
        Some(config.to_path_buf()),
        app_config_path(),
        mountlet_config_dir().map(|root| root.join("mounts.toml")),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>();
    if let Some(parent) = config.parent() {
        paths.extend(
            fs::read_dir(parent)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| {
                            name.starts_with("client_secret") && name.ends_with(".json")
                        })
                }),
        );
    }
    paths.sort();
    paths.dedup();
    for path in paths {
        digest.update(path.to_string_lossy().as_bytes());
        if let Ok(bytes) = fs::read(&path) {
            digest.update(bytes);
        }
    }
    hex::encode(digest.finalize())
}

fn config_fingerprint_changed(recorded: Option<&str>, current: &str) -> bool {
    recorded.is_none_or(|value| value != current)
}

fn config_sync_state_path() -> Option<PathBuf> {
    mountlet_state_dir().map(|root| root.join("config-sync-state.json"))
}

/// `fingerprint` and `remote_signature` as they were after the last sync.
fn config_sync_state() -> Value {
    read_json(config_sync_state_path()).unwrap_or_else(|| json!({}))
}

fn save_config_sync_state(state: &Value) -> Result<(), String> {
    let path = config_sync_state_path().ok_or("Mountlet state directory is unavailable")?;
    write_json(&path, state)
}

fn record_config_sync(config: &Path, remote_signature: Option<&str>) -> Result<(), String> {
    let mut state = json!({"fingerprint":config_fingerprint(config)});
    if let Some(signature) = remote_signature {
        state["remote_signature"] = json!(signature);
    }
    save_config_sync_state(&state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_sync_detects_changes_before_and_after_first_push() {
        assert!(config_fingerprint_changed(None, "current"));
        assert!(!config_fingerprint_changed(Some("current"), "current"));
        assert!(config_fingerprint_changed(Some("previous"), "current"));
    }
}
