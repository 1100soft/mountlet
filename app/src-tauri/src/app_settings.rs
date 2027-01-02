//! The settings of the app in `config.toml`.
//!
//! Every read parses the file again, because people edit it too and the
//! configuration sync replaces it. A value that is missing or invalid gets its
//! default. Saving changes the values, and keeps comments and unknown keys.

use crate::paths::app_config_path;
use crate::platform;
use crate::start_at_login::apply_start_at_login;
use crate::toml_text::{merge_settings, replace_settings_file, toml_string, unquote_toml};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::str::FromStr;

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppSettings {
    /// Folder for mounts and offline copies. Empty for `~/Mountlet`.
    pub(crate) mount_base: String,
    pub(crate) auto_mount: bool,
    /// Seconds.
    pub(crate) auto_mount_delay: f64,
    pub(crate) start_at_login: bool,
    pub(crate) integrated_file_edits: bool,
    pub(crate) file_manager: String,
    pub(crate) open_folder_behavior: String,
    pub(crate) focus_file_manager: bool,
    pub(crate) window_mode: String,
    pub(crate) theme: String,
    pub(crate) zoom_steps: i32,
    pub(crate) file_list_max_items: usize,
    /// Seconds. Zero turns the checks off.
    pub(crate) remote_check_interval: f64,
    pub(crate) notice_info_display: String,
    pub(crate) notice_important_display: String,
    /// Seconds.
    pub(crate) notice_check_interval: f64,
    pub(crate) config_sync_remote: String,
    pub(crate) config_sync_path: String,
    /// Changed shortcuts only, by action. The page adds the defaults.
    pub(crate) shortcuts: HashMap<String, Vec<String>>,
}

/// The settings that the page needs before it draws for the first time.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UiPreferences {
    pub(crate) mode: String,
    pub(crate) theme: String,
    pub(crate) zoom_step: i32,
    pub(crate) integrated_file_edits: bool,
    pub(crate) file_list_max_items: usize,
}

#[tauri::command]
pub(crate) fn load_app_settings() -> AppSettings {
    app_settings()
}

#[tauri::command]
pub(crate) fn save_app_settings(settings: AppSettings) -> Result<AppSettings, String> {
    let mut normalized = settings;
    let stored_mode = if normalized.window_mode == "single" {
        "single"
    } else {
        "multiple"
    };
    normalized.window_mode = stored_mode.into();
    if !matches!(normalized.theme.as_str(), "system" | "light" | "dark") {
        normalized.theme = "system".into();
    }
    normalized.zoom_steps = normalized.zoom_steps.clamp(-4, 6);
    normalized.auto_mount_delay = normalized.auto_mount_delay.max(0.0);
    normalized.remote_check_interval = normalized.remote_check_interval.max(0.0);
    normalized.notice_check_interval = normalized.notice_check_interval.max(0.0);
    let previous = app_settings();
    save_app_settings_file(&normalized)?;
    if previous.start_at_login != normalized.start_at_login {
        apply_start_at_login(normalized.start_at_login)?;
    }
    // The file keeps the choice. The page gets what this system supports.
    normalized.window_mode = platform::effective_window_mode(&normalized.window_mode);
    Ok(normalized)
}

#[tauri::command]
pub(crate) fn load_preferences() -> UiPreferences {
    let settings = app_settings();
    UiPreferences {
        mode: settings.window_mode,
        theme: settings.theme,
        zoom_step: settings.zoom_steps,
        integrated_file_edits: settings.integrated_file_edits,
        file_list_max_items: settings.file_list_max_items,
    }
}

#[tauri::command]
pub(crate) fn load_shortcuts() -> HashMap<String, Vec<String>> {
    app_settings().shortcuts
}

pub(crate) fn app_settings() -> AppSettings {
    let text = app_config_path().and_then(|path| fs::read_to_string(path).ok());
    parse(&text.unwrap_or_default())
}

pub(crate) fn save_app_settings_file(settings: &AppSettings) -> Result<(), String> {
    let path = app_config_path().ok_or("Mountlet configuration directory is unavailable")?;
    let source = fs::read_to_string(&path).unwrap_or_default();
    // A shortcut that is not among the changed ones has its default again.
    let text = merge_settings(&source, &render(settings), |section, _| {
        section == "shortcuts"
    });
    replace_settings_file(&path, &text)
}

/// Values by section and key, without their quotes.
struct Values(HashMap<(String, String), String>);

impl Values {
    fn read(text: &str) -> Self {
        let mut values = HashMap::new();
        let mut section = String::new();
        for line in text.lines().map(str::trim) {
            if line.starts_with('#') {
                continue;
            }
            if let Some(name) = line
                .strip_prefix('[')
                .and_then(|line| line.strip_suffix(']'))
            {
                section = name.into();
            } else if let Some((key, value)) = line.split_once('=') {
                values.insert((section.clone(), key.trim().into()), unquote_toml(value));
            }
        }
        Self(values)
    }

    fn get(&self, section: &str, key: &str) -> Option<&str> {
        self.0
            .get(&(section.into(), key.into()))
            .map(String::as_str)
    }

    fn text(&self, section: &str, key: &str) -> String {
        self.get(section, key).unwrap_or_default().into()
    }

    fn choice(&self, section: &str, key: &str, fallback: &str, allowed: &[&str]) -> String {
        self.get(section, key)
            .filter(|value| allowed.contains(value))
            .unwrap_or(fallback)
            .into()
    }

    fn switch(&self, section: &str, key: &str, fallback: bool) -> bool {
        self.get(section, key).map_or(fallback, |value| {
            matches!(
                value.trim().to_ascii_lowercase().as_str(),
                "true" | "1" | "yes" | "on"
            )
        })
    }

    fn number<T: FromStr>(&self, section: &str, key: &str, fallback: T) -> T {
        self.get(section, key)
            .and_then(|value| value.parse().ok())
            .unwrap_or(fallback)
    }
}

fn parse(text: &str) -> AppSettings {
    let values = Values::read(text);
    AppSettings {
        mount_base: values.text("app", "mount_base"),
        auto_mount: values.switch("app", "auto_mount", false),
        auto_mount_delay: values.number("app", "auto_mount_delay", 2.0_f64).max(0.0),
        start_at_login: values.switch("app", "start_at_login", false),
        integrated_file_edits: values.switch("app", "integrated_file_edits", false),
        file_manager: values.text("tray", "file_manager"),
        open_folder_behavior: values.choice(
            "tray",
            "open_folder_behavior",
            "current_desktop",
            &[
                "current_desktop",
                "existing_window",
                "new_window",
                "file-manager-service",
                "default",
            ],
        ),
        focus_file_manager: values.switch("tray", "focus_file_manager", true),
        window_mode: platform::effective_window_mode(&values.choice(
            "ui",
            "window_mode",
            "multiple",
            &["single", "multiple"],
        )),
        theme: values.choice("ui", "theme", "system", &["system", "light", "dark"]),
        zoom_steps: values.number("ui", "zoom_steps", 0).clamp(-4, 6),
        file_list_max_items: values.number("ui", "file_list_max_items", 0),
        remote_check_interval: values
            .number("sync", "remote_check_interval", 30.0_f64)
            .max(0.0),
        notice_info_display: values.choice("notices", "info", "tray", &["off", "tray", "dialog"]),
        notice_important_display: values.choice(
            "notices",
            "important",
            "dialog",
            &["off", "tray", "dialog"],
        ),
        notice_check_interval: values
            .number("notices", "check_interval", 14_400.0_f64)
            .max(0.0),
        config_sync_remote: values.text("sync", "config_remote"),
        config_sync_path: values
            .get("sync", "config_path")
            .filter(|value| !value.is_empty())
            .unwrap_or("Mountlet/config.mountlet")
            .into(),
        shortcuts: values
            .0
            .iter()
            .filter(|((section, _), _)| section == "shortcuts")
            .map(|((_, action), text)| (action.clone(), split_shortcuts(text)))
            .collect(),
    }
}

/// Splits `Ctrl+C, Ctrl+Insert`, at most three shortcuts per action.
///
/// The comma is also a key. It is one after a `+` that ends the modifiers, as in
/// `Ctrl+,`, and where a shortcut would otherwise be empty, as in `F, ,`.
fn split_shortcuts(text: &str) -> Vec<String> {
    let mut shortcuts = vec![String::new()];
    for (index, character) in text.char_indices() {
        let current = shortcuts.last_mut().unwrap();
        let typed = current.trim();
        let rest = text[index + character.len_utf8()..].trim_start();
        let after_modifiers = typed.ends_with('+') && typed != "+" && !typed.ends_with("++");
        let alone = typed.is_empty() && (rest.is_empty() || rest.starts_with(','));
        if character == ',' && !after_modifiers && !alone {
            shortcuts.push(String::new());
        } else {
            current.push(character);
        }
    }
    shortcuts
        .iter()
        .map(|shortcut| shortcut.trim().to_string())
        .filter(|shortcut| !shortcut.is_empty())
        .take(3)
        .collect()
}

fn render(settings: &AppSettings) -> String {
    let mut lines = vec![
        "# Mountlet app settings.".to_string(),
        "# rclone account credentials stay in rclone.conf.".to_string(),
        "".to_string(),
        "[app]".to_string(),
        format!("mount_base = {}", toml_string(&settings.mount_base)),
        format!("auto_mount = {}", settings.auto_mount),
        format!("auto_mount_delay = {}", settings.auto_mount_delay),
        format!("start_at_login = {}", settings.start_at_login),
        format!("integrated_file_edits = {}", settings.integrated_file_edits),
        "".to_string(),
        "[tray]".to_string(),
        format!("file_manager = {}", toml_string(&settings.file_manager)),
        format!(
            "open_folder_behavior = {}",
            toml_string(&settings.open_folder_behavior)
        ),
        format!("focus_file_manager = {}", settings.focus_file_manager),
        "".to_string(),
        "[ui]".to_string(),
        format!("window_mode = {}", toml_string(&settings.window_mode)),
        format!("theme = {}", toml_string(&settings.theme)),
        format!("zoom_steps = {}", settings.zoom_steps.clamp(-4, 6)),
        format!("file_list_max_items = {}", settings.file_list_max_items),
        "".to_string(),
        "[sync]".to_string(),
        format!(
            "remote_check_interval = {}",
            settings.remote_check_interval.max(0.0)
        ),
        format!(
            "config_remote = {}",
            toml_string(&settings.config_sync_remote)
        ),
        format!("config_path = {}", toml_string(&settings.config_sync_path)),
        "".to_string(),
        "[notices]".to_string(),
        format!("info = {}", toml_string(&settings.notice_info_display)),
        format!(
            "important = {}",
            toml_string(&settings.notice_important_display)
        ),
        format!(
            "check_interval = {}",
            settings.notice_check_interval.max(0.0)
        ),
        "".to_string(),
        "[shortcuts]".to_string(),
    ];
    // Sorted, so that saving without a change leaves the file as it is.
    for (key, keys) in settings.shortcuts.iter().collect::<BTreeMap<_, _>>() {
        lines.push(format!("{key} = {}", toml_string(&keys.join(", "))));
    }
    lines.push(String::new());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_survives_saving_as_a_shortcut() {
        let mut settings = parse("");
        for (action, keys) in [
            ("a", vec!["Ctrl+\\", "\\"]),
            ("b", vec!["Ctrl+,", "F"]),
            ("c", vec![",", "Ctrl+Shift+,"]),
            ("d", vec!["Ctrl++", "+", "\""]),
            ("e", vec![]),
        ] {
            let keys = keys.into_iter().map(str::to_string).collect();
            settings.shortcuts.insert(action.into(), keys);
        }
        let saved = parse(&render(&settings));
        assert_eq!(saved.shortcuts, settings.shortcuts);
    }

    #[test]
    fn shortcuts_typed_by_hand_are_accepted() {
        let shortcuts = parse("[shortcuts]\na = Ctrl+C,F2 , , Esc,Tab\nb = \"\"\n").shortcuts;
        assert_eq!(shortcuts["a"], ["Ctrl+C", "F2", "Esc"]);
        assert!(shortcuts["b"].is_empty());
    }
}
