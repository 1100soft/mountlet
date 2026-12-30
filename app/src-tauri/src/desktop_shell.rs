//! What Mountlet asks of the desktop: opening files and web pages, the clipboard,
//! file icons, notifications and file dialogs.

#[cfg(target_os = "linux")]
use crate::app_state::run_on_main_async;
use crate::app_state::{AppState, Remote};
use crate::child_process::Command;
use crate::google_accounts::{google_account, url_query_value};
use crate::icloud_accounts::icloud_service;
use crate::paths::{app_config_path, mountlet_config_dir, mountlet_state_dir};
use crate::rclone_config::read_rclone_section;
use crate::{file_managers, platform};
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::path::Path;

pub(crate) fn open_local_path(path: &Path) -> Result<(), String> {
    open_with_desktop(path.as_os_str())
}

/// Opens a file or an address with the program that the person set for it.
fn open_with_desktop(target: &OsStr) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let mut command = {
        use std::os::windows::process::CommandExt;
        // Rust adds quotes only around spaces. Without them, `cmd` ends an address
        // or a file name at `&` and runs the rest as a command.
        let mut command = Command::new("cmd");
        command
            .args(["/C", "start", ""])
            .raw_arg(cmd_quoted(target));
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let mut command = Command::new("xdg-open");
    #[cfg(not(target_os = "windows"))]
    command.arg(target);
    command
        .spawn()
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// Opens an address from the page. Other schemes could start any program.
#[tauri::command]
pub(crate) async fn open_external(url: String) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Only web links can be opened".into());
    }
    tauri::async_runtime::spawn_blocking(move || open_with_desktop(url.as_ref()))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(crate) fn open_remote_web(
    remote_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let remote = state.require_remote(&remote_id)?;
    let options = read_rclone_section(state.config_file()?, &remote_id)?;
    let url =
        remote_browser_url(&remote, &options).ok_or("This provider has no known web interface")?;
    open_with_desktop(url.as_ref())
}

/// The page where the person sees the files of a remote in a browser.
fn remote_browser_url(remote: &Remote, options: &HashMap<String, String>) -> Option<String> {
    let option = |key: &str| options.get(key).map(String::as_str);
    let url = match remote.provider.as_str() {
        "drive" => return Some(google_url(drive_url(options), remote, options)),
        "gphotos" => {
            return Some(google_url(
                "https://photos.google.com/".into(),
                remote,
                options,
            ))
        }
        "dropbox" => "https://www.dropbox.com/home",
        "onedrive" => "https://onedrive.live.com/",
        "box" => "https://app.box.com/files",
        "pcloud" => "https://my.pcloud.com/",
        "iclouddrive" if icloud_service(options) == "photos" => "https://www.icloud.com/photos/",
        "iclouddrive" => "https://www.icloud.com/iclouddrive/",
        "koofr" => "https://app.koofr.net/",
        "protondrive" => "https://drive.proton.me/",
        "mega" => "https://mega.nz/fm",
        "s3" => match option("provider")?.to_ascii_lowercase().as_str() {
            "cloudflare" => "https://dash.cloudflare.com/?to=/:account/r2",
            "aws" => "https://console.aws.amazon.com/s3/",
            "wasabi" => "https://console.wasabisys.com/",
            "minio" => option("endpoint")
                .filter(|url| url.starts_with("http://") || url.starts_with("https://"))?,
            _ => return None,
        },
        "webdav" => {
            let url = option("url")?;
            if option("vendor").is_some_and(|vendor| vendor.eq_ignore_ascii_case("nextcloud")) {
                // The part before the WebDAV path is the web interface.
                url.split("/remote.php/").next()?.trim_end_matches('/')
            } else {
                url
            }
        }
        _ => return None,
    };
    Some(url.into())
}

fn drive_url(options: &HashMap<String, String>) -> String {
    let folder = ["root_folder_id", "team_drive"]
        .iter()
        .filter_map(|key| options.get(*key))
        .find(|value| !value.is_empty());
    match folder {
        Some(id) => format!(
            "https://drive.google.com/drive/folders/{}",
            url_query_value(id)
        ),
        None => "https://drive.google.com/drive/my-drive".into(),
    }
}

/// Adds the account, because the browser can be signed in to several.
fn google_url(url: String, remote: &Remote, options: &HashMap<String, String>) -> String {
    let named = Some(&remote.name)
        .filter(|name| name.contains('@'))
        .cloned();
    match google_account(options).or(named) {
        Some(account) => format!("{url}?authuser={}", url_query_value(&account)),
        None => url,
    }
}

#[tauri::command]
pub(crate) fn open_config_file(
    kind: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let path = match kind.as_str() {
        "rclone" => state.rclone_config.clone(),
        "app" => app_config_path(),
        "mounts" => mountlet_config_dir().map(|path| path.join("mounts.toml")),
        _ => None,
    }
    .ok_or("Configuration file is unavailable")?;
    open_local_path(&path)
}

#[tauri::command]
pub(crate) fn open_config_backup_folder() -> Result<(), String> {
    let path = mountlet_config_dir()
        .ok_or("Mountlet configuration directory is unavailable")?
        .join("backups");
    fs::create_dir_all(&path).map_err(|error| error.to_string())?;
    open_local_path(&path)
}

#[tauri::command]
pub(crate) async fn clipboard_text(app: tauri::AppHandle) -> Result<String, String> {
    #[cfg(target_os = "linux")]
    {
        run_on_main_async(app, || {
            Ok(gtk::Clipboard::get(&gdk::SELECTION_CLIPBOARD)
                .wait_for_text()
                .map(|text| text.to_string())
                .unwrap_or_default())
        })
        .await?
    }

    #[cfg(not(target_os = "linux"))]
    {
        let _ = app;
        tauri::async_runtime::spawn_blocking(read_clipboard)
            .await
            .map_err(|error| error.to_string())?
    }
}

#[cfg(not(target_os = "linux"))]
fn read_clipboard() -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        let output = Command::new("pbpaste")
            .output()
            .map_err(|error| format!("Could not read the clipboard: {error}"))?;
        if !output.status.success() {
            Err("Could not read the clipboard.".into())
        } else {
            String::from_utf8(output.stdout)
                .map_err(|error| format!("The clipboard does not contain text: {error}"))
        }
    }

    #[cfg(target_os = "windows")]
    {
        let output = Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-Clipboard -Raw",
            ])
            .output()
            .map_err(|error| format!("Could not read the clipboard: {error}"))?;
        if !output.status.success() {
            Err("Could not read the clipboard.".into())
        } else {
            String::from_utf8(output.stdout)
                .map_err(|error| format!("The clipboard does not contain text: {error}"))
        }
    }
}

#[tauri::command]
pub(crate) fn drag_preview_icon() -> Result<String, String> {
    let path = mountlet_state_dir()
        .ok_or("Mountlet state directory is unavailable")?
        .join("drag-preview.png");
    if !path.is_file() {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        fs::write(&path, include_bytes!("../icons/icon.png")).map_err(|error| error.to_string())?;
    }
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
pub(crate) async fn check_prerequisites(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<platform::Prerequisite>, String> {
    let rclone = state.rclone.clone();
    tauri::async_runtime::spawn_blocking(move || platform::check_prerequisites(rclone.as_deref()))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) fn desktop_hints() -> platform::DesktopHints {
    platform::desktop_hints()
}

#[tauri::command]
pub(crate) fn list_file_managers() -> Vec<file_managers::FileManager> {
    file_managers::discover()
}

#[tauri::command]
pub(crate) fn pick_config_bundle_path(save: bool, suggested: String) -> Option<String> {
    platform::pick_bundle_path(save, &suggested)
}

#[tauri::command]
pub(crate) fn show_desktop_notification(title: String, message: String) {
    platform::show_desktop_notification(&title, &message);
}

#[tauri::command]
pub(crate) fn file_icon_data_url(name: String, is_dir: bool) -> Option<String> {
    platform::file_icon_data_url(&name, is_dir)
}

/// A quote inside would end the quoted part. File names cannot contain one, and an
/// address can write it as `%22`.
#[cfg(any(target_os = "windows", test))]
fn cmd_quoted(target: &OsStr) -> String {
    format!("\"{}\"", target.to_string_lossy().replace('"', "%22"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_cannot_end_the_windows_command() {
        let quoted = cmd_quoted("https://a.example/?b=1&calc".as_ref());
        assert_eq!(quoted, r#""https://a.example/?b=1&calc""#);
        let quoted = cmd_quoted(r#"https://a.example/"&calc"#.as_ref());
        assert_eq!(quoted, r#""https://a.example/%22&calc""#);
    }

    #[test]
    fn remotes_open_the_right_web_page() {
        let url = |provider: &str, options: &[(&str, &str)]| {
            let remote = Remote {
                google_group: None,
                configured: true,
                id: "Me__Service".into(),
                name: "Me".into(),
                provider: provider.into(),
                provider_label: String::new(),
                mounted: false,
                used_bytes: None,
                total_bytes: None,
            };
            let options = options
                .iter()
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect();
            remote_browser_url(&remote, &options)
        };
        let is = |expected: &str| Some(expected.to_string());
        assert_eq!(
            url("drive", &[]),
            is("https://drive.google.com/drive/my-drive")
        );
        let shared = [("team_drive", "a/b"), ("email", "u+1@example.com")];
        assert_eq!(
            url("drive", &shared),
            is("https://drive.google.com/drive/folders/a%2Fb?authuser=u%2B1%40example.com")
        );
        assert_eq!(
            url("iclouddrive", &[("service", "photos")]),
            is("https://www.icloud.com/photos/")
        );
        let nextcloud = [
            ("vendor", "nextcloud"),
            ("url", "https://cloud.example/x/remote.php/dav/files/me"),
        ];
        assert_eq!(url("webdav", &nextcloud), is("https://cloud.example/x"));
        let minio = [("provider", "Minio"), ("endpoint", "ftp://host")];
        assert_eq!(url("s3", &minio), None);
        assert_eq!(url("sftp", &[]), None);
    }
}
