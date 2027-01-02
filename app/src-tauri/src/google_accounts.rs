//! The Google Drive and Google Photos remotes that share one card.
//!
//! Remotes are matched by the saved account address, never by name or token. Each
//! service has its own sign-in, so nothing here copies a token. Nothing here uses
//! the network or starts rclone.

use crate::app_state::{AppState, Remote};
use crate::mount_settings::{mount_settings, update_mount_section, RemoteMountSettings};
use crate::oauth_clients::{embedded_oauth_credentials, resolve_oauth_reuse};
use crate::rclone_config::{append_remote_section, read_rclone_section, write_rclone_section};
use crate::remotes::refresh_remote_state;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Gives every Google remote its card at startup. Includes remotes that are not
/// set up yet.
#[tauri::command]
pub(crate) fn reconcile_google_remotes(state: tauri::State<'_, AppState>) -> Result<(), String> {
    let mut processed = HashSet::new();
    for remote in state.remote_list()? {
        if matches!(remote.provider.as_str(), "drive" | "gphotos")
            && !processed.contains(&remote.id)
        {
            processed.extend(ensure_google_pair(remote.id, None, state.clone())?);
        }
    }
    Ok(())
}

/// Google's sign-in page with this account already chosen.
pub(crate) fn sign_in_url(account: &str) -> String {
    format!(
        "https://accounts.google.com/o/oauth2/auth?login_hint={}",
        url_query_value(account)
    )
}

/// Encodes a value for an address.
pub(crate) fn url_query_value(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// The saved account address. rclone does not store one, so remotes from outside
/// Mountlet often have none and are then never matched.
pub(crate) fn google_account(values: &HashMap<String, String>) -> Option<String> {
    [
        "mountlet_google_account",
        "account",
        "email",
        "user",
        "username",
    ]
    .iter()
    .filter_map(|key| values.get(*key))
    .map(|value| value.trim().to_ascii_lowercase())
    .find(|value| value.contains('@') && !value.chars().any(char::is_whitespace))
}

/// The remote for the other service of the same account, if it has no card yet.
fn matching_google_companion(
    config: &Path,
    source: &HashMap<String, String>,
    other: &str,
    candidates: &[Remote],
) -> Option<String> {
    let account = google_account(source)?;
    candidates
        .iter()
        .filter(|remote| remote.provider == other && remote.google_group.is_none())
        .find(|remote| {
            read_rclone_section(config, &remote.id)
                .ok()
                .and_then(|values| google_account(&values))
                .as_ref()
                == Some(&account)
        })
        .map(|remote| remote.id.clone())
}

/// Makes sure that a Google remote shares a card with one for the other service,
/// and returns both IDs. `companion_id` is the person's own choice.
#[tauri::command]
pub(crate) fn ensure_google_pair(
    remote_id: String,
    companion_id: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let (companion, created) = ensure_google_pair_in_config(
        state.config_file()?,
        &remote_id,
        companion_id,
        &state.remote_list()?,
    )?;
    if created {
        // The card has one setting for mounting at startup.
        let auto_mount = mount_settings()
            .get(&remote_id)
            .and_then(|settings| settings.auto_mount);
        update_mount_section(
            &companion,
            &companion,
            &RemoteMountSettings {
                auto_mount,
                ..RemoteMountSettings::default()
            },
        )?;
    }
    refresh_remote_state(&state)?;
    Ok(vec![remote_id, companion])
}

/// The ID of the companion, and whether it was created.
fn ensure_google_pair_in_config(
    config: &Path,
    remote_id: &str,
    companion_id: Option<String>,
    candidates: &[Remote],
) -> Result<(String, bool), String> {
    let source = read_rclone_section(config, remote_id)?;
    let other = match source.get("type").map(String::as_str) {
        Some("drive") => "gphotos",
        Some("gphotos") => "drive",
        _ => return Err("Only Google Drive and Photos can be paired.".into()),
    };
    let group = source
        .get("mountlet_google_group")
        .cloned()
        .unwrap_or_else(|| format!("google-{}-{}", std::process::id(), rand::random::<u64>()));
    if let Some(paired) = candidates
        .iter()
        .find(|remote| remote.provider == other && remote.google_group.as_deref() == Some(&group))
    {
        return Ok((paired.id.clone(), false));
    }
    let existing =
        companion_id.or_else(|| matching_google_companion(config, &source, other, candidates));
    let created = existing.is_none();
    let companion = match existing {
        Some(id) if id == remote_id => return Err("Choose the other Google service.".into()),
        Some(id) => {
            let saved = read_rclone_section(config, &id)?;
            if saved.get("type").map(String::as_str) != Some(other)
                || saved.contains_key("mountlet_google_group")
            {
                return Err(
                    "The companion must be an unpaired remote for the other Google service.".into(),
                );
            }
            id
        }
        None => {
            // rclone's own setup would start a sign-in. The person signs in later.
            let id = new_companion_id(config, remote_id, other)?;
            append_remote_section(config, &id, &new_companion(config, &source, other)?)?;
            id
        }
    };
    link_google_sections(config, remote_id, &companion, &group)?;
    Ok((companion, created))
}

fn new_companion_id(config: &Path, remote_id: &str, provider: &str) -> Result<String, String> {
    let alias = remote_id
        .rsplit_once("__")
        .map_or(remote_id, |(alias, _)| alias)
        .replace('@', " ");
    let label = if provider == "drive" {
        "Drive"
    } else {
        "Google Photos"
    };
    let mut id = format!("{alias}__{label}");
    let mut number = 2;
    while !read_rclone_section(config, &id)?.is_empty() {
        id = format!("{alias}__{label} {number}");
        number += 1;
    }
    Ok(id)
}

/// Options for a new remote with the account and the client choice of `source`.
/// Has no token, and gets the client that belongs to its own service.
fn new_companion(
    config: &Path,
    source: &HashMap<String, String>,
    provider: &str,
) -> Result<HashMap<String, String>, String> {
    let (embedded_id, embedded_secret) = embedded_oauth_credentials(provider);
    let shared = source.get("mountlet_google_shared_client");
    let client = match shared
        .or_else(|| source.get("mountlet_oauth_client"))
        .map(String::as_str)
    {
        Some(inherited @ ("mountlet" | "rclone")) => inherited,
        _ if embedded_id.is_some_and(|id| !id.trim().is_empty()) => "mountlet",
        _ => "rclone",
    };
    let local = source.get("mountlet_oauth_local");
    let mut fields = HashMap::from([
        ("type".into(), provider.into()),
        ("mountlet_oauth_client".into(), client.into()),
        (
            "mountlet_oauth_local".into(),
            local.cloned().unwrap_or_else(|| "true".into()),
        ),
    ]);
    if let Some(account) = google_account(source) {
        fields.insert("auth_url".into(), sign_in_url(&account));
        fields.insert("mountlet_google_account".into(), account);
    }
    if client == "mountlet" {
        for (key, value) in [
            ("client_id", embedded_id),
            ("client_secret", embedded_secret),
        ] {
            fields.insert(key.into(), value.unwrap_or_default().into());
        }
    }
    let mut shared = shared;
    if let Some(reference) = shared
        .and_then(|value| value.strip_prefix("reuse:"))
        .or_else(|| source.get("mountlet_oauth_reuse_from").map(String::as_str))
    {
        let reused =
            resolve_oauth_reuse(provider, &format!("reuse:{reference}"), config, &mut fields);
        // The other remote can be gone, if something else than Mountlet edited the file. The
        // card still gets its second service, with the client chosen above.
        if let Ok(choice) = reused {
            fields.insert("mountlet_oauth_client".into(), choice);
            fields.insert("mountlet_oauth_reuse_from".into(), reference.into());
        } else {
            shared = None;
        }
    }
    if let Some(shared) = shared {
        fields.insert("mountlet_google_shared_client".into(), shared.clone());
    }
    Ok(fields)
}

/// Stores the group in both remotes, which puts them on one card.
fn link_google_sections(
    config: &Path,
    source: &str,
    companion: &str,
    group: &str,
) -> Result<(), String> {
    let first = read_rclone_section(config, source)?;
    let second = read_rclone_section(config, companion)?;
    if !matches!(
        (
            first.get("type").map(String::as_str),
            second.get("type").map(String::as_str)
        ),
        (Some("drive"), Some("gphotos")) | (Some("gphotos"), Some("drive"))
    ) {
        return Err("A Google card requires one Drive and one Photos remote.".into());
    }
    if group.is_empty()
        || [&first, &second].iter().any(|values| {
            values
                .get("mountlet_google_group")
                .is_some_and(|saved| saved != group)
        })
    {
        return Err("A Google service is already linked to another card.".into());
    }
    for id in [source, companion] {
        write_rclone_section(
            config,
            id,
            id,
            &HashMap::from([("mountlet_google_group".into(), group.into())]),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;

    #[test]
    fn automatic_google_pairing_matches_accounts_and_provisions_without_oauth() {
        let path = env::temp_dir().join(format!(
            "mountlet-google-auto-{}-{}.conf",
            std::process::id(),
            rand::random::<u64>()
        ));
        let candidates = || -> Vec<Remote> {
            fs::read_to_string(&path)
                .unwrap()
                .lines()
                .filter_map(|line| {
                    line.strip_prefix('[')
                        .and_then(|line| line.strip_suffix(']'))
                })
                .map(|id| {
                    let raw = read_rclone_section(&path, id).unwrap();
                    Remote {
                        id: id.into(),
                        name: id.into(),
                        provider: raw["type"].clone(),
                        provider_label: String::new(),
                        google_group: raw.get("mountlet_google_group").cloned(),
                        configured: raw.contains_key("token"),
                        mounted: false,
                        used_bytes: None,
                        total_bytes: None,
                    }
                })
                .collect()
        };
        fs::write(&path, "[drive-a]\ntype = drive\nmountlet_google_account = User@Example.com\nclient_id = original-drive-client\ntoken = drive-token\n\n[photos-b]\ntype = gphotos\nemail = other@example.com\ntoken = unrelated-token\n\n[photos-a]\ntype = gphotos\naccount = user@example.com\nclient_id = original-photos-client\ntoken = photos-token\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        }
        let (companion, created) =
            ensure_google_pair_in_config(&path, "drive-a", None, &candidates()).unwrap();
        assert_eq!(companion, "photos-a");
        assert!(!created);
        for (id, client, token) in [
            ("drive-a", "original-drive-client", "drive-token"),
            ("photos-a", "original-photos-client", "photos-token"),
        ] {
            let raw = read_rclone_section(&path, id).unwrap();
            assert_eq!(raw["client_id"], client);
            assert_eq!(raw["token"], token);
        }
        assert!(!read_rclone_section(&path, "photos-b")
            .unwrap()
            .contains_key("mountlet_google_group"));
        let linked = fs::read_to_string(&path).unwrap();
        assert!(
            !ensure_google_pair_in_config(&path, "photos-a", None, &candidates())
                .unwrap()
                .1
        );
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            linked,
            "repeat launches must not rewrite linked config"
        );

        let (added_id, created) =
            ensure_google_pair_in_config(&path, "photos-b", None, &candidates()).unwrap();
        assert!(created);
        let added = read_rclone_section(&path, &added_id).unwrap();
        assert_eq!(added["type"], "drive");
        assert_eq!(added["mountlet_google_account"], "other@example.com");
        assert!(!added.contains_key("token"));
        assert!(matches!(
            added["mountlet_oauth_client"].as_str(),
            "mountlet" | "rclone"
        ));
        assert_ne!(
            added.get("client_id").map(String::as_str),
            Some("original-photos-client")
        );
        let provisioned = fs::read_to_string(&path).unwrap();
        assert!(
            !ensure_google_pair_in_config(&path, "photos-b", None, &candidates())
                .unwrap()
                .1
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), provisioned);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }

        // Unknown accounts, even with similar card names, must not be merged.
        fs::write(
            &path,
            "[same__Drive]\ntype = drive\ntoken = saved\n\n[same__Photos]\ntype = gphotos\n",
        )
        .unwrap();
        assert_eq!(
            google_account(&HashMap::from([("email".into(), " U@Example.com ".into())])).as_deref(),
            Some("u@example.com")
        );
        let (photos, _) =
            ensure_google_pair_in_config(&path, "same__Drive", None, &candidates()).unwrap();
        assert_ne!(photos, "same__Photos");
        let (drive, _) =
            ensure_google_pair_in_config(&path, "same__Photos", None, &candidates()).unwrap();
        assert_ne!(drive, "same__Drive");
        assert_ne!(
            read_rclone_section(&path, "same__Drive").unwrap()["mountlet_google_group"],
            read_rclone_section(&path, "same__Photos").unwrap()["mountlet_google_group"]
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_missing_client_source_does_not_stop_the_second_service() {
        let path = env::temp_dir().join(format!("mountlet-google-gone-{}", std::process::id()));
        fs::write(&path, "[A__Drive]\ntype = drive\nclient_id = id\ntoken = t\nmountlet_oauth_client = custom\nmountlet_oauth_reuse_from = Gone\nmountlet_google_shared_client = reuse:Gone\n").unwrap();
        let (id, created) = ensure_google_pair_in_config(&path, "A__Drive", None, &[]).unwrap();
        assert!(created);
        let photos = read_rclone_section(&path, &id).unwrap();
        assert_eq!(photos["type"], "gphotos");
        assert_ne!(photos["mountlet_oauth_client"], "custom");
        assert!(!photos.contains_key("mountlet_oauth_reuse_from"));
        assert!(!photos.contains_key("mountlet_google_shared_client"));
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn google_pairing_preserves_service_credentials_and_rejects_regrouping() {
        let path = env::temp_dir().join(format!(
            "mountlet-google-pair-{}-{}.conf",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::write(&path, "[drive]\ntype = drive\nclient_id = drive-client\nclient_secret = drive-secret\ntoken = drive-token\nroot_folder_id = saved-root\n\n[photos]\ntype = gphotos\nclient_id = photos-client\nclient_secret = photos-secret\ntoken = photos-token\n\n[unrelated]\ntype = drive\n").unwrap();
        let first = read_rclone_section(&path, "drive").unwrap();
        let second = read_rclone_section(&path, "photos").unwrap();
        assert!(link_google_sections(&path, "drive", "unrelated", "group").is_err());
        assert!(link_google_sections(&path, "drive", "missing", "group").is_err());
        assert!(link_google_sections(&path, "drive", "photos", "").is_err());
        link_google_sections(&path, "drive", "photos", "group").unwrap();
        for (id, original) in [("drive", first), ("photos", second)] {
            let mut linked = read_rclone_section(&path, id).unwrap();
            assert_eq!(
                linked.remove("mountlet_google_group").as_deref(),
                Some("group")
            );
            assert_eq!(linked, original);
        }
        link_google_sections(&path, "photos", "drive", "group").unwrap();
        let linked = fs::read_to_string(&path).unwrap();
        assert!(link_google_sections(&path, "drive", "photos", "different-group").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), linked);
        fs::remove_file(path).unwrap();
    }
}
