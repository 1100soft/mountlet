//! The iCloud Drive and iCloud Photos remotes of one Apple Account.
//!
//! Both services accept the same Apple session, so one sign-in serves both.
//! Remotes are matched by `apple_id`, never by name.

use crate::rclone_config::{
    append_remote_section, parse_rclone_config, write_rclone_section, RcloneSection,
};
use std::collections::HashMap;
use std::path::Path;

/// `drive` or `photos`. rclone uses Drive when the option is absent.
pub(crate) fn icloud_service(fields: &HashMap<String, String>) -> &str {
    fields.get("service").map(String::as_str).unwrap_or("drive")
}

/// The same value for both remotes of an account, which puts them on one card.
pub(crate) fn icloud_group(
    sections: &[RcloneSection],
    id: &str,
    fields: &HashMap<String, String>,
) -> Option<String> {
    let (companion, _) = icloud_companion(sections, id, fields)?;
    let drive = if icloud_service(fields) == "photos" {
        companion
    } else {
        id
    };
    Some(format!("icloud:{drive}"))
}

/// The remote for the other service of the same account. `None` if an account has
/// several remotes for one service, because the right one is then unclear.
fn icloud_companion<'a>(
    sections: &'a [RcloneSection],
    id: &str,
    fields: &HashMap<String, String>,
) -> Option<&'a RcloneSection> {
    let account = fields.get("apple_id").filter(|value| !value.is_empty())?;
    let same_account = |candidate: &HashMap<String, String>| {
        candidate
            .get("type")
            .is_some_and(|value| value == "iclouddrive")
            && candidate
                .get("apple_id")
                .is_some_and(|value| value.eq_ignore_ascii_case(account))
    };
    let mut own = sections.iter().filter(|(_, candidate)| {
        same_account(candidate) && icloud_service(candidate) == icloud_service(fields)
    });
    if own.next().is_none_or(|(name, _)| name != id) || own.next().is_some() {
        return None;
    }
    let opposite = if icloud_service(fields) == "photos" {
        "drive"
    } else {
        "photos"
    };
    let mut matches = sections
        .iter()
        .filter(|(_, candidate)| same_account(candidate) && icloud_service(candidate) == opposite);
    let companion = matches.next()?;
    matches.next().is_none().then_some(companion)
}

/// Creates the missing Drive or Photos remote of every Apple account.
pub(crate) fn prepare_companions(config: &Path) {
    for (id, _) in parse_rclone_config(config).unwrap_or_default() {
        if let Err(error) = share_icloud_session(config, &id, false) {
            eprintln!("[mountlet] Could not prepare iCloud services: {error}");
        }
    }
}

/// Copies the Apple session of a remote to its companion. Creates the companion if
/// the account has no other remote.
///
/// `refresh_existing` is for after a sign-in, when this session is the newest.
/// Without it an existing companion keeps its own.
pub(crate) fn share_icloud_session(
    config: &Path,
    id: &str,
    refresh_existing: bool,
) -> Result<(), String> {
    let sections = parse_rclone_config(config)?;
    let Some((_, fields)) = sections.iter().find(|(name, _)| name == id) else {
        return Ok(());
    };
    if fields
        .get("type")
        .is_none_or(|value| value != "iclouddrive")
        || fields.get("trust_token").is_none_or(String::is_empty)
    {
        return Ok(());
    }
    let mut session: HashMap<_, _> = ["password", "trust_token", "cookies", "client_id"]
        .into_iter()
        .map(|key| (key.to_owned(), fields.get(key).cloned().unwrap_or_default()))
        .collect();
    if let Some((companion, _)) = icloud_companion(&sections, id, fields) {
        if refresh_existing {
            write_rclone_section(config, companion, companion, &session)?;
        }
        return Ok(());
    }
    let account = fields.get("apple_id").ok_or("Missing Apple Account")?;
    if sections.iter().any(|(name, other)| {
        name != id
            && other
                .get("type")
                .is_some_and(|value| value == "iclouddrive")
            && other
                .get("apple_id")
                .is_some_and(|value| value.eq_ignore_ascii_case(account))
    }) {
        return Ok(());
    }
    let (service, label) = if icloud_service(fields) == "photos" {
        ("drive", "iCloud Drive")
    } else {
        ("photos", "iCloud Photos")
    };
    let alias = id.split_once("__").map_or(id, |(alias, _)| alias);
    let mut companion = format!("{alias}__{label}");
    for index in 2.. {
        if !sections.iter().any(|(name, _)| name == &companion) {
            break;
        }
        companion = format!("{alias} ({index})__{label}");
    }
    session.insert("apple_id".into(), account.clone());
    session.insert("type".into(), "iclouddrive".into());
    session.insert("service".into(), service.into());
    append_remote_section(config, &companion, &session)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rclone_config::read_rclone_section;
    use std::env;
    use std::fs;

    #[test]
    fn icloud_companion_keeps_its_service_and_settings_when_session_changes() {
        let config = env::temp_dir().join(format!("mountlet-icloud-{}.conf", std::process::id()));
        fs::write(&config, "[Cloud]\n type = iclouddrive\napple_id = person@example.com\npassword = fixture\ntrust_token = first\n").unwrap();
        share_icloud_session(&config, "Cloud", false).unwrap();
        let companion = "Cloud__iCloud Photos";
        let fields = read_rclone_section(&config, companion).unwrap();
        assert_eq!(icloud_service(&fields), "photos");
        assert_eq!(fields["trust_token"], "first");
        write_rclone_section(
            &config,
            companion,
            companion,
            &HashMap::from([("encoding".into(), "custom".into())]),
        )
        .unwrap();
        write_rclone_section(
            &config,
            "Cloud",
            "Cloud",
            &HashMap::from([("trust_token".into(), "second".into())]),
        )
        .unwrap();
        // At startup, a companion with a session of its own keeps it.
        share_icloud_session(&config, "Cloud", false).unwrap();
        let kept = read_rclone_section(&config, companion).unwrap();
        assert_eq!(kept["trust_token"], "first");
        share_icloud_session(&config, "Cloud", true).unwrap();
        let fields = read_rclone_section(&config, companion).unwrap();
        assert_eq!(icloud_service(&fields), "photos");
        assert_eq!(fields["trust_token"], "second");
        assert_eq!(fields["encoding"], "custom");
        assert_eq!(parse_rclone_config(&config).unwrap().len(), 2);
        fs::remove_file(config).unwrap();
    }
}
