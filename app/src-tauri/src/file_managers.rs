//! Which file managers this computer has, and opening a mounted folder in the chosen one.

#[cfg(not(target_os = "macos"))]
use crate::child_process::find_program;
use crate::child_process::{start_detached, Command};
use crate::desktop_shell::open_local_path;
#[cfg(not(target_os = "windows"))]
use crate::paths::home_relative;
use serde::Serialize;
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

const SYSTEM_FILE_MANAGER_ID: &str = "system";

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FileManager {
    /// What the settings store. On Linux the name of its desktop file.
    identifier: String,
    label: String,
    /// Empty for the program that the system chooses.
    #[serde(skip)]
    command: Vec<String>,
    is_system_default: bool,
    supports_new_window: bool,
}

impl FileManager {
    fn system(label: String, is_system_default: bool) -> Self {
        Self {
            identifier: SYSTEM_FILE_MANAGER_ID.into(),
            label,
            command: Vec::new(),
            is_system_default,
            supports_new_window: false,
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn known(identifier: &str, label: &str, command: &[&str], is_system_default: bool) -> Self {
        Self {
            identifier: identifier.into(),
            label: label.into(),
            command: command.iter().map(|part| part.to_string()).collect(),
            is_system_default,
            supports_new_window: true,
        }
    }
}

/// The chosen file manager, or the default if it is no longer there.
fn resolve(identifier: &str) -> FileManager {
    let managers = discover();
    let find = |wanted: &str| managers.iter().find(|manager| manager.identifier == wanted);
    let default = managers.iter().find(|manager| manager.is_system_default);
    find(identifier.trim())
        .or(default)
        .cloned()
        .unwrap_or_else(|| FileManager::system("System folder handler".into(), true))
}

/// `behavior` is the setting **Open folders**.
///
/// Does not check that the folder exists: a mounted remote can find a folder only when the
/// file manager goes there.
pub(crate) fn open_mounted_folder(
    path: &Path,
    manager_id: &str,
    behavior: &str,
) -> Result<(), String> {
    let path = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let manager = resolve(manager_id);
    let opened = match behavior {
        "file-manager-service" => {
            manager.identifier == SYSTEM_FILE_MANAGER_ID && show_with_file_manager_service(&path)
        }
        "current_desktop" => {
            uses_dolphin(&manager)
                && (open_dolphin_tab(&path, true)
                    || start(&[
                        "dolphin".into(),
                        "--new-window".into(),
                        path.display().to_string(),
                    ]))
        }
        "existing_window" => uses_dolphin(&manager) && open_dolphin_tab(&path, false),
        _ => false,
    };
    if opened || open_with(&manager, &path, behavior == "new_window") {
        return Ok(());
    }
    open_local_path(&path)
}

fn open_with(manager: &FileManager, path: &Path, new_window: bool) -> bool {
    if manager.command.is_empty() {
        return false;
    }
    let mut command = expand_command(&manager.command, path);
    if new_window && manager.supports_new_window {
        command = new_window_command(&manager.identifier, command);
    }
    start(&command)
}

/// Puts the folder in the place of `%u` and its like, or at the end.
fn expand_command(template: &[String], path: &Path) -> Vec<String> {
    let is_place = |part: &str| matches!(part, "%f" | "%F" | "%u" | "%U");
    let path = path.to_string_lossy().into_owned();
    let mut command: Vec<String> = template
        .iter()
        .filter(|part| is_place(part) || !part.starts_with('%'))
        .map(|part| {
            if is_place(part) {
                path.clone()
            } else {
                part.clone()
            }
        })
        .collect();
    if !template.iter().any(|part| is_place(part)) {
        command.push(path);
    }
    command
}

/// Adds the option for a new window, if it is known.
fn new_window_command(identifier: &str, mut command: Vec<String>) -> Vec<String> {
    let identifier = identifier.to_ascii_lowercase();
    let option = if identifier == "explorer" {
        "/n,"
    } else if ["dolphin", "nautilus", "nemo", "thunar", "pcmanfm", "caja"]
        .iter()
        .any(|name| identifier.contains(name))
    {
        "--new-window"
    } else {
        return command;
    };
    if !command.is_empty() && !command.iter().any(|part| part == option) {
        command.insert(1, option.into());
    }
    command
}

fn start(command: &[String]) -> bool {
    let Some((program, arguments)) = command.split_first() else {
        return false;
    };
    start_detached(Command::new(program).args(arguments)).is_ok()
}

fn output_of(program: &str, arguments: &[&str]) -> Option<String> {
    let output = Command::new(program).args(arguments).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then_some(text)
}

/// The desktop file of the program for folders.
fn default_directory_app() -> String {
    output_of("xdg-mime", &["query", "default", "inode/directory"])
        .map(|value| value.trim().to_string())
        .unwrap_or_default()
}

fn uses_dolphin(manager: &FileManager) -> bool {
    let identifier = if manager.identifier == SYSTEM_FILE_MANAGER_ID {
        default_directory_app()
    } else {
        manager.identifier.clone()
    };
    identifier.to_ascii_lowercase().contains("dolphin")
}

/// The path as an address, in which `#`, `%` and spaces need another form.
fn file_address(path: &Path) -> String {
    reqwest::Url::from_file_path(path)
        .map(String::from)
        .unwrap_or_else(|()| format!("file://{}", path.display()))
}

fn show_with_file_manager_service(path: &Path) -> bool {
    start(&[
        "dbus-send".into(),
        "--session".into(),
        "--type=method_call".into(),
        "--dest=org.freedesktop.FileManager1".into(),
        "/org/freedesktop/FileManager1".into(),
        "org.freedesktop.FileManager1.ShowFolders".into(),
        // A comma would start the next folder of the list.
        format!("array:string:{}", file_address(path).replace(',', "%2C")),
        "string:".into(),
    ])
}

/// Opens the folder as a tab in a Dolphin window that is already open.
fn open_dolphin_tab(path: &Path, current_desktop: bool) -> bool {
    let Some(services) = output_of("qdbus", &["org.kde.dolphin*"]) else {
        return false;
    };
    services
        .lines()
        .map(str::trim)
        .filter(|service| service.contains("org.kde.dolphin"))
        .filter(|service| {
            let introspect = "org.freedesktop.DBus.Introspectable.Introspect";
            !current_desktop
                || output_of("qdbus", &[service, "/dolphin", introspect])
                    .is_some_and(|text| text.contains("dolphinwindow"))
        })
        .any(|service| {
            start(&[
                "qdbus".into(),
                service.into(),
                "/dolphin/Dolphin_1".into(),
                "org.kde.dolphin.MainWindow.openDirectories".into(),
                file_address(path),
                "false".into(),
            ])
        })
}

#[cfg(target_os = "windows")]
pub(crate) fn discover() -> Vec<FileManager> {
    let mut managers = vec![FileManager::known(
        "explorer",
        "File Explorer",
        &["explorer.exe"],
        true,
    )];
    for (identifier, label, program) in [
        ("files", "Files", "Files.exe"),
        ("directory-opus", "Directory Opus", "dopus.exe"),
        ("total-commander", "Total Commander", "TOTALCMD64.EXE"),
        ("freecommander", "FreeCommander", "FreeCommander.exe"),
    ] {
        if find_program(program).is_some() {
            managers.push(FileManager::known(identifier, label, &[program], false));
        }
    }
    managers.push(FileManager::system("System folder handler".into(), false));
    managers
}

#[cfg(target_os = "macos")]
pub(crate) fn discover() -> Vec<FileManager> {
    let open = "/usr/bin/open";
    let mut managers = vec![FileManager::known("finder", "Finder", &[open], true)];
    let folders = [
        Some("/Applications".into()),
        home_relative(&["Applications"]),
    ];
    for (identifier, name) in [
        ("path-finder", "Path Finder"),
        ("forklift", "ForkLift"),
        ("commander-one", "Commander One"),
    ] {
        let app = format!("{name}.app");
        if folders
            .iter()
            .flatten()
            .any(|folder| folder.join(&app).exists())
        {
            managers.push(FileManager::known(
                identifier,
                name,
                &[open, "-a", name],
                false,
            ));
        }
    }
    managers.push(FileManager::system("System folder handler".into(), false));
    managers
}

#[cfg(target_os = "linux")]
pub(crate) fn discover() -> Vec<FileManager> {
    let default_id = default_directory_app();
    let mut managers: Vec<FileManager> = desktop_files()
        .iter()
        .filter_map(|path| parse_desktop_file(path, &default_id))
        .collect();
    managers.sort_by_key(|manager| {
        (
            !manager.is_system_default,
            manager.label.to_ascii_lowercase(),
        )
    });
    let default_label = managers
        .iter()
        .find(|manager| manager.is_system_default)
        .map(|manager| manager.label.clone())
        .unwrap_or_else(|| desktop_id_label(&default_id));
    let label = if default_label.is_empty() {
        "System default".into()
    } else {
        format!("System default ({default_label})")
    };
    managers.insert(0, FileManager::system(label, true));
    managers
}

/// A file of the user replaces one of the system with the same name.
#[cfg(target_os = "linux")]
fn desktop_files() -> Vec<PathBuf> {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| home_relative(&[".local/share"]));
    let data_dirs =
        std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    let mut seen = std::collections::HashSet::new();
    data_home
        .into_iter()
        .chain(data_dirs.split(':').map(PathBuf::from))
        .filter_map(|folder| std::fs::read_dir(folder.join("applications")).ok())
        .flat_map(|entries| entries.flatten())
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|value| value == "desktop")
        })
        .filter(|entry| seen.insert(entry.file_name()))
        .map(|entry| entry.path())
        .collect()
}

/// `None` for a program that is not a file manager, is hidden or is not installed.
#[cfg(target_os = "linux")]
fn parse_desktop_file(path: &Path, default_id: &str) -> Option<FileManager> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut values = std::collections::HashMap::new();
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if let Some((key, value)) = line.split_once('=').filter(|_| in_entry) {
            values.insert(key.trim_end(), value.trim_start());
        }
    }
    let value = |key: &str| values.get(key).copied().unwrap_or("");
    let is_true = |key: &str| value(key).eq_ignore_ascii_case("true");
    let lists = |key: &str, wanted: &str| value(key).split(';').any(|item| item == wanted);
    let identifier = path.file_name()?.to_string_lossy().into_owned();
    let is_system_default = identifier == default_id;
    // Other programs, such as editors, can open folders too.
    let is_file_manager = lists("Categories", "FileManager") || is_system_default;
    if is_true("Hidden")
        || is_true("NoDisplay")
        || !lists("MimeType", "inode/directory")
        || !is_file_manager
        || (!value("TryExec").is_empty() && find_program(value("TryExec")).is_none())
    {
        return None;
    }
    let command = split_desktop_exec(value("Exec"));
    find_program(command.first()?)?;
    Some(FileManager {
        label: match value("Name") {
            "" => desktop_id_label(&identifier),
            name => name.into(),
        },
        identifier,
        command,
        is_system_default,
        supports_new_window: true,
    })
}

/// Splits a command at spaces outside quotes.
#[cfg(target_os = "linux")]
fn split_desktop_exec(value: &str) -> Vec<String> {
    let mut command = Vec::new();
    let mut word = String::new();
    let mut quote = None;
    let mut escaped = false;
    for character in value.chars() {
        if escaped {
            word.push(character);
            escaped = false;
        } else if character == '\\' {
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
                command.push(std::mem::take(&mut word));
            }
        } else {
            word.push(character);
        }
    }
    if !word.is_empty() {
        command.push(word);
    }
    command
}

/// `org.kde.dolphin.desktop` is `dolphin`.
#[cfg(target_os = "linux")]
fn desktop_id_label(identifier: &str) -> String {
    identifier
        .trim_end_matches(".desktop")
        .rsplit('.')
        .next()
        .unwrap_or(identifier)
        .replace(['-', '_'], " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_desktop_exec_placeholders() {
        let expand = |parts: &[&str]| {
            let template: Vec<String> = parts.iter().map(|part| part.to_string()).collect();
            expand_command(&template, Path::new("/tmp/cloud"))
        };
        assert_eq!(expand(&["dolphin", "%u"]), ["dolphin", "/tmp/cloud"]);
        assert_eq!(expand(&["nemo", "%i"]), ["nemo", "/tmp/cloud"]);
    }

    #[test]
    fn adds_new_window_flags_for_known_linux_managers() {
        let command = new_window_command(
            "org.kde.dolphin.desktop",
            vec!["dolphin".into(), "/tmp".into()],
        );
        assert_eq!(command, vec!["dolphin", "--new-window", "/tmp"]);
    }

    #[cfg(unix)]
    #[test]
    fn folder_names_survive_as_an_address() {
        assert_eq!(
            file_address(Path::new("/a/100% #1")),
            "file:///a/100%25%20%231"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn desktop_file_of_a_file_manager_is_recognized() {
        let folder = std::env::temp_dir().join(format!("mountlet-desktop-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("test.files.desktop");
        let entry = |more: &str| {
            let text = format!("[Desktop Entry]\nName=Files\nExec=sh \"-c x\" %U\nMimeType=inode/directory;\n{more}\n[Desktop Action new]\nName=New\n");
            std::fs::write(&path, text).unwrap();
        };
        entry("Categories=System;FileManager;");
        let manager = parse_desktop_file(&path, "").unwrap();
        assert_eq!(manager.identifier, "test.files.desktop");
        assert_eq!(manager.label, "Files");
        assert_eq!(manager.command, ["sh", "-c x", "%U"]);
        assert!(!manager.is_system_default);
        entry("Categories=Editor;");
        assert!(parse_desktop_file(&path, "").is_none());
        assert!(parse_desktop_file(&path, "test.files.desktop").is_some());
        entry("Categories=FileManager;\nNoDisplay=true");
        assert!(parse_desktop_file(&path, "").is_none());
        entry("Categories=FileManager;\nTryExec=no-such-program");
        assert!(parse_desktop_file(&path, "").is_none());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
