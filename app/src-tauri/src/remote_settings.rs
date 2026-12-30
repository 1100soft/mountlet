//! Creates, edits, renames and deletes remotes.
//!
//! A secret that is already stored never goes to the page, which gets a mask
//! instead.

use crate::app_state::{append_rclone_log, AppState, Remote};
use crate::child_process::Command;
use crate::google_accounts::sign_in_url;
use crate::mount_settings::*;
use crate::oauth_clients::*;
use crate::paths::*;
use crate::provider_fields::*;
use crate::rclone_config::*;
use crate::rclone_messages::Failure;
use crate::rclone_process::{obscure_secret, output_text};
use crate::redaction::redact_sensitive_text;
use crate::remote_paths::*;
use crate::remotes::refresh_remote_state;
use crate::{metadata_database, offline_manifest_path};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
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
    if new_id != remote.id
        && read_rclone_section(config, &new_id).is_ok_and(|values| !values.is_empty())
    {
        return Err(format!("{new_id} already exists in rclone.conf.").into());
    }
    let updates = changed_options(&remote, &request, config, state.rclone.as_deref())?;
    write_rclone_section(config, &remote.id, &new_id, &updates)?;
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
    let config = state.config_file()?;
    create_rclone_config(config)?;
    if !read_rclone_section(config, &remote_id)?.is_empty() {
        return Err(format!("{remote_id} already exists in rclone.conf.").into());
    }
    let rclone = state.rclone.as_deref().ok_or("rclone is unavailable")?;
    let options = new_remote_options(&request, config)?;
    let mut command = create_command(
        rclone,
        config,
        &remote_id,
        &request.provider,
        &options.rclone,
    );
    let output = command.output().map_err(|error| error.to_string())?;
    if !output.status.success() {
        let failure = Failure::from_rclone(output_text(&output));
        append_rclone_log(&state, redact_sensitive_text(failure.log_text()));
        return Err(failure);
    }
    if !options.mountlet.is_empty() {
        write_rclone_section(config, &remote_id, &remote_id, &options.mountlet)?;
    }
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

fn create_command(
    rclone: &str,
    config: &Path,
    remote_id: &str,
    provider: &str,
    options: &BTreeMap<String, String>,
) -> std::process::Command {
    let mut command = Command::new(rclone);
    // After `--`, a password that starts with a dash is not taken for a flag.
    command.args(["--config"]).arg(config).args([
        "config",
        "create",
        "--non-interactive",
        "--",
        remote_id,
        provider,
    ]);
    for (key, value) in options {
        command.args([key, value]);
    }
    command
}

struct NewRemoteOptions {
    /// For `rclone config create`.
    rclone: BTreeMap<String, String>,
    /// Added afterwards, because rclone does not know them.
    mountlet: HashMap<String, String>,
}

fn new_remote_options(
    request: &CreateRemoteRequest,
    config: &Path,
) -> Result<NewRemoteOptions, String> {
    let provider = request.provider.as_str();
    let mut fields = request.fields.clone();
    let mut own_options = HashMap::new();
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
        fields.remove("mountlet_oauth_client");
        if let Some(reference) = source.strip_prefix("reuse:") {
            own_options.insert("mountlet_oauth_reuse_from".into(), reference.into());
        }
        own_options.insert("mountlet_oauth_client".into(), choice);
        if let Some(local) = fields.get("config_is_local") {
            own_options.insert("mountlet_oauth_local".into(), local.clone());
        }
    } else {
        apply_embedded_oauth_credentials(provider, &mut fields);
    }
    if is_oauth_provider(provider) {
        fields
            .entry("config_is_local".into())
            .or_insert_with(|| "true".into());
    }
    fields.retain(|_, value| !value.trim().is_empty());
    let account = request.google_account.trim();
    if !account.is_empty() && matches!(provider, "drive" | "gphotos") {
        own_options.insert("mountlet_google_account".into(), account.into());
        own_options.insert("auth_url".into(), sign_in_url(account));
    }
    Ok(NewRemoteOptions {
        rclone: fields.into_iter().collect(),
        mountlet: own_options,
    })
}

/// Removes the remote from this computer. Files in the cloud stay.
#[tauri::command]
pub(crate) fn delete_remote(
    remote_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    if remote_mount_path(&remote_id).is_ok_and(|path| path_is_mounted(&path)) {
        return Err("Unmount this remote before deleting it.".into());
    }
    let config = state.config_file()?;
    remove_rclone_section(config, &remote_id)?;
    remove_mount_section(&remote_id)?;
    remove_persistent_remote(&remote_id)?;
    refresh_remote_state(&state)
}

/// Edits one of Mountlet's own JSON files. Does nothing if the file does not exist.
fn edit_json_file(
    path: Option<PathBuf>,
    edit: impl Fn(&mut serde_json::Value),
) -> Result<(), String> {
    let Some(path) = path else {
        return Ok(());
    };
    let Ok(text) = fs::read_to_string(&path) else {
        return Ok(());
    };
    let mut value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    edit(&mut value);
    let text = serde_json::to_vec_pretty(&value).map_err(|error| error.to_string())?;
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, text).map_err(|error| error.to_string())?;
    fs::rename(temporary, path).map_err(|error| error.to_string())
}

fn rename_key(value: &mut serde_json::Value, container: &str, old: &str, new: &str) {
    if let Some(values) = value
        .get_mut(container)
        .and_then(|item| item.as_object_mut())
    {
        if let Some(item) = values.remove(old) {
            values.insert(new.into(), item);
        }
    }
}

/// The search index, if there is one.
fn open_metadata_index() -> Result<Option<rusqlite::Connection>, String> {
    let Some(database) = metadata_database().filter(|path| path.exists()) else {
        return Ok(None);
    };
    let connection = rusqlite::Connection::open(database).map_err(|error| error.to_string())?;
    // Older versions did not have this table.
    connection.execute_batch("CREATE TABLE IF NOT EXISTS index_state (remote_name TEXT PRIMARY KEY, complete INTEGER NOT NULL DEFAULT 0, completed_at REAL NOT NULL DEFAULT 0);").map_err(|error| error.to_string())?;
    Ok(Some(connection))
}

fn browser_memory_file() -> Option<PathBuf> {
    home_relative(&[".local", "state", "mountlet", "browser.json"])
}

/// Keeps offline files, storage use, browser position and the search index of a
/// remote when its ID changes.
fn rename_persistent_remote(old: &str, new: &str, display: &str) -> Result<(), String> {
    if old == new {
        return Ok(());
    }
    let usage_cache = home_relative(&[".local", "state", "mountlet", "usage-cache.json"]);
    for path in [offline_manifest_path(), usage_cache] {
        edit_json_file(path, |value| rename_key(value, "remotes", old, new))?;
    }
    edit_json_file(browser_memory_file(), |value| {
        rename_key(value, "paths", old, new);
        rename_key(value, "selections", old, new);
    })?;
    if let Some(root) = offline_root() {
        let source = root.join(mount_slug(old));
        let destination = root.join(mount_slug(new));
        if source.exists() && !destination.exists() {
            fs::rename(source, destination).map_err(|error| error.to_string())?;
        }
    }
    if let Some(connection) = open_metadata_index()? {
        connection
            .execute(
                "UPDATE entries SET remote_name = ?1, remote_display = ?2 WHERE remote_name = ?3",
                rusqlite::params![new, display, old],
            )
            .map_err(|error| error.to_string())?;
        connection
            .execute(
                "UPDATE index_state SET remote_name = ?1 WHERE remote_name = ?2",
                rusqlite::params![new, old],
            )
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Forgets the search index and the browser position. Offline files and storage use
/// stay, and a new remote with the same ID takes them over.
fn remove_persistent_remote(remote_id: &str) -> Result<(), String> {
    if let Some(connection) = open_metadata_index()? {
        for table in ["entries", "index_state"] {
            connection
                .execute(
                    &format!("DELETE FROM {table} WHERE remote_name = ?1"),
                    [remote_id],
                )
                .map_err(|error| error.to_string())?;
        }
    }
    edit_json_file(browser_memory_file(), |value| {
        for container in ["paths", "selections"] {
            if let Some(values) = value
                .get_mut(container)
                .and_then(|item| item.as_object_mut())
            {
                values.remove(remote_id);
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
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
            assert_eq!(options.mountlet["mountlet_oauth_reuse_from"], account);
            (
                options.mountlet["mountlet_oauth_client"].clone(),
                options.rclone.get("client_id").cloned(),
            )
        };
        assert_eq!(stored("shared"), ("rclone".into(), None));
        assert_eq!(stored("own"), ("custom".into(), Some("id".into())));
        fs::remove_file(config).unwrap();
    }

    #[test]
    fn option_values_cannot_become_rclone_flags() {
        let options = BTreeMap::from([("pass".into(), "-secret".into())]);
        let command = create_command("rclone", Path::new("c.conf"), "Dav", "webdav", &options);
        let arguments: Vec<_> = command
            .get_args()
            .map(|part| part.to_str().unwrap())
            .collect();
        let end_of_flags = arguments.iter().position(|part| *part == "--").unwrap();
        assert_eq!(
            arguments[end_of_flags + 1..],
            ["Dav", "webdav", "pass", "-secret"]
        );
    }
}
