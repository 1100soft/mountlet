//! Folders that Mountlet uses.
//!
//! `None` means that the system variable for the home folder is missing. These
//! functions only build paths. They create nothing.

use crate::toml_text::unquote_toml;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// A path below the home folder.
pub(crate) fn home_relative(parts: &[&str]) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let home = env::var_os("USERPROFILE").or_else(|| env::var_os("HOME"));
    #[cfg(not(target_os = "windows"))]
    let home = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE"));
    let mut path = PathBuf::from(home?);
    for part in parts {
        path.push(part);
    }
    Some(path)
}

/// Holds the settings files, `config.toml` and `mounts.toml`, and their backups.
pub(crate) fn mountlet_config_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|path| path.join("Mountlet"))
    }
    #[cfg(target_os = "macos")]
    {
        env::var_os("HOME")
            .map(PathBuf::from)
            .map(|path| path.join("Library/Application Support/Mountlet"))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| home_relative(&[".config"]))
            .map(|path| path.join("mountlet"))
    }
}

pub(crate) fn app_config_path() -> Option<PathBuf> {
    mountlet_config_dir().map(|path| path.join("config.toml"))
}

/// Holds what Mountlet writes for itself, such as logs, notices and license state.
pub(crate) fn mountlet_state_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .map(|path| path.join("Mountlet/State"))
    }
    #[cfg(target_os = "macos")]
    {
        home_relative(&["Library", "Application Support", "Mountlet"])
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| home_relative(&[".local", "state"]))
            .map(|path| path.join("mountlet"))
    }
}

/// Holds local copies of files, one folder per remote: `<base>/offline/<slug>`.
///
/// Reads the base folder from `config.toml` by itself, because the settings
/// module depends on this one.
pub(crate) fn offline_root() -> Option<PathBuf> {
    let mut root = home_relative(&["Mountlet"])?;
    let configured = app_config_path()
        .and_then(|path| fs::read_to_string(path).ok())
        .and_then(|text| {
            let (_, value) = text
                .lines()
                .filter_map(|line| line.split_once('='))
                .find(|(key, _)| key.trim() == "mount_base")?;
            Some(unquote_toml(value))
        });
    if let Some(value) = configured.filter(|value| !value.is_empty()) {
        root = PathBuf::from(value);
    }
    root.push("offline");
    Some(root)
}

/// The base folder, by default `~/Mountlet`. Contains `offline` and `mounted`.
pub(crate) fn mountlet_root() -> Option<PathBuf> {
    offline_root().and_then(|path| path.parent().map(Path::to_path_buf))
}

/// The folder name for a remote.
///
/// Existing mounts and offline copies are found by this name, so its result must
/// not change.
pub(crate) fn mount_slug(value: &str) -> String {
    let mut result = String::new();
    for character in value.chars() {
        if character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-') {
            result.push(character);
        } else if !result.ends_with('_') {
            result.push('_');
        }
    }
    result.trim_matches(&['.', '_'][..]).to_string()
}

/// A path that a person entered. `~/` and relative paths start at the home folder.
pub(crate) fn user_path(value: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(value.trim());
    if path.is_absolute() {
        return Ok(path);
    }
    let home = env::var_os("HOME")
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .ok_or("Home directory is unavailable")?;
    Ok(if value.trim().starts_with("~/") {
        home.join(value.trim().trim_start_matches("~/"))
    } else {
        home.join(path)
    })
}

/// The file behind a symbolic link, or `path` itself. Replacing the link would leave the
/// person with two different files.
pub(crate) fn behind_link(path: &Path) -> PathBuf {
    if path.is_symlink() {
        if let Ok(file) = path.canonicalize() {
            return file;
        }
    }
    path.into()
}
