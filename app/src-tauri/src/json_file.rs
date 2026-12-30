//! Reading and replacing Mountlet's own JSON files.

use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

/// `None` if the file is missing or damaged. Its callers can start again without it.
pub(crate) fn read_json(path: Option<PathBuf>) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(path?).ok()?).ok()
}

/// Replaces the file in one step, so that a crash never leaves half of it.
pub(crate) fn write_json(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let text = serde_json::to_vec_pretty(value).map_err(|error| error.to_string())?;
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, text).map_err(|error| error.to_string())?;
    fs::rename(temporary, path).map_err(|error| error.to_string())
}
