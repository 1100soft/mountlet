//! Settings per remote in `mounts.toml`: position, folders, flags and automatic
//! mounting.
//!
//! People edit this file too. A change therefore keeps comments, unknown keys and
//! the other remotes as they are.

use crate::paths::mountlet_config_dir;
use crate::toml_text::{
    merge_settings, parse_toml_string, remove_section, replace_settings_file, toml_string,
};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

const HEADER: &str =
    "# Per-remote Mountlet settings.\n# Remote names must match the names shown by rclone.\n";

#[derive(Clone, Debug)]
pub(crate) struct RemoteMountSettings {
    /// Empty in the file means `None`: the default folder.
    pub(crate) mount_path: Option<String>,
    /// Folder of the remote that Mountlet shows as its root. Empty for all of it.
    pub(crate) remote_path: String,
    pub(crate) mount_flags: Vec<String>,
    /// `None` follows the setting of the app.
    pub(crate) auto_mount: Option<bool>,
    pub(crate) enabled: bool,
    /// Position in the list. Remotes without one come last, as in `rclone.conf`.
    pub(crate) order: Option<i64>,
}

impl Default for RemoteMountSettings {
    fn default() -> Self {
        Self {
            mount_path: None,
            remote_path: String::new(),
            mount_flags: Vec::new(),
            auto_mount: None,
            enabled: true,
            order: None,
        }
    }
}

fn mounts_path() -> Result<PathBuf, String> {
    mountlet_config_dir()
        .map(|path| path.join("mounts.toml"))
        .ok_or("Mountlet configuration directory is unavailable".into())
}

/// All remotes in the file, by name. Empty if it cannot be read.
pub(crate) fn mount_settings() -> HashMap<String, RemoteMountSettings> {
    mounts_path()
        .ok()
        .and_then(|path| fs::read_to_string(path).ok())
        .map(|text| parse(&text))
        .unwrap_or_default()
}

/// The remote that a line such as `[remotes."Work Drive"]` starts.
fn section_name(line: &str) -> Option<&str> {
    line.strip_prefix("[remotes.\"")?.strip_suffix("\"]")
}

fn parse(text: &str) -> HashMap<String, RemoteMountSettings> {
    let mut all: HashMap<String, RemoteMountSettings> = HashMap::new();
    let mut current = None;
    for line in text.lines().map(str::trim) {
        if let Some(name) = section_name(line) {
            current = Some(all.entry(name.into()).or_default());
            continue;
        }
        let (Some(settings), Some((key, value))) = (&mut current, line.split_once('=')) else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "enabled" => settings.enabled = value != "false",
            "order" => settings.order = value.parse().ok(),
            "mount_path" => {
                settings.mount_path =
                    Some(parse_toml_string(value)).filter(|path| !path.trim().is_empty());
            }
            "remote_path" => settings.remote_path = parse_toml_string(value),
            "mount_flags" => settings.mount_flags = split_shell_words(&parse_toml_string(value)),
            "auto_mount" => settings.auto_mount = value.parse().ok(),
            _ => {}
        }
    }
    all
}

/// The same line without its brackets.
fn section(remote_id: &str) -> String {
    format!("remotes.{}", toml_string(remote_id))
}

/// Saves the settings of a remote, also under a new name. It keeps its position.
pub(crate) fn update_mount_section(
    remote_id: &str,
    new_remote_id: &str,
    settings: &RemoteMountSettings,
) -> Result<(), String> {
    let path = mounts_path()?;
    let source = fs::read_to_string(&path).unwrap_or_default();
    replace_settings_file(
        &path,
        &with_settings(&source, remote_id, new_remote_id, settings),
    )
}

fn with_settings(
    source: &str,
    remote_id: &str,
    new_remote_id: &str,
    settings: &RemoteMountSettings,
) -> String {
    let (old, new) = (section(remote_id), section(new_remote_id));
    let mut source = source.to_string();
    if old != new {
        // Settings of an earlier remote with this name.
        source = remove_section(&source, &new);
        source = source
            .split_inclusive('\n')
            .map(|line| {
                if line.trim() == format!("[{old}]") {
                    line.replace(&old, &new)
                } else {
                    line.into()
                }
            })
            .collect();
    }
    let mut settings = settings.clone();
    let saved = parse(&source).remove(new_remote_id);
    settings.order = saved.and_then(|saved| saved.order).or(settings.order);
    merge_settings(
        &source,
        &render(new_remote_id, &settings),
        |section, key| section == new && matches!(key, "order" | "auto_mount"),
    )
}

pub(crate) fn remove_mount_section(remote_id: &str) -> Result<(), String> {
    let path = mounts_path()?;
    match fs::read_to_string(&path) {
        Ok(source) => replace_settings_file(&path, &remove_section(&source, &section(remote_id))),
        Err(_) => Ok(()),
    }
}

/// A file with one remote.
fn render(name: &str, settings: &RemoteMountSettings) -> String {
    let mut lines = vec![
        String::new(),
        format!("[{}]", section(name)),
        format!("enabled = {}", settings.enabled),
    ];
    lines.extend(settings.order.map(|order| format!("order = {order}")));
    lines.extend([
        format!(
            "mount_path = {}",
            toml_string(settings.mount_path.as_deref().unwrap_or(""))
        ),
        format!("remote_path = {}", toml_string(&settings.remote_path)),
        format!(
            "mount_flags = {}",
            toml_string(&join_shell_words(&settings.mount_flags))
        ),
    ]);
    lines.extend(settings.auto_mount.map(|on| format!("auto_mount = {on}")));
    format!("{HEADER}{}\n", lines.join("\n"))
}

/// Saves the positions after the person moved a remote. `order` names all remotes.
pub(crate) fn save_remote_order_file(order: &[String]) -> Result<(), String> {
    let path = mounts_path()?;
    let source = fs::read_to_string(&path).unwrap_or_else(|_| format!("{HEADER}\n"));
    replace_settings_file(&path, &with_order(&source, order))
}

fn with_order(source: &str, order: &[String]) -> String {
    let ranks: HashMap<&str, usize> = order
        .iter()
        .enumerate()
        .map(|(rank, name)| (name.as_str(), rank))
        .collect();
    let order_line = |name: &str| ranks.get(name).map(|rank| format!("order = {rank}"));
    let mut output = Vec::new();
    let mut seen = HashSet::new();
    let mut current = "";
    let mut inserted = false;
    for raw in source.lines() {
        let line = raw.trim();
        if let Some(name) = section_name(line) {
            if !inserted {
                output.extend(order_line(current));
            }
            current = name;
            inserted = false;
            seen.insert(name);
            output.push(raw.to_string());
            continue;
        }
        let key = line.split_once('=').map(|(key, _)| key.trim());
        if !current.is_empty() && key == Some("order") {
            // Files from older versions can hold many of these lines per remote.
            if !inserted {
                output.extend(order_line(current));
                inserted = true;
            }
            continue;
        }
        output.push(raw.to_string());
        if key == Some("enabled") && !inserted {
            let line = order_line(current);
            inserted = line.is_some();
            output.extend(line);
        }
    }
    if !inserted {
        output.extend(order_line(current));
    }
    for name in order.iter().filter(|name| !seen.contains(name.as_str())) {
        output.extend([
            String::new(),
            format!("[remotes.{}]", toml_string(name)),
            "enabled = true".into(),
            format!("order = {}", ranks[name.as_str()]),
            "mount_path = \"\"".into(),
            "remote_path = \"\"".into(),
            "mount_flags = \"\"".into(),
        ]);
    }
    // The empty line ends the file with a line break.
    output.push(String::new());
    output.join("\n")
}

/// Splits flags as a shell would: by spaces outside quotes, with `\` as escape.
pub(crate) fn split_shell_words(value: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut escaped = false;
    for character in value.chars() {
        if escaped {
            word.push(character);
            escaped = false;
        } else if character == '\\' && quote != Some('\'') {
            escaped = true;
        } else if matches!(character, '\'' | '"') {
            if quote == Some(character) {
                quote = None;
            } else if quote.is_none() {
                quote = Some(character);
            } else {
                word.push(character);
            }
        } else if character.is_whitespace() && quote.is_none() {
            if !word.is_empty() {
                words.push(std::mem::take(&mut word));
            }
        } else {
            word.push(character);
        }
    }
    if escaped {
        word.push('\\');
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

/// Reverses [`split_shell_words`]: quotes the words that need it.
pub(crate) fn join_shell_words(words: &[String]) -> String {
    words
        .iter()
        .map(|word| {
            let special = |character: char| {
                character.is_whitespace() || matches!(character, '\'' | '"' | '\\')
            };
            if !word.contains(special) {
                word.clone()
            } else if !word.contains('\'') {
                format!("'{word}'")
            } else {
                toml_string(word)
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mount_flags_survive_saving() {
        for text in [
            "--read-only --vfs-cache-mode full",
            "--volname 'Work Drive' --cache-dir \"/data/Tom's files\"",
            r#"--cache-dir 'C:\Cache files' --option 'say "hi"'"#,
            r#"--option "it's \"both\" \\ here""#,
        ] {
            let flags = split_shell_words(text);
            let mut settings = RemoteMountSettings::default();
            settings.mount_flags.clone_from(&flags);
            let saved = render("A", &settings);
            assert_eq!(parse(&saved)["A"].mount_flags, flags, "{saved}");
        }
    }

    #[test]
    fn saving_one_remote_keeps_the_rest_of_the_file() {
        let source = "# mine\n[remotes.\"A\"]\norder = 3\norder = 1\n# slow\nmount_path = \"\"\nfuture = 1\nauto_mount = true\n\n# second\n[remotes.\"B\"]\nenabled=false\n";
        let settings = parse(source).remove("A").unwrap();
        let changed = RemoteMountSettings {
            auto_mount: None,
            order: None,
            remote_path: "docs".into(),
            ..settings
        };
        assert_eq!(
            with_settings(source, "A", "C", &changed),
            "# mine\n[remotes.\"C\"]\norder = 1\n# slow\nmount_path = \"\"\nfuture = 1\nenabled = true\nremote_path = \"docs\"\nmount_flags = \"\"\n\n# second\n[remotes.\"B\"]\nenabled=false\n"
        );
        // The name of a remote that was deleted outside Mountlet is free again.
        let renamed = with_settings(source, "A", "B", &changed);
        assert_eq!(parse(&renamed).len(), 1);
        assert!(parse(&renamed)["B"].enabled);
    }
}
