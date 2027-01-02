//! The small part of TOML that `config.toml` and `mounts.toml` use: one
//! `key = value` per line, and strings in double quotes.

use crate::paths::behind_link;
use std::collections::HashSet;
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

/// The text between the brackets of a line such as `[app]`.
fn section(line: &str) -> Option<&str> {
    line.trim().strip_prefix('[')?.strip_suffix(']')
}

/// The key and the value of a line. `None` for comments, headers and empty lines.
fn setting(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.starts_with('#') || section(line).is_some() {
        return None;
    }
    let (key, value) = line.split_once('=')?;
    Some((key.trim(), value.trim()))
}

/// Puts the settings of `fresh` into `source`. Comments, unknown sections and keys, and the
/// order of the lines stay, because people edit these files too.
///
/// `obsolete` gets a section and a key that only `source` has, and decides whether the line
/// goes.
pub(crate) fn merge_settings(
    source: &str,
    fresh: &str,
    obsolete: impl Fn(&str, &str) -> bool,
) -> String {
    if source.trim().is_empty() {
        return fresh.into();
    }
    let mut wanted: Vec<(&str, Vec<&str>)> = Vec::new();
    for line in fresh.lines() {
        if let Some(name) = section(line) {
            wanted.push((name, Vec::new()));
        } else if let (Some((_, lines)), true) = (wanted.last_mut(), setting(line).is_some()) {
            lines.push(line);
        }
    }
    let mut output: Vec<&str> = Vec::new();
    let mut current = "";
    // Where a key goes that the section does not have yet: below its last one, and above the
    // comments that belong to the next section.
    let mut end = 0;
    let mut written = HashSet::new();
    for raw in source.lines().map(Some).chain([None]) {
        let header = raw.and_then(section);
        if header.is_some() || raw.is_none() {
            let lines = wanted.iter().find(|(name, _)| *name == current);
            for line in lines.into_iter().flat_map(|(_, lines)| lines) {
                let key = setting(line).map(|(key, _)| key);
                if written.insert((current, key)) {
                    output.insert(end, line);
                    end += 1;
                }
            }
        }
        let Some(raw) = raw else { break };
        if let Some(name) = header {
            current = name;
        } else if let Some((key, value)) = setting(raw) {
            let known = wanted
                .iter()
                .filter(|(name, _)| *name == current)
                .flat_map(|(_, lines)| lines)
                .find_map(|line| {
                    setting(line)
                        .filter(|(name, _)| *name == key)
                        .zip(Some(line))
                });
            match known {
                // The first line of a key gets its value. Further ones would replace it.
                Some(_) if !written.insert((current, Some(key))) => continue,
                Some(((_, new), line)) if new != value => {
                    output.push(line);
                    end = output.len();
                    continue;
                }
                None if obsolete(current, key) => continue,
                _ => {}
            }
        } else {
            output.push(raw);
            continue;
        }
        output.push(raw);
        end = output.len();
    }
    let existing: HashSet<&str> = source.lines().filter_map(section).collect();
    for line in fresh.lines() {
        if let Some(name) = section(line) {
            current = name;
            if !existing.contains(name) && output.last().is_some_and(|line| !line.is_empty()) {
                output.push("");
            }
        }
        let is_content = section(line).is_some() || setting(line).is_some();
        if is_content && !existing.contains(current) && !current.is_empty() {
            output.push(line);
        }
    }
    let mut text = output.join("\n");
    if source.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// Removes a section. A comment right above the next one belongs to that and stays.
pub(crate) fn remove_section(source: &str, name: &str) -> String {
    let mut output: Vec<&str> = Vec::new();
    let mut comments = Vec::new();
    let mut removing = false;
    for raw in source.lines() {
        if let Some(header) = section(raw) {
            removing = header == name;
            output.append(&mut comments);
        }
        if !removing {
            output.push(raw);
        } else if raw.trim_start().starts_with('#') {
            comments.push(raw);
        } else {
            comments.clear();
        }
    }
    while removing && output.last().is_some_and(|line| line.trim().is_empty()) {
        output.pop();
    }
    let mut text = output.join("\n");
    if source.ends_with('\n') && !text.is_empty() {
        text.push('\n');
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "# mine\n[app]\na = 1\nown = \"x\" # why\n# next\na = 9\n\n# about keys\n[keys]\nold = 1\nb = 2\n[plugin]\na = 5\n";

    #[test]
    fn saving_keeps_comments_and_what_mountlet_does_not_know() {
        let fresh = "# header\n\n[app]\na = 2\nc = 3\n\n[keys]\nb = 2\n\n[new]\nd = 4\n";
        let merged = merge_settings(SOURCE, fresh, |section, _| section == "keys");
        assert_eq!(
            merged,
            "# mine\n[app]\na = 2\nown = \"x\" # why\nc = 3\n# next\n\n# about keys\n[keys]\nb = 2\n[plugin]\na = 5\n\n[new]\nd = 4\n"
        );
        // Saving the same again changes nothing.
        assert_eq!(
            merge_settings(&merged, fresh, |_, _| true),
            merged
                .replace("own = \"x\" # why\n", "")
                .replace("[plugin]\na = 5\n", "[plugin]\n")
        );
        assert_eq!(merge_settings(&merged, fresh, |_, _| false), merged);
        assert_eq!(merge_settings(" \n", fresh, |_, _| false), fresh);
        // A file without a line break at its end, and an empty section.
        assert_eq!(
            merge_settings("[app]", "[app]\na = 2", |_, _| false),
            "[app]\na = 2"
        );
    }

    #[test]
    fn removing_a_section_keeps_the_comment_of_the_next() {
        assert_eq!(
            remove_section(SOURCE, "app"),
            "# mine\n# about keys\n[keys]\nold = 1\nb = 2\n[plugin]\na = 5\n"
        );
        assert_eq!(
            remove_section("[a]\nx = 1\n\n[b]\n# of b\ny = 2", "b"),
            "[a]\nx = 1"
        );
        assert_eq!(remove_section(SOURCE, "other"), SOURCE);
    }
}
