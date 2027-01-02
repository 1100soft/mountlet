//! Creates, edits, renames and deletes remotes.
//!
//! A secret that is already stored never goes to the page, which gets a mask
//! instead.

use crate::app_state::{AppState, Remote};
use crate::browser_memory;
use crate::google_accounts::sign_in_url;
use crate::json_file::write_json;
use crate::metadata_index;
use crate::mount_settings::*;
use crate::oauth_clients::*;
use crate::offline_files;
use crate::offline_manifest;
use crate::paths::*;
use crate::provider_fields::*;
use crate::rclone_config::*;
use crate::rclone_messages::Failure;
use crate::rclone_process::obscure_secret;
use crate::remote_paths::*;
use crate::remotes::refresh_remote_state;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RemoteConfigData {
    pub(crate) google_shared_client: Option<String>,
    pub(crate) oauth_client: Option<String>,
    pub(crate) id: String,
    pub(crate) alias: String,
    pub(crate) provider: String,
    pub(crate) provider_label: String,
    pub(crate) mount_path: String,
    pub(crate) remote_path: String,
    pub(crate) mount_flags: String,
    pub(crate) auto_mount: Option<bool>,
    pub(crate) fields: HashMap<String, String>,
    pub(crate) secret_fields: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SaveRemoteConfigRequest {
    #[serde(default)]
    pub(crate) google_shared_client: Option<String>,
    #[serde(default)]
    pub(crate) oauth_client: Option<String>,
    pub(crate) remote_id: String,
    pub(crate) alias: String,
    pub(crate) mount_path: String,
    pub(crate) remote_path: String,
    pub(crate) mount_flags: String,
    pub(crate) auto_mount: Option<bool>,
    pub(crate) fields: HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateRemoteRequest {
    pub(crate) alias: String,
    pub(crate) provider: String,
    pub(crate) provider_label: String,
    pub(crate) fields: HashMap<String, String>,
    pub(crate) google_account: String,
    #[serde(default)]
    pub(crate) remote_path: String,
}

/// The stored settings for the form. Secrets are masked.
#[tauri::command]
pub(crate) fn load_remote_config(
    remote_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<RemoteConfigData, String> {
    let remote = state.require_remote(&remote_id)?;
    let raw = read_rclone_section(state.config_file()?, &remote.id)?;
    let keys = safe_rclone_keys(&remote.provider);
    let mut fields: HashMap<String, String> = keys
        .iter()
        .map(|key| {
            let value = raw.get(*key).cloned().unwrap_or_default();
            let shown = if secret_rclone_key(key) && !value.is_empty() {
                SECRET_FIELD_MASK.into()
            } else {
                value
            };
            ((*key).into(), shown)
        })
        .collect();
    let mut oauth_client = None;
    if is_oauth_provider(&remote.provider) {
        let local = raw.get("mountlet_oauth_local").cloned();
        fields.insert(
            "config_is_local".into(),
            local.unwrap_or_else(|| "true".into()),
        );
        oauth_client = Some(
            match raw
                .get("mountlet_oauth_reuse_from")
                .filter(|id| !id.is_empty())
            {
                Some(id) => format!("reuse:{id}"),
                None => {
                    oauth_client_source(&raw, embedded_oauth_credentials(&remote.provider)).into()
                }
            },
        );
    }
    let mount = mount_settings().remove(&remote.id).unwrap_or_default();
    Ok(RemoteConfigData {
        google_shared_client: raw.get("mountlet_google_shared_client").cloned(),
        oauth_client,
        id: remote.id,
        alias: remote.name,
        provider: remote.provider,
        provider_label: remote.provider_label,
        mount_path: mount.mount_path.unwrap_or_default(),
        remote_path: mount.remote_path,
        mount_flags: join_shell_words(&mount.mount_flags),
        auto_mount: mount.auto_mount,
        fields,
        secret_fields: keys
            .iter()
            .filter(|key| secret_rclone_key(key))
            .map(|key| (*key).to_string())
            .collect(),
    })
}

/// The name that the person typed. It becomes part of the remote ID, so it must not
/// contain what rclone or Mountlet uses to split an ID or a path.
fn checked_alias(alias: &str) -> Result<&str, String> {
    let alias = alias.trim();
    if alias.is_empty() || alias.contains([':', '@', '/', '\\', '\n', '\r']) {
        return Err("Use a name without ':', '@', line breaks, or path separators.".into());
    }
    Ok(alias)
}

/// Saves the form and returns the remote ID, which changes with the name.
#[tauri::command]
pub(crate) fn save_remote_config(
    request: SaveRemoteConfigRequest,
    state: tauri::State<'_, AppState>,
) -> Result<String, Failure> {
    let remote = state.require_remote(&request.remote_id)?;
    let alias = checked_alias(&request.alias)?;
    let new_id = match remote.id.rsplit_once("__") {
        Some((_, service)) => format!("{alias}__{service}"),
        None => alias.into(),
    };
    let config = state.config_file()?;
    if new_id != remote.id {
        check_remote_name(&new_id)?;
        if read_rclone_section(config, &new_id).is_ok_and(|values| !values.is_empty()) {
            return Err(format!("{new_id} already exists in rclone.conf.").into());
        }
    }
    let updates = changed_options(&remote, &request, config, state.rclone.as_deref())?;
    write_rclone_section(config, &remote.id, &new_id, &updates)?;
    if new_id != remote.id {
        follow_oauth_source(config, &remote.id, Some(&new_id))?;
    }
    let previous_mount = mount_settings().remove(&remote.id).unwrap_or_default();
    let mount_path = request.mount_path.trim();
    update_mount_section(
        &remote.id,
        &new_id,
        &RemoteMountSettings {
            mount_path: (!mount_path.is_empty()).then(|| mount_path.into()),
            remote_path: request.remote_path.trim().trim_matches('/').into(),
            mount_flags: split_shell_words(&request.mount_flags),
            auto_mount: request.auto_mount,
            enabled: previous_mount.enabled,
            order: previous_mount.order,
        },
    )?;
    rename_persistent_remote(&remote.id, &new_id, alias)?;
    refresh_remote_state(&state)?;
    Ok(new_id)
}

/// What the form changes in `rclone.conf`. An empty value removes the option.
fn changed_options(
    remote: &Remote,
    request: &SaveRemoteConfigRequest,
    config: &Path,
    rclone: Option<&str>,
) -> Result<HashMap<String, String>, Failure> {
    let provider = remote.provider.as_str();
    let is_google = matches!(provider, "drive" | "gphotos");
    let is_oauth = is_oauth_provider(provider);
    let stored = read_rclone_section(config, &remote.id)?;
    let mut updates = HashMap::new();
    if let Some(source) = request.google_shared_client.as_ref().filter(|_| is_google) {
        updates.insert("mountlet_google_shared_client".into(), source.clone());
    }
    for key in safe_rclone_keys(provider) {
        if is_oauth && matches!(*key, "client_id" | "client_secret") {
            continue;
        }
        let mut value = request.fields.get(*key).cloned().unwrap_or_default();
        // The page never got the secret, so an untouched field means no change.
        if secret_rclone_key(key) && (value.is_empty() || value == SECRET_FIELD_MASK) {
            continue;
        }
        if password_rclone_key(key) {
            value = obscure_secret(rclone.ok_or("rclone is unavailable")?, &value)?;
        }
        updates.insert((*key).into(), value);
    }
    if is_oauth {
        updates.extend(changed_oauth_client(provider, request, config, &stored)?);
    }
    if is_google {
        let account = updates
            .get("mountlet_google_account")
            .or_else(|| stored.get("mountlet_google_account"))
            .filter(|account| !account.is_empty());
        let url = account.map(|account| sign_in_url(account));
        updates.insert("auth_url".into(), url.unwrap_or_default());
    }
    Ok(updates)
}

fn changed_oauth_client(
    provider: &str,
    request: &SaveRemoteConfigRequest,
    config: &Path,
    stored: &HashMap<String, String>,
) -> Result<HashMap<String, String>, String> {
    let source = request.oauth_client.as_deref().unwrap_or("custom");
    let reference = source.strip_prefix("reuse:");
    let mut updates = HashMap::from([(
        "mountlet_oauth_reuse_from".into(),
        reference.unwrap_or_default().into(),
    )]);
    if let Some(local) = request
        .fields
        .get("config_is_local")
        .filter(|value| matches!(value.as_str(), "true" | "false"))
    {
        updates.insert("mountlet_oauth_local".into(), local.clone());
    }
    let saved_reference = stored.get("mountlet_oauth_reuse_from").map(String::as_str);
    if reference.is_some() && reference == saved_reference {
        // The other remote can have a new client by now. Taking it over here would
        // end this remote's sign-in, although the person changed something else.
        return Ok(updates);
    }
    let mut submitted = request.fields.clone();
    let source = resolve_oauth_reuse(provider, source, config, &mut submitted)?;
    // Another remote's client is new for this one, even if both are `custom`.
    let new_client = HashMap::new();
    let current = if reference.is_some() && source == "custom" {
        &new_client
    } else {
        stored
    };
    updates.extend(oauth_client_updates(
        &source,
        current,
        &submitted,
        embedded_oauth_credentials(provider),
    )?);
    Ok(updates)
}

/// Creates the remote without signing in, and returns its ID.
///
/// Writes the file without `rclone config create`. That gets passwords as arguments, which
/// other users of the computer can read, and it starts a sign-in for some services.
#[tauri::command]
pub(crate) fn create_remote(
    request: CreateRemoteRequest,
    state: tauri::State<'_, AppState>,
) -> Result<String, Failure> {
    let alias = checked_alias(&request.alias)?;
    let service = request.provider_label.trim();
    let remote_id = if service.is_empty() {
        alias.into()
    } else {
        format!("{alias}__{service}")
    };
    check_remote_name(&remote_id)?;
    let config = state.config_file()?;
    create_rclone_config(config)?;
    if !read_rclone_section(config, &remote_id)?.is_empty() {
        return Err(format!("{remote_id} already exists in rclone.conf.").into());
    }
    let mut options = new_remote_options(&request, config)?;
    for (key, value) in &mut options {
        if password_rclone_key(key) {
            let rclone = state.rclone.as_deref().ok_or("rclone is unavailable")?;
            *value = obscure_secret(rclone, value)?;
        }
    }
    append_remote_section(config, &remote_id, &options)?;
    update_mount_section(
        &remote_id,
        &remote_id,
        &RemoteMountSettings {
            remote_path: request.remote_path.trim().trim_matches('/').into(),
            ..RemoteMountSettings::default()
        },
    )?;
    refresh_remote_state(&state)?;
    Ok(remote_id)
}

/// The section for `rclone.conf`. Passwords are not obscured yet.
fn new_remote_options(
    request: &CreateRemoteRequest,
    config: &Path,
) -> Result<HashMap<String, String>, String> {
    let provider = request.provider.as_str();
    let mut fields = request.fields.clone();
    // An answer for the sign-in and not an option of the remote.
    let local = fields.remove("config_is_local");
    let source = fields.remove("mountlet_oauth_client");
    if let Some(source) = source.filter(|_| is_oauth_provider(provider)) {
        let choice = resolve_oauth_reuse(provider, &source, config, &mut fields)?;
        if choice == "rclone" {
            fields.remove("client_id");
            fields.remove("client_secret");
        }
        let updates = oauth_client_updates(
            &choice,
            &HashMap::new(),
            &fields,
            embedded_oauth_credentials(provider),
        )?;
        fields.extend(updates);
        if let Some(reference) = source.strip_prefix("reuse:") {
            fields.insert("mountlet_oauth_reuse_from".into(), reference.into());
        }
        if let Some(local) = local {
            fields.insert("mountlet_oauth_local".into(), local);
        }
    } else {
        apply_embedded_oauth_credentials(provider, &mut fields);
    }
    let account = request.google_account.trim();
    if !account.is_empty() && matches!(provider, "drive" | "gphotos") {
        fields.insert("mountlet_google_account".into(), account.into());
        fields.insert("auth_url".into(), sign_in_url(account));
    }
    fields.insert("type".into(), provider.into());
    fields.retain(|_, value| !value.trim().is_empty());
    Ok(fields)
}

/// Removes the remote from this computer. Files in the cloud stay.
///
/// `delete_copies` also removes its files on this computer. The page asks before that
/// if they have edits. Without it they stay, and a new remote with the same ID takes
/// them over.
#[tauri::command(async)]
pub(crate) fn delete_remote(
    remote_id: String,
    delete_copies: bool,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    if remote_mount_path(&remote_id).is_ok_and(|path| path_is_mounted(&path)) {
        return Err("Unmount this remote before deleting it.".into());
    }
    let config = state.config_file()?;
    if delete_copies {
        // First, so that the remote is still there to try again if this fails.
        offline_files::remove_all_copies(&remote_id)?;
    }
    remove_rclone_section(config, &remote_id)?;
    follow_oauth_source(config, &remote_id, None)?;
    remove_mount_section(&remote_id)?;
    remove_persistent_remote(&remote_id)?;
    refresh_remote_state(&state)
}

/// Does nothing if the file does not exist.
fn rename_in_json_file(path: Option<PathBuf>, old: &str, new: &str) -> Result<(), String> {
    let Some(path) = path.filter(|path| path.exists()) else {
        return Ok(());
    };
    let text = fs::read_to_string(&path).map_err(|error| error.to_string())?;
    let mut value: serde_json::Value =
        serde_json::from_str(&text).map_err(|error| error.to_string())?;
    if let Some(remotes) = value
        .get_mut("remotes")
        .and_then(|item| item.as_object_mut())
    {
        if let Some(item) = remotes.remove(old) {
            remotes.insert(new.into(), item);
        }
    }
    write_json(&path, &value)
}

/// Keeps offline files, storage use, browser position and the search index of a
/// remote when its ID changes.
fn rename_persistent_remote(old: &str, new: &str, display: &str) -> Result<(), String> {
    if old == new {
        return Ok(());
    }
    offline_manifest::rename_remote(old, new)?;
    let usage_cache = home_relative(&[".local", "state", "mountlet", "usage-cache.json"]);
    rename_in_json_file(usage_cache, old, new)?;
    browser_memory::rename_remote(old, new)?;
    metadata_index::rename_remote(old, new, display)
}

/// Forgets the search index and the browser position. The storage use stays until a
/// remote with the same ID replaces it.
fn remove_persistent_remote(remote_id: &str) -> Result<(), String> {
    metadata_index::forget_remote(remote_id)?;
    browser_memory::forget_remote(remote_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use std::env;

    // The account to copy from can use rclone's client, and then has none to copy.
    #[test]
    fn reusing_an_account_without_a_client_stores_rclone_as_the_source() {
        let config = env::temp_dir().join(format!("mountlet-reuse-{}.conf", std::process::id()));
        fs::write(
            &config,
            "[shared]\ntype = drive\n[own]\ntype = drive\nclient_id = id\nclient_secret = s\n",
        )
        .unwrap();
        let stored = |account: &str| {
            let request = CreateRemoteRequest {
                alias: "New".into(),
                provider: "drive".into(),
                provider_label: "Drive".into(),
                fields: HashMap::from([(
                    "mountlet_oauth_client".into(),
                    format!("reuse:{account}"),
                )]),
                google_account: String::new(),
                remote_path: String::new(),
            };
            let options = new_remote_options(&request, &config).unwrap();
            assert_eq!(options["mountlet_oauth_reuse_from"], account);
            (
                options["mountlet_oauth_client"].clone(),
                options.get("client_id").cloned(),
            )
        };
        assert_eq!(stored("shared"), ("rclone".into(), None));
        assert_eq!(stored("own"), ("custom".into(), Some("id".into())));
        fs::remove_file(config).unwrap();
    }

    #[test]
    fn new_remote_gets_its_options_without_answers_for_the_sign_in() {
        let request = |provider: &str, fields: &[(&str, &str)]| CreateRemoteRequest {
            alias: "New".into(),
            provider: provider.into(),
            provider_label: String::new(),
            fields: fields
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect(),
            google_account: String::new(),
            remote_path: String::new(),
        };
        let options = |provider, fields: &[(&str, &str)]| -> BTreeMap<String, String> {
            let request = request(provider, fields);
            let options = new_remote_options(&request, Path::new("unused")).unwrap();
            options.into_iter().collect()
        };
        let expected = |fields: &[(&str, &str)]| -> BTreeMap<String, String> {
            fields
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect()
        };
        assert_eq!(
            options("webdav", &[("pass", "-p x"), ("bearer_token", "")]),
            expected(&[("type", "webdav"), ("pass", "-p x")])
        );
        assert_eq!(
            options(
                "box",
                &[
                    ("config_is_local", "false"),
                    ("mountlet_oauth_client", "rclone")
                ]
            ),
            expected(&[
                ("type", "box"),
                ("mountlet_oauth_client", "rclone"),
                ("mountlet_oauth_local", "false")
            ])
        );
    }
}
