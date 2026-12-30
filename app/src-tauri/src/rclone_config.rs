//! Reads and edits `rclone.conf`.
//!
//! The file belongs to rclone and to the person. An edit changes only the lines
//! it is about, and keeps comments, unknown options and the order.
//!
//! It holds credentials. Never log its text or send it to the page.

use crate::child_process::Command;
use crate::paths::home_relative;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::env;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The name of a remote and its options.
pub(crate) type RcloneSection = (String, HashMap<String, String>);

/// The file that rclone uses now, if it exists. Starts rclone to ask, unless
/// `RCLONE_CONFIG` names the file.
pub(crate) fn rclone_config_path(rclone: &str) -> Option<PathBuf> {
    if let Some(path) = env::var_os("RCLONE_CONFIG")
        .map(PathBuf::from)
        .filter(|path| path.is_file())
    {
        return Some(path);
    }
    let output = Command::new(rclone)
        .args(["config", "file"])
        .output()
        .ok()?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .find(|path| path.is_file())
        .or_else(|| {
            home_relative(&[".config", "rclone", "rclone.conf"]).filter(|path| path.is_file())
        })
}

/// Where the file belongs, whether it exists or not. Does not start rclone.
pub(crate) fn default_rclone_config_path() -> Option<PathBuf> {
    if let Some(path) = env::var_os("RCLONE_CONFIG").map(PathBuf::from) {
        return Some(path);
    }
    #[cfg(target_os = "windows")]
    {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|path| path.join("rclone/rclone.conf"))
    }
    #[cfg(target_os = "macos")]
    {
        home_relative(&[".config", "rclone", "rclone.conf"])
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| home_relative(&[".config"]))
            .map(|path| path.join("rclone/rclone.conf"))
    }
}

fn section_name(line: &str) -> Option<&str> {
    line.strip_prefix('[')?.strip_suffix(']')
}

pub(crate) fn parse_rclone_config(config: &Path) -> Result<Vec<RcloneSection>, String> {
    let text = fs::read_to_string(config).map_err(|error| error.to_string())?;
    let mut sections = Vec::new();
    let mut current = String::new();
    let mut values = HashMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(name) = section_name(line) {
            if !current.is_empty() {
                sections.push((std::mem::take(&mut current), std::mem::take(&mut values)));
            }
            current = name.to_string();
        } else if let Some((key, value)) = line.split_once('=') {
            if !current.is_empty() {
                values.insert(key.trim().into(), value.trim().into());
            }
        }
    }
    if !current.is_empty() {
        sections.push((current, values));
    }
    Ok(sections)
}

/// Empty if the remote does not exist.
pub(crate) fn read_rclone_section(
    config: &Path,
    remote_id: &str,
) -> Result<HashMap<String, String>, String> {
    Ok(parse_rclone_config(config)?
        .into_iter()
        .find(|(name, _)| name == remote_id)
        .map(|(_, values)| values)
        .unwrap_or_default())
}

/// One option of a remote, from the file that rclone uses now.
///
/// Can start rclone to find the file, so do not call this on the UI thread.
pub(crate) fn rclone_section_value(remote_id: &str, key: &str) -> Option<String> {
    let rclone = env::var("RCLONE_BINARY").unwrap_or_else(|_| "rclone".into());
    let config = rclone_config_path(&rclone)?;
    let text = fs::read_to_string(config).ok()?;
    let mut current = false;
    for line in text.lines().map(str::trim) {
        if let Some(name) = section_name(line) {
            current = name == remote_id;
        } else if current {
            if let Some((candidate, value)) = line.split_once('=') {
                if candidate.trim() == key {
                    return Some(value.trim().to_string());
                }
            }
        }
    }
    None
}

/// Renames a remote and changes some of its options. An empty value removes the
/// option. Options that `updates` does not name stay as they are.
pub(crate) fn write_rclone_section(
    config: &Path,
    remote_id: &str,
    new_remote_id: &str,
    updates: &HashMap<String, String>,
) -> Result<(), String> {
    let source = fs::read_to_string(config).map_err(|error| error.to_string())?;
    let edited = edit_section(&source, remote_id, new_remote_id, updates)
        .ok_or("Remote section is missing from rclone.conf")?;
    write_rclone_config_atomic(config, &edited)
}

/// `None` if the remote does not exist.
fn edit_section(
    source: &str,
    remote_id: &str,
    new_remote_id: &str,
    updates: &HashMap<String, String>,
) -> Option<String> {
    let mut output = Vec::new();
    let mut current = false;
    let mut found = false;
    let mut written = HashSet::new();
    // Options that the section did not have yet go to its end.
    let added = |written: &HashSet<&String>| {
        updates
            .iter()
            .filter(|(key, value)| !written.contains(key) && !value.is_empty())
            .collect::<BTreeMap<_, _>>()
            .into_iter()
            .map(|(key, value)| format!("{key} = {value}"))
            .collect::<Vec<_>>()
    };
    for raw in source.lines() {
        let line = raw.trim();
        if let Some(name) = section_name(line) {
            if current {
                output.extend(added(&written));
            }
            current = name == remote_id;
            found |= current;
            if current {
                output.push(format!("[{new_remote_id}]"));
                continue;
            }
        } else if current {
            let key = line.split_once('=').map(|(key, _)| key.trim());
            if let Some((key, value)) = key.and_then(|key| updates.get_key_value(key)) {
                written.insert(key);
                if !value.is_empty() {
                    output.push(format!("{key} = {value}"));
                }
                continue;
            }
        }
        output.push(raw.into());
    }
    if current {
        output.extend(added(&written));
    }
    // The empty line ends the file with a line break.
    output.push(String::new());
    found.then(|| output.join("\n"))
}

/// Refuses names and values that could add further lines to the file.
pub(crate) fn append_remote_section(
    config: &Path,
    id: &str,
    fields: &HashMap<String, String>,
) -> Result<(), String> {
    if id.contains(['[', ']', '\n', '\r'])
        || fields
            .iter()
            .any(|(key, value)| key.contains(['=', '\n', '\r']) || value.contains(['\n', '\r']))
    {
        return Err("Invalid remote configuration.".into());
    }
    if !read_rclone_section(config, id)?.is_empty() {
        return Err("Remote already exists.".into());
    }
    let mut text = fs::read_to_string(config).map_err(|error| error.to_string())?;
    text.push_str(&format!("\n[{id}]\n"));
    for (key, value) in fields.iter().collect::<BTreeMap<_, _>>() {
        if !value.is_empty() {
            text.push_str(&format!("{key} = {value}\n"));
        }
    }
    write_rclone_config_atomic(config, &text)
}

/// Replaces the file in one step. The new file has the permissions of the old one.
pub(crate) fn write_rclone_config_atomic(config: &Path, text: &str) -> Result<(), String> {
    let permissions = fs::metadata(config)
        .map_err(|error| error.to_string())?
        .permissions();
    let temporary = config.with_extension("conf.tmp");
    let mut file = fs::File::create(&temporary).map_err(|error| error.to_string())?;
    // Set permissions before writing credentials, not after exposing the data.
    file.set_permissions(permissions)
        .map_err(|error| error.to_string())?;
    file.write_all(text.as_bytes())
        .map_err(|error| error.to_string())?;
    drop(file);
    fs::rename(temporary, config).map_err(|error| error.to_string())
}
