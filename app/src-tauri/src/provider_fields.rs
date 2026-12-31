//! The options of each provider: which ones the settings form shows, which are secret, and
//! which must be there to connect.

use std::collections::HashMap;

/// The page gets this in place of a stored secret, and sends it back if the person
/// did not change the field.
pub(crate) const SECRET_FIELD_MASK: &str = "••••••";

/// The options that the form can show and change. Others stay out of the page.
pub(crate) fn safe_rclone_keys(provider: &str) -> &'static [&'static str] {
    match provider {
        "drive" => &[
            "description",
            "mountlet_google_account",
            "client_id",
            "client_secret",
            "shared_with_me",
            "root_folder_id",
            "team_drive",
            "scope",
        ],
        "gphotos" => &[
            "description",
            "mountlet_google_account",
            "client_id",
            "client_secret",
            "read_only",
            "read_size",
            "include_archived",
            "start_year",
        ],
        "dropbox" | "box" | "pcloud" => &["description", "client_id", "client_secret"],
        "onedrive" => &[
            "description",
            "client_id",
            "client_secret",
            "drive_type",
            "region",
            "drive_id",
        ],
        "webdav" => &[
            "description",
            "url",
            "vendor",
            "user",
            "pass",
            "bearer_token",
        ],
        "s3" => &[
            "description",
            "provider",
            "region",
            "endpoint",
            "env_auth",
            "access_key_id",
            "secret_access_key",
            "session_token",
            "storage_class",
            "acl",
        ],
        "koofr" => &["description", "provider", "user", "password", "mountid"],
        "protondrive" => &[
            "description",
            "username",
            "password",
            "2fa",
            "otp_secret_key",
            "mailbox_password",
            "enable_caching",
        ],
        "iclouddrive" => &[
            "description",
            "service",
            "apple_id",
            "password",
            "trust_token",
            "cookies",
        ],
        "mega" => &["description", "user", "pass", "2fa"],
        _ => &["description"],
    }
}

/// Never sent to the page. See [`SECRET_FIELD_MASK`].
pub(crate) fn secret_rclone_key(key: &str) -> bool {
    matches!(
        key,
        "client_secret"
            | "secret_access_key"
            | "pass"
            | "password"
            | "otp_secret_key"
            | "mailbox_password"
            | "bearer_token"
            | "session_token"
            | "trust_token"
            | "cookies"
    )
}

/// Secrets that rclone stores obscured. The others, such as tokens and client
/// secrets, are stored as they are.
pub(crate) fn password_rclone_key(key: &str) -> bool {
    matches!(
        key,
        "pass" | "password" | "otp_secret_key" | "mailbox_password"
    )
}

/// Whether a remote has what it needs to connect. Without it, it is shown as incomplete.
pub(crate) fn remote_section_is_configured(
    provider: &str,
    values: &HashMap<String, String>,
) -> bool {
    let get = |key: &str| values.get(key).map_or("", |value| value.trim());
    let has = |key: &str| !get(key).is_empty();
    match provider.to_ascii_lowercase().as_str() {
        "drive" | "gphotos" | "dropbox" | "box" | "pcloud" => {
            has("token") || has("service_account_file")
        }
        "onedrive" => has("token") && has("drive_id") && has("drive_type"),
        "s3" => {
            let env_auth = matches!(
                get("env_auth").to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "on"
            );
            has("provider")
                && (env_auth || (has("access_key_id") && has("secret_access_key")))
                && (get("provider").eq_ignore_ascii_case("aws") || has("endpoint"))
        }
        "webdav" => get("url").starts_with("http://") || get("url").starts_with("https://"),
        "koofr" => has("provider") && has("user") && has("password"),
        "protondrive" => (has("username") || has("user")) && (has("password") || has("pass")),
        "iclouddrive" => has("apple_id") && has("password"),
        "mega" => has("user") && has("pass"),
        other => !other.is_empty(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drive_without_token_is_incomplete() {
        let mut values = HashMap::new();
        values.insert("type".into(), "drive".into());
        assert!(!remote_section_is_configured("drive", &values));
        values.insert("token".into(), "{}".into());
        assert!(remote_section_is_configured("drive", &values));
    }

    #[test]
    fn sensitive_tokens_and_application_secrets_are_not_rclone_passwords() {
        for key in [
            "client_secret",
            "secret_access_key",
            "bearer_token",
            "session_token",
            "trust_token",
            "cookies",
        ] {
            assert!(secret_rclone_key(key));
            assert!(!password_rclone_key(key));
        }
        for key in ["pass", "password", "otp_secret_key", "mailbox_password"] {
            assert!(secret_rclone_key(key));
            assert!(password_rclone_key(key));
        }
    }
}
