//! Reads and edits `rclone.conf`.
//!
//! The file belongs to rclone and to the person. An edit changes only the lines
//! it is about, and keeps comments, unknown options and the order.
//!
//! It holds credentials. Never log its text or send it to the page.

use crate::child_process::Command;
use crate::paths::{behind_link, home_relative};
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
    Some(line.strip_prefix('[')?.strip_suffix(']')?.trim())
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

/// Refuses a name that rclone does not accept. It could not use the remote then, and would
/// report every command for it as an error.
pub(crate) fn check_remote_name(name: &str) -> Result<(), String> {
    let allowed = |character: char| {
        character.is_alphanumeric() || matches!(character, '_' | '-' | '.' | '+' | '@' | ' ')
    };
    if name.is_empty()
        || !name.chars().all(allowed)
        || name.starts_with(['-', ' '])
        || name.ends_with(['-', ' '])
    {
        return Err(
            "Use a name with letters, numbers, spaces, and the characters _ - . + only. It cannot start or end with a dash.".into(),
        );
    }
    Ok(())
}

/// Creates an empty file if there is none.
pub(crate) fn create_rclone_config(config: &Path) -> Result<(), String> {
    if config.exists() {
        return Ok(());
    }
    replace_private_file(config, b"")
}

pub(crate) fn remove_rclone_section(config: &Path, remote_id: &str) -> Result<(), String> {
    let source = fs::read_to_string(config).map_err(|error| error.to_string())?;
    let mut output = Vec::new();
    let mut current = false;
    for raw in source.lines() {
        if let Some(name) = section_name(raw.trim()) {
            current = name == remote_id;
        }
        if !current {
            output.push(raw);
        }
    }
    // The empty line ends the file with a line break.
    output.push("");
    write_rclone_config_atomic(config, &output.join("\n"))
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

pub(crate) fn write_rclone_config_atomic(config: &Path, text: &str) -> Result<(), String> {
    replace_private_file(config, text.as_bytes())
}

/// Replaces a file that holds credentials, in one step. It keeps its permissions. A new
/// file can be read only by this user, also after a change by rclone, which keeps them too.
pub(crate) fn replace_private_file(path: &Path, contents: &[u8]) -> Result<(), String> {
    let path = &behind_link(path);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options
        .open(&temporary)
        .map_err(|error| error.to_string())?;
    let permissions = fs::metadata(path).map(|file| file.permissions()).ok();
    // The temporary file can be an old one with other permissions.
    #[cfg(unix)]
    let permissions =
        permissions.or_else(|| Some(std::os::unix::fs::PermissionsExt::from_mode(0o600)));
    // Set them before writing credentials, not after exposing the data.
    if let Some(permissions) = permissions {
        file.set_permissions(permissions)
            .map_err(|error| error.to_string())?;
    }
    file.write_all(contents)
        .map_err(|error| error.to_string())?;
    drop(file);
    fs::rename(temporary, path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_names_are_trimmed_as_in_rclone() {
        assert_eq!(section_name("[ Work Drive ]"), Some("Work Drive"));
        assert_eq!(section_name("key = [value]"), None);
    }

    #[test]
    fn names_that_rclone_refuses_are_refused() {
        for name in ["Work__Drive", "Büro 2__S3", "a.b+c-d", "a@b", "x  y"] {
            assert!(check_remote_name(name).is_ok(), "{name}");
        }
        for name in [
            "",
            "-a",
            " a",
            "a ",
            "a-",
            "Work (old)",
            "a&b",
            "a[b]",
            "a'b",
        ] {
            assert!(check_remote_name(name).is_err(), "{name}");
        }
    }

    #[test]
    fn rclone_section_keeps_token_for_completeness_checks() {
        let path = env::temp_dir().join(format!("mountlet-rclone-section-{}", std::process::id()));
        fs::write(
            &path,
            "[drive]\ntype = drive\ntoken = {\"access_token\":\"x\"}\n",
        )
        .unwrap();
        let values = read_rclone_section(&path, "drive").unwrap();
        assert_eq!(values.get("type").map(String::as_str), Some("drive"));
        assert!(values
            .get("token")
            .is_some_and(|value| value.contains("access_token")));
        assert!(crate::provider_fields::remote_section_is_configured(
            "drive", &values
        ));
        let _ = fs::remove_file(path);
    }

    #[cfg(unix)]
    #[test]
    fn credentials_stay_unreadable_for_other_users() {
        use std::os::unix::fs::PermissionsExt;
        let folder = env::temp_dir().join(format!("mountlet-private-{}", std::process::id()));
        let config = folder.join("rclone/rclone.conf");
        let mode = || fs::metadata(&config).unwrap().permissions().mode() & 0o777;
        create_rclone_config(&config).unwrap();
        assert_eq!(mode(), 0o600);
        fs::write(
            &config,
            "# note\n[first]\ntype = drive\n\n[second]\ntoken = x\n",
        )
        .unwrap();
        create_rclone_config(&config).unwrap();
        remove_rclone_section(&config, "first").unwrap();
        assert_eq!(mode(), 0o600);
        assert_eq!(
            fs::read_to_string(&config).unwrap(),
            "# note\n[second]\ntoken = x\n"
        );
        fs::remove_dir_all(folder).unwrap();
    }
}
