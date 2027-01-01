//! Where the license is stored. Every file has a copy in a second folder.

use crate::paths::{mountlet_config_dir, mountlet_state_dir};
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn state_file(name: &str) -> Option<PathBuf> {
    Some(mountlet_state_dir()?.join("license").join(name))
}

pub(crate) fn config_file(name: &str) -> Option<PathBuf> {
    Some(mountlet_config_dir()?.join(name))
}

/// Where the first Tauri versions stored it.
#[cfg(target_os = "windows")]
pub(crate) fn old_state_file(name: &str) -> Option<PathBuf> {
    let folder = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    Some(folder.join("Mountlet/license").join(name))
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn old_state_file(_name: &str) -> Option<PathBuf> {
    None
}

fn copies(name: &str) -> impl Iterator<Item = PathBuf> {
    [state_file(name), config_file(name), old_state_file(name)]
        .into_iter()
        .flatten()
}

/// The first copy with contents, or an empty text.
pub(crate) fn read_stored(name: &str) -> String {
    copies(name)
        .filter_map(|path| fs::read_to_string(path).ok())
        .map(|text| text.trim().to_string())
        .find(|text| !text.is_empty())
        .unwrap_or_default()
}

/// Fails only if no copy could be written.
pub(crate) fn store(name: &str, value: &str) -> Result<(), String> {
    let contents = format!("{}\n", value.trim());
    let written = copies(name)
        .filter(|path| write_copy(path, &contents))
        .count();
    if written == 0 {
        return Err("Could not store license state.".into());
    }
    Ok(())
}

pub(crate) fn clear(name: &str) {
    for path in copies(name) {
        let _ = fs::remove_file(path);
    }
}

/// Returns whether it worked.
pub(crate) fn write_copy(path: &Path, contents: &str) -> bool {
    path.parent()
        .is_none_or(|folder| fs::create_dir_all(folder).is_ok())
        && fs::write(path, contents).is_ok()
}
