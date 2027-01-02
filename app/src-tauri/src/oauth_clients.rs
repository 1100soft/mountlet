//! OAuth clients: the registrations with which rclone asks a service for access.
//!
//! A remote uses one of three sources, stored as `mountlet_oauth_client`:
//! `mountlet` (part of this build), `rclone` (shared by all rclone users) or
//! `custom` (from the person). The page can also send `reuse:<remote>` to copy the
//! client of another Google remote.
//!
//! A client ID and its secret belong together, and a token belongs to the client
//! that got it. Never mix two registrations, and remove the token when the client
//! changes. See `docs/oauth-clients.md` for how the builds get their clients.

use crate::app_state::AppState;
use crate::google_accounts::google_account;
use crate::provider_fields::SECRET_FIELD_MASK;
use crate::rclone_config::{
    parse_rclone_config, read_rclone_section, write_rclone_section, RcloneSection,
};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

/// Services that rclone signs in to with the browser.
const OAUTH_PROVIDERS: [&str; 6] = ["drive", "gphotos", "dropbox", "onedrive", "box", "pcloud"];

pub(crate) fn is_oauth_provider(provider: &str) -> bool {
    OAUTH_PROVIDERS.contains(&provider)
}

/// The ID and secret in this build. Absent in builds without the release secrets.
pub(crate) fn embedded_oauth_credentials(
    provider: &str,
) -> (Option<&'static str>, Option<&'static str>) {
    match provider {
        "drive" => (
            option_env!("MOUNTLET_DRIVE_CLIENT_ID"),
            option_env!("MOUNTLET_DRIVE_CLIENT_SECRET"),
        ),
        "gphotos" => (
            option_env!("MOUNTLET_GPHOTOS_CLIENT_ID"),
            option_env!("MOUNTLET_GPHOTOS_CLIENT_SECRET"),
        ),
        "dropbox" => (
            option_env!("MOUNTLET_DROPBOX_CLIENT_ID"),
            option_env!("MOUNTLET_DROPBOX_CLIENT_SECRET"),
        ),
        "onedrive" => (
            option_env!("MOUNTLET_ONEDRIVE_CLIENT_ID"),
            option_env!("MOUNTLET_ONEDRIVE_CLIENT_SECRET"),
        ),
        "box" => (
            option_env!("MOUNTLET_BOX_CLIENT_ID"),
            option_env!("MOUNTLET_BOX_CLIENT_SECRET"),
        ),
        "pcloud" => (
            option_env!("MOUNTLET_PCLOUD_CLIENT_ID"),
            option_env!("MOUNTLET_PCLOUD_CLIENT_SECRET"),
        ),
        _ => (None, None),
    }
}

/// Which services have a Mountlet client in this build.
#[tauri::command]
pub(crate) fn oauth_client_availability() -> HashMap<&'static str, bool> {
    OAUTH_PROVIDERS
        .into_iter()
        .map(|provider| {
            (
                provider,
                embedded_oauth_credentials(provider)
                    .0
                    .is_some_and(|id| !id.trim().is_empty()),
            )
        })
        .collect()
}

/// The source of a remote. Works it out for remotes that older versions or rclone
/// itself created.
pub(crate) fn oauth_client_source<'a>(
    values: &'a HashMap<String, String>,
    embedded: (Option<&str>, Option<&str>),
) -> &'a str {
    if let Some(source) = values
        .get("mountlet_oauth_client")
        .filter(|s| matches!(s.as_str(), "mountlet" | "rclone" | "custom"))
    {
        return source;
    }
    let id = values
        .get("client_id")
        .map(|s| s.trim())
        .unwrap_or_default();
    if !id.is_empty() && embedded.0.is_some_and(|value| value.trim() == id) {
        "mountlet"
    } else if !id.is_empty() || values.get("client_secret").is_some_and(|s| !s.is_empty()) {
        "custom"
    } else {
        "rclone"
    }
}

/// The options to change in `rclone.conf` when the person saves a client.
///
/// `current` is the stored remote and `submitted` the form. An unchanged `mountlet`
/// client is kept as it is, even if this build has a newer one, because a new
/// client would need a new sign-in.
pub(crate) fn oauth_client_updates(
    source: &str,
    current: &HashMap<String, String>,
    submitted: &HashMap<String, String>,
    embedded: (Option<&str>, Option<&str>),
) -> Result<HashMap<String, String>, String> {
    let old_source = oauth_client_source(current, embedded);
    let mut updates = HashMap::from([("mountlet_oauth_client".into(), source.into())]);
    match source {
        "mountlet" | "rclone" if source == old_source => {}
        "mountlet" => {
            let id = embedded
                .0
                .filter(|id| !id.trim().is_empty())
                .ok_or("This build does not include a Mountlet client for this provider.")?;
            updates.insert("client_id".into(), id.into());
            updates.insert(
                "client_secret".into(),
                embedded.1.unwrap_or_default().into(),
            );
        }
        "rclone" => {
            updates.insert("client_id".into(), String::new());
            updates.insert("client_secret".into(), String::new());
        }
        "custom" => {
            let id = submitted
                .get("client_id")
                .map(|s| s.trim())
                .unwrap_or_default();
            if id.is_empty() {
                return Err("Enter a custom client ID.".into());
            }
            let secret = submitted
                .get("client_secret")
                .map(String::as_str)
                .unwrap_or_default();
            let id_changed = current
                .get("client_id")
                .map(|s| s.trim())
                .unwrap_or_default()
                != id;
            updates.insert("client_id".into(), id.into());
            if !secret.is_empty() && secret != SECRET_FIELD_MASK {
                updates.insert("client_secret".into(), secret.into());
            } else if old_source != "custom" || id_changed {
                updates.insert("client_secret".into(), String::new());
            }
        }
        _ => return Err("Unknown OAuth client source.".into()),
    }
    if source != old_source
        || ["client_id", "client_secret"].iter().any(|key| {
            updates
                .get(*key)
                .is_some_and(|value| value != current.get(*key).unwrap_or(&String::new()))
        })
    {
        updates.insert("token".into(), String::new());
    }
    Ok(updates)
}

/// Copies the client of another Google remote into `fields`, for `reuse:<remote>`.
///
/// The remote can be the other service of the same account. The client then comes
/// from the matching service, because Drive and Photos have separate ones. Returns
/// the source to store.
pub(crate) fn resolve_oauth_reuse(
    provider: &str,
    source: &str,
    config: &Path,
    fields: &mut HashMap<String, String>,
) -> Result<String, String> {
    let Some(remote_id) = source.strip_prefix("reuse:") else {
        return Ok(source.into());
    };
    if !matches!(provider, "drive" | "gphotos") {
        return Err("Client reuse is only supported for Google services.".into());
    }
    let mut saved = read_rclone_section(config, remote_id)?;
    if saved.get("type").map(String::as_str) != Some(provider) {
        let group = saved.get("mountlet_google_group").cloned();
        let account = google_account(&saved);
        saved = parse_rclone_config(config)?
            .into_iter()
            .map(|(_, values)| values)
            .find(|values| {
                values.get("type").map(String::as_str) == Some(provider)
                    && group
                        .as_ref()
                        .map(|group| values.get("mountlet_google_group") == Some(group))
                        .unwrap_or_else(|| {
                            account.as_ref().is_some_and(|account| {
                                google_account(values).as_ref() == Some(account)
                            })
                        })
            })
            .ok_or("The selected Google account has no matching service configuration.")?;
    }
    for key in ["client_id", "client_secret"] {
        fields.insert(key.into(), saved.get(key).cloned().unwrap_or_default());
    }
    Ok(if saved
        .get("client_id")
        .is_some_and(|id| !id.trim().is_empty())
    {
        "custom"
    } else {
        "rclone"
    }
    .into())
}

/// Updates the remotes that reuse the client of `old`, after that one got a new name or, with
/// `None`, was deleted. They have a copy of the client, so a deleted source changes nothing
/// except that the client is now their own.
pub(crate) fn follow_oauth_source(
    config: &Path,
    old: &str,
    new: Option<&str>,
) -> Result<(), String> {
    for (id, values) in parse_rclone_config(config)? {
        let mut updates = HashMap::new();
        for (key, prefix, own) in [
            ("mountlet_oauth_reuse_from", "", ""),
            ("mountlet_google_shared_client", "reuse:", "custom"),
        ] {
            let source = values.get(key).and_then(|value| value.strip_prefix(prefix));
            if source == Some(old) {
                let value = new.map_or(own.into(), |new| format!("{prefix}{new}"));
                updates.insert(key.to_string(), value);
            }
        }
        if !updates.is_empty() {
            write_rclone_section(config, &id, &id, &updates)?;
        }
    }
    Ok(())
}

pub(crate) fn apply_embedded_oauth_credentials(
    provider: &str,
    fields: &mut HashMap<String, String>,
) {
    apply_oauth_credentials(fields, embedded_oauth_credentials(provider));
}

fn apply_oauth_credentials(
    fields: &mut HashMap<String, String>,
    credentials: (Option<&str>, Option<&str>),
) {
    // Credentials belong to one registration: never fill half of a custom pair.
    if ["client_id", "client_secret"].iter().any(|key| {
        fields
            .get(*key)
            .is_some_and(|value| !value.trim().is_empty())
    }) {
        return;
    }
    let Some(client_id) = credentials.0.filter(|value| !value.trim().is_empty()) else {
        return;
    };
    fields.insert("client_id".into(), client_id.into());
    fields.insert(
        "client_secret".into(),
        credentials.1.unwrap_or_default().into(),
    );
}

/// A Google account whose client another remote can reuse.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DriveOauthSource {
    pub(crate) remote_id: String,
    pub(crate) label: String,
    pub(crate) drive_custom: bool,
    pub(crate) photos_custom: bool,
}

#[tauri::command]
pub(crate) fn drive_oauth_sources(state: tauri::State<'_, AppState>) -> Vec<DriveOauthSource> {
    let Some(config) = state.rclone_config.as_ref() else {
        return Vec::new();
    };
    let Ok(sections) = parse_rclone_config(config) else {
        return Vec::new();
    };
    google_oauth_sources(&sections)
}

pub(crate) fn google_oauth_sources(sections: &[RcloneSection]) -> Vec<DriveOauthSource> {
    let mut sources = Vec::new();
    for (name, values) in sections {
        if values.get("type").map(String::as_str) != Some("drive") {
            continue;
        }
        let label = google_account(values).unwrap_or_else(|| name.clone());
        let custom = |provider: &str, fields: &HashMap<String, String>| {
            oauth_client_source(fields, embedded_oauth_credentials(provider)) == "custom"
                && fields
                    .get("client_id")
                    .is_some_and(|id| !id.trim().is_empty())
        };
        let photos_custom = sections.iter().any(|(_, photos)| {
            photos.get("type").map(String::as_str) == Some("gphotos")
                && values.get("mountlet_google_group").map_or_else(
                    || {
                        google_account(values)
                            .is_some_and(|account| google_account(photos) == Some(account))
                    },
                    |group| photos.get("mountlet_google_group") == Some(group),
                )
                && custom("gphotos", photos)
        });
        sources.push(DriveOauthSource {
            remote_id: name.clone(),
            label,
            drive_custom: custom("drive", values),
            photos_custom,
        });
    }
    sources
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::fs;

    #[test]
    fn google_custom_sources_include_partial_clients_without_tokens() {
        let section = |name: &str, provider: &str, group: &str, source: &str| {
            (
                name.into(),
                HashMap::from([
                    ("type".into(), provider.into()),
                    ("mountlet_google_group".into(), group.into()),
                    (
                        "mountlet_google_account".into(),
                        "fixture@example.com".into(),
                    ),
                    ("mountlet_oauth_client".into(), source.into()),
                    ("client_id".into(), "fixture-id".into()),
                ]),
            )
        };
        let mut sections = vec![
            section("drive", "drive", "one", "custom"),
            section("photos", "gphotos", "one", "mountlet"),
            section("other-photos", "gphotos", "two", "custom"),
        ];
        let sources = google_oauth_sources(&sections);
        assert_eq!(sources.len(), 1);
        assert!(sources[0].drive_custom);
        assert!(
            !sources[0].photos_custom,
            "same email must not cross group boundaries"
        );
        sections[1]
            .1
            .insert("mountlet_oauth_client".into(), "custom".into());
        assert!(google_oauth_sources(&sections)[0].photos_custom);
        sections[0]
            .1
            .insert("mountlet_oauth_client".into(), "rclone".into());
        assert!(!google_oauth_sources(&sections)[0].drive_custom);
        assert!(google_oauth_sources(&sections)[0].photos_custom);
    }

    #[test]
    fn google_account_client_reuse_resolves_each_service_independently() {
        let path = env::temp_dir().join(format!(
            "mountlet-google-reuse-{}-{}.conf",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::write(&path, "[drive]\ntype = drive\nmountlet_google_group = pair\nmountlet_google_account = fixture@example.com\nclient_id = drive-id\nclient_secret = drive-secret\ntoken = drive-token\n\n[unrelated-photos]\ntype = gphotos\nmountlet_google_group = other-pair\nmountlet_google_account = fixture@example.com\nclient_id = unrelated-id\n\n[photos]\ntype = gphotos\nmountlet_google_group = pair\nclient_id = photos-id\nclient_secret = photos-secret\ntoken = photos-token\n\n[default]\ntype = drive\n").unwrap();
        for (provider, id, secret) in [
            ("drive", "drive-id", "drive-secret"),
            ("gphotos", "photos-id", "photos-secret"),
        ] {
            let mut fields = HashMap::new();
            assert_eq!(
                resolve_oauth_reuse(provider, "reuse:drive", &path, &mut fields).unwrap(),
                "custom"
            );
            assert_eq!(fields["client_id"], id);
            assert_eq!(fields["client_secret"], secret);
            assert!(!fields.contains_key("token"));
        }
        let mut fields = HashMap::new();
        assert_eq!(
            resolve_oauth_reuse("drive", "reuse:default", &path, &mut fields).unwrap(),
            "rclone"
        );
        assert!(fields["client_id"].is_empty());
        assert!(resolve_oauth_reuse("dropbox", "reuse:drive", &path, &mut fields).is_err());
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn reused_clients_follow_their_source() {
        let path =
            env::temp_dir().join(format!("mountlet-oauth-follow-{}.conf", std::process::id()));
        let user = "[user]\ntype = drive\nclient_id = id\ntoken = t\nmountlet_oauth_reuse_from = Old\nmountlet_google_shared_client = reuse:Old\n";
        let other = "[other]\ntype = drive\nmountlet_oauth_reuse_from = Older\nmountlet_google_shared_client = mountlet\n";
        fs::write(&path, format!("{user}{other}")).unwrap();
        follow_oauth_source(&path, "Old", Some("New")).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("{}{other}", user.replace("Old", "New"))
        );
        follow_oauth_source(&path, "New", None).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            format!("[user]\ntype = drive\nclient_id = id\ntoken = t\nmountlet_google_shared_client = custom\n{other}")
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn oauth_source_changes_persist_and_reuse_only_drive_credentials() {
        let path =
            env::temp_dir().join(format!("mountlet-oauth-source-{}.conf", std::process::id()));
        fs::write(&path, "[source]\ntype = drive\nclient_id = saved-id\nclient_secret = saved-secret\ntoken = old-token\n").unwrap();
        let old = read_rclone_section(&path, "source").unwrap();
        let mut fields = HashMap::new();
        assert!(resolve_oauth_reuse("dropbox", "reuse:source", &path, &mut fields).is_err());
        assert_eq!(
            resolve_oauth_reuse("drive", "reuse:source", &path, &mut fields).unwrap(),
            "custom"
        );
        assert_eq!(fields["client_secret"], "saved-secret");
        assert!(!fields.contains_key("token"));
        let updates = oauth_client_updates(
            "rclone",
            &old,
            &HashMap::new(),
            (Some("embedded-id"), Some("embedded-secret")),
        )
        .unwrap();
        write_rclone_section(&path, "source", "source", &updates).unwrap();
        let saved = read_rclone_section(&path, "source").unwrap();
        assert_eq!(saved["mountlet_oauth_client"], "rclone");
        assert_eq!(saved["type"], "drive");
        for key in ["client_id", "client_secret", "token"] {
            assert!(!saved.contains_key(key));
        }
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn explicit_oauth_sources_clear_credentials_without_mixing_registrations() {
        let embedded = (Some("mountlet-id"), Some("mountlet-secret"));
        let current = HashMap::from([
            ("client_id".into(), "custom-id".into()),
            ("client_secret".into(), "custom-secret".into()),
            ("token".into(), "old-token".into()),
        ]);
        assert_eq!(oauth_client_source(&current, embedded), "custom");
        let rclone = oauth_client_updates("rclone", &current, &HashMap::new(), embedded).unwrap();
        assert_eq!(rclone["client_id"], "");
        assert_eq!(rclone["client_secret"], "");
        assert_eq!(rclone["token"], "");
        let mountlet =
            oauth_client_updates("mountlet", &current, &HashMap::new(), embedded).unwrap();
        assert_eq!(mountlet["client_id"], "mountlet-id");
        assert_eq!(mountlet["client_secret"], "mountlet-secret");
        assert_eq!(mountlet["token"], "");
        assert!(oauth_client_updates("mountlet", &current, &HashMap::new(), (None, None)).is_err());
        assert!(oauth_client_updates("unknown", &current, &HashMap::new(), embedded).is_err());
        assert!(oauth_client_updates("custom", &current, &HashMap::new(), embedded).is_err());

        let masked = HashMap::from([
            ("client_id".into(), "custom-id".into()),
            ("client_secret".into(), SECRET_FIELD_MASK.into()),
        ]);
        let unchanged = oauth_client_updates("custom", &current, &masked, embedded).unwrap();
        assert!(!unchanged.contains_key("client_secret"));
        assert!(!unchanged.contains_key("token"));
        let mut changed = masked;
        changed.insert("client_id".into(), "new-custom-id".into());
        let updated = oauth_client_updates("custom", &current, &changed, embedded).unwrap();
        assert_eq!(updated["client_secret"], "");
        assert_eq!(updated["token"], "");
        changed.insert("client_secret".into(), "new-secret".into());
        assert_eq!(
            oauth_client_updates("custom", &current, &changed, embedded).unwrap()["client_secret"],
            "new-secret"
        );
    }

    #[test]
    fn existing_mountlet_clients_do_not_rotate_on_unrelated_edits() {
        let saved = HashMap::from([
            ("mountlet_oauth_client".into(), "mountlet".into()),
            ("client_id".into(), "old-mountlet-id".into()),
            ("client_secret".into(), "old-mountlet-secret".into()),
        ]);
        let updates = oauth_client_updates(
            "mountlet",
            &saved,
            &HashMap::new(),
            (Some("new-id"), Some("new-secret")),
        )
        .unwrap();
        assert_eq!(updates.len(), 1);
        assert_eq!(updates["mountlet_oauth_client"], "mountlet");
        assert_eq!(
            oauth_client_updates("mountlet", &saved, &HashMap::new(), (None, None)).unwrap(),
            updates
        );
    }

    #[test]
    fn oauth_defaults_preserve_registration_boundaries() {
        use super::apply_oauth_credentials;
        use std::collections::HashMap;
        for explicit in [
            vec![("client_id", "custom")],
            vec![("client_secret", "custom-secret")],
            vec![("client_id", "custom"), ("client_secret", "custom-secret")],
            vec![("client_id", "custom"), ("client_secret", "")],
        ] {
            let mut fields: HashMap<String, String> = explicit
                .into_iter()
                .map(|(key, value)| (key.into(), value.into()))
                .collect();
            let original = fields.clone();
            apply_oauth_credentials(&mut fields, (Some("embedded"), Some("embedded-secret")));
            assert_eq!(fields, original);
        }
        let mut fields = HashMap::from([("client_id".into(), "  ".into())]);
        apply_oauth_credentials(&mut fields, (None, Some("orphan-secret")));
        assert!(!fields.contains_key("client_secret"));
        apply_oauth_credentials(&mut fields, (Some("embedded"), Some("embedded-secret")));
        assert_eq!(fields["client_id"], "embedded");
        assert_eq!(fields["client_secret"], "embedded-secret");
        apply_oauth_credentials(&mut fields, (Some("other"), Some("other-secret")));
        assert_eq!(fields["client_id"], "embedded");
        assert_eq!(fields["client_secret"], "embedded-secret");
        let mut public_client = HashMap::new();
        apply_oauth_credentials(&mut public_client, (Some("public"), None));
        assert_eq!(public_client["client_id"], "public");
        assert_eq!(public_client["client_secret"], "");
    }
}
