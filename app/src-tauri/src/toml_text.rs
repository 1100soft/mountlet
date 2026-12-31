//! The small part of TOML that `config.toml` and `mounts.toml` use: one
//! `key = value` per line, and strings in double quotes.

use crate::paths::behind_link;
use std::fs;
use std::path::Path;

pub(crate) fn toml_string(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Reverses [`toml_string`]. Leaves other escapes as they are, so that a Windows
/// path typed with single backslashes survives. For `config.toml`.
pub(crate) fn unquote_toml(value: &str) -> String {
    let value = value.trim();
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        value[1..value.len() - 1]
            .replace("\\\"", "\"")
            .replace("\\\\", "\\")
    } else {
        value.to_string()
    }
}

/// Reads a string with all escapes that JSON knows. For `mounts.toml`.
pub(crate) fn parse_toml_string(value: &str) -> String {
    let value = value.trim();
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        serde_json::from_str::<String>(value).unwrap_or_else(|_| value[1..value.len() - 1].into())
    } else {
        value.into()
    }
}

/// Replaces a settings file in one step, so that a crash never leaves half of it.
pub(crate) fn replace_settings_file(path: &Path, text: &str) -> Result<(), String> {
    let path = &behind_link(path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let temporary = path.with_extension("toml.tmp");
    fs::write(&temporary, text).map_err(|error| error.to_string())?;
    fs::rename(temporary, path).map_err(|error| error.to_string())
}
