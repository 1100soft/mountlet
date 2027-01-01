//! The list of remotes: what `rclone.conf` holds, with Mountlet's own settings,
//! storage use and mount status.

use crate::app_settings::app_settings;
use crate::app_state::{AppState, Remote};
use crate::child_process::Command;
use crate::icloud_accounts::{icloud_group, icloud_service, prepare_companions};
use crate::json_file::{read_json, write_json};
use crate::mount_settings::{mount_settings, save_remote_order_file};
use crate::paths::{home_relative, mount_slug};
use crate::provider_fields;
use crate::rclone_config::*;
use crate::rclone_messages::Failure;
use crate::rclone_process::{find_rclone, output_text};
use crate::remote_paths::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::RwLock as StdRwLock;

/// The state for a new process.
pub(crate) fn startup_state() -> AppState {
    let rclone = find_rclone();
    let config = rclone_config_path(&rclone);
    // The page starts only after this, so the first list is complete.
    if let Some(config) = &config {
        prepare_companions(config);
    }
    // Sample remotes belong exclusively to the browser preview and tests. A
    // native launch with no rclone configuration must never display invented
    // accounts or let the user act on them.
    config
        .and_then(|config| read_state(rclone.clone(), config))
        .unwrap_or_else(|| AppState::new(Some(rclone), default_rclone_config_path()))
}

/// Reads all files that describe the remotes. `None` without a configuration file.
///
/// Starts rclone to find the file, but does not use the network.
pub(crate) fn discover_state() -> Option<AppState> {
    let rclone = find_rclone();
    let config = rclone_config_path(&rclone)?;
    read_state(rclone, config)
}

fn read_state(rclone: String, config: PathBuf) -> Option<AppState> {
    let sections = parse_rclone_config(&config).ok()?;
    let settings = mount_settings();
    let usage = usage_values();
    let mounted = mounted_remote_names();
    let mut ordered: Vec<(Option<i64>, usize, Remote)> = Vec::new();
    for (index, (id, values)) in sections.iter().enumerate() {
        let Some(provider) = values.get("type").map(|name| name.to_ascii_lowercase()) else {
            continue;
        };
        let remote_settings = settings.get(id).cloned().unwrap_or_default();
        if !remote_settings.enabled {
            continue;
        }
        let google_group = match provider.as_str() {
            "drive" | "gphotos" => values.get("mountlet_google_group").cloned(),
            "iclouddrive" => icloud_group(&sections, id, values),
            _ => None,
        };
        let (used_bytes, total_bytes) = usage.get(id).copied().unwrap_or_default();
        ordered.push((
            remote_settings.order,
            index,
            Remote {
                google_group,
                configured: provider_fields::remote_section_is_configured(&provider, values),
                id: id.clone(),
                name: id_parts(id).0.trim().into(),
                provider_label: provider_label(id, &provider, values),
                provider,
                mounted: remote_mount_path(id).map_or_else(
                    |_| mounted.contains(&mount_slug(id)),
                    |path| path_is_mounted(&path),
                ),
                used_bytes,
                total_bytes,
            },
        ));
    }
    let registration_order = ordered
        .iter()
        .map(|(_, _, remote)| remote.id.clone())
        .collect();
    // Remotes with a chosen place come first, the others follow as in the file.
    ordered.sort_by_key(|(order, index, _)| (order.is_none(), order.unwrap_or(0), *index));
    Some(AppState {
        remotes: StdRwLock::new(ordered.into_iter().map(|(_, _, remote)| remote).collect()),
        registration_order: StdRwLock::new(registration_order),
        ..AppState::new(Some(rclone), Some(config))
    })
}

/// Splits a remote ID into the name that the person chose and the service. Mountlet
/// writes `<name>__<service>`, and some people use `<name>@<service>`.
fn id_parts(id: &str) -> (&str, Option<&str>) {
    id.rsplit_once("__")
        .or_else(|| id.split_once('@'))
        .map_or((id, None), |(name, service)| (name, Some(service)))
}

/// The name of the service on the card.
fn provider_label(id: &str, provider: &str, values: &HashMap<String, String>) -> String {
    let suffix = id_parts(id).1;
    match provider {
        "iclouddrive" if icloud_service(values) == "photos" => "iCloud Photos",
        "iclouddrive" => "iCloud Drive",
        "s3" => match values
            .get("provider")
            .map(|name| name.to_ascii_lowercase())
            .as_deref()
        {
            Some("cloudflare") => "Cloudflare R2",
            Some("aws") => "Amazon S3",
            Some("minio") => "MinIO",
            Some("wasabi") => "Wasabi",
            _ => suffix.unwrap_or("S3"),
        },
        _ => suffix.unwrap_or(provider),
    }
    .into()
}

/// Whether the options that the service needs are present, such as a token. This
/// does not show that the service accepts them. True if the file cannot be read.
fn remote_is_configured(config: &Path, remote_id: &str, provider: &str) -> bool {
    read_rclone_section(config, remote_id).map_or(true, |values| {
        provider_fields::remote_section_is_configured(provider, &values)
    })
}

/// The remotes that are set up, for the tray.
pub(crate) fn configured_remotes(state: &AppState) -> Vec<Remote> {
    let Ok(config) = state.config_file() else {
        return Vec::new();
    };
    let mut remotes = state.remote_list().unwrap_or_default();
    remotes.retain(|remote| remote_is_configured(config, &remote.id, &remote.provider));
    remotes
}

/// Reads the list again after `rclone.conf` or the mount settings changed.
pub(crate) fn refresh_remote_state(state: &AppState) -> Result<(), String> {
    let Some(discovered) = discover_state() else {
        return Ok(());
    };
    *state
        .remotes
        .write()
        .map_err(|_| "Remote state is unavailable")? =
        discovered.remotes.into_inner().unwrap_or_default();
    *state
        .registration_order
        .write()
        .map_err(|_| "Remote state is unavailable")? = discovered
        .registration_order
        .into_inner()
        .unwrap_or_default();
    Ok(())
}

/// The remotes to show. One that is not set up yet appears only as part of a card,
/// where the person can finish it.
#[tauri::command]
pub(crate) async fn list_remotes(state: tauri::State<'_, AppState>) -> Result<Vec<Remote>, String> {
    let remotes = state.remote_list()?;
    let Ok(config) = state.config_file().map(Path::to_path_buf) else {
        return Ok(Vec::new());
    };
    tauri::async_runtime::spawn_blocking(move || {
        remotes
            .into_iter()
            .map(|remote| with_current_status(&config, remote))
            .filter(|remote| remote.google_group.is_some() || remote.configured)
            .collect()
    })
    .await
    .map_err(|error| error.to_string())
}

fn with_current_status(config: &Path, mut remote: Remote) -> Remote {
    remote.configured = remote_is_configured(config, &remote.id, &remote.provider);
    remote.mounted = remote_mount_path(&remote.id).is_ok_and(|path| path_is_mounted(&path));
    remote
}

/// Remote IDs in the order of `rclone.conf`, for a card that has no order yet.
#[tauri::command]
pub(crate) fn remote_registration_order(state: tauri::State<'_, AppState>) -> Vec<String> {
    state
        .registration_order
        .read()
        .map(|order| order.clone())
        .unwrap_or_default()
}

#[tauri::command]
pub(crate) fn reorder_remotes(
    order: Vec<String>,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let remotes = state.remote_list()?;
    let configured: HashSet<&str> = remotes.iter().map(|remote| remote.id.as_str()).collect();
    let supplied: HashSet<&str> = order.iter().map(String::as_str).collect();
    if order.len() != configured.len() || supplied != configured {
        return Err("Remote order does not match the configured remotes".into());
    }
    save_remote_order_file(&order)
}

/// The remotes to mount at startup that are not mounted yet.
#[tauri::command]
pub(crate) fn auto_mount_remote_ids(state: tauri::State<'_, AppState>) -> Vec<String> {
    let defaults = app_settings();
    let settings = mount_settings();
    state
        .remotes
        .read()
        .map(|remotes| {
            remotes
                .iter()
                .filter(|remote| {
                    // The Drive representative owns the shared Google-card policy,
                    // including older pairs with conflicting per-service settings.
                    let owner = remotes
                        .iter()
                        .find(|candidate| {
                            remote.google_group.is_some()
                                && candidate.google_group == remote.google_group
                                && candidate.provider == "drive"
                        })
                        .unwrap_or(remote);
                    settings
                        .get(&owner.id)
                        .and_then(|value| value.auto_mount)
                        .unwrap_or(defaults.auto_mount)
                        && remote_mount_path(&remote.id)
                            .map(|path| !path_is_mounted(&path))
                            .unwrap_or(false)
                })
                .map(|remote| remote.id.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// Asks the service how much storage is used. Not every service can tell.
#[tauri::command]
pub(crate) async fn refresh_remote_usage(
    remote_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<Remote, Failure> {
    let remote = state.require_remote(&remote_id)?;
    let (rclone, config) = state.rclone_command()?;
    let source = remote_source(&remote_id);
    let output = tauri::async_runtime::spawn_blocking(move || {
        Command::new(rclone)
            .args(["--config"])
            .arg(config)
            .args(["about", &source, "--json"])
            .output()
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())??;
    if !output.status.success() {
        // Not logged: the page asks often, and ignores services that cannot tell.
        return Err(Failure::from_rclone(output_text(&output)));
    }
    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())?;
    let used = value["used"].as_u64();
    let total = value["total"].as_u64();
    save_usage_value(&remote_id, used, total)?;
    if let Ok(mut remotes) = state.remotes.write() {
        if let Some(item) = remotes.iter_mut().find(|item| item.id == remote_id) {
            item.used_bytes = used;
            item.total_bytes = total;
        }
    }
    Ok(Remote {
        used_bytes: used,
        total_bytes: total,
        ..with_current_status(state.config_file()?, remote)
    })
}

/// Storage use as last seen, used and total, by remote ID.
fn usage_values() -> HashMap<String, (Option<u64>, Option<u64>)> {
    let path = home_relative(&[".local", "state", "mountlet", "usage-cache.json"]);
    let Some(value) = read_json(path) else {
        return HashMap::new();
    };
    value
        .get("remotes")
        .and_then(|value| value.as_object())
        .into_iter()
        .flatten()
        .map(|(name, value)| {
            (
                name.clone(),
                (
                    value.get("used").and_then(|value| value.as_u64()),
                    value.get("total").and_then(|value| value.as_u64()),
                ),
            )
        })
        .collect()
}

fn save_usage_value(remote_id: &str, used: Option<u64>, total: Option<u64>) -> Result<(), String> {
    let path = home_relative(&[".local", "state", "mountlet", "usage-cache.json"])
        .ok_or("Could not resolve usage cache")?;
    let mut value = read_json(Some(path.clone()))
        .unwrap_or_else(|| serde_json::json!({"version": 1, "remotes": {}}));
    let remotes = value
        .as_object_mut()
        .ok_or("Invalid usage cache")?
        .entry("remotes")
        .or_insert_with(|| serde_json::json!({}))
        .as_object_mut()
        .ok_or("Invalid usage cache")?;
    let previous_connected = remotes
        .get(remote_id)
        .and_then(|item| item.get("connected"))
        .and_then(|item| item.as_bool())
        .unwrap_or(true);
    remotes.insert(remote_id.to_string(), serde_json::json!({"text": "", "used": used, "total": total, "connected": previous_connected}));
    write_json(&path, &value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the user's active rclone configuration"]
    fn active_config_discovery_smoke_test() {
        let state = discover_state().expect("active rclone configuration should be readable");
        let remotes = state.remotes.into_inner().unwrap();
        assert!(!remotes.is_empty());
        println!("discovered {} remotes", remotes.len());
        for remote in remotes {
            println!("{} [{}]", remote.id, remote.provider);
        }
    }
}
