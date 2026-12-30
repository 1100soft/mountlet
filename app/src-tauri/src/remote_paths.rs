//! Where a remote is: its address for rclone, its mount folder, and whether that
//! folder is mounted now.

#[cfg(target_os = "macos")]
use crate::child_process::Command;
use crate::mount_settings::mount_settings;
use crate::paths::{mount_slug, mountlet_root};
use std::fs;
use std::path::{Component, Path, PathBuf};
#[cfg(target_os = "windows")]
use std::time::Duration;

/// The folder where a remote is mounted: its own setting, or
/// `<base>/mounted/<slug>`.
pub(crate) fn remote_mount_path(remote_id: &str) -> Result<PathBuf, String> {
    let configured = mount_settings()
        .remove(remote_id)
        .and_then(|settings| settings.mount_path);
    let root = mountlet_root().ok_or("Could not resolve Mountlet's data folder")?;
    Ok(match configured {
        Some(path) if Path::new(&path).is_absolute() => PathBuf::from(path),
        Some(path) => root.join("mounted").join(path),
        None => root.join("mounted").join(mount_slug(remote_id)),
    })
}

/// The address for rclone, `<remote>:<path>`, with the start folder from the settings.
pub(crate) fn remote_source(remote_id: &str) -> String {
    let path = mount_settings()
        .remove(remote_id)
        .map(|settings| settings.remote_path)
        .unwrap_or_default();
    let path = path.trim().trim_start_matches('/');
    if path.is_empty() {
        format!("{remote_id}:")
    } else {
        format!("{remote_id}:{path}")
    }
}

/// The address of a file or folder that the page named.
///
/// Refuses `..`, so that the page cannot leave the start folder. Use this for
/// every path that comes from the page.
pub(crate) fn checked_remote_path(remote_id: &str, path: &str) -> Result<String, String> {
    if remote_id.trim().is_empty() || path.split('/').any(|part| part == "..") {
        return Err("Invalid remote path".into());
    }
    let base = remote_source(remote_id);
    let relative = path.trim_matches('/');
    // After the colon, a slash can mean the root of the server instead of the home
    // folder, for example with SFTP.
    Ok(if relative.is_empty() || base.ends_with(':') {
        format!("{base}{relative}")
    } else {
        format!("{}/{relative}", base.trim_end_matches('/'))
    })
}

/// The local file or folder for a path of a remote.
///
/// The path comes from the page or from the cloud. `None` if it leads out of `folder`.
/// On Windows a file name from the cloud can do that too, such as `..\x`.
pub(crate) fn local_path(folder: &Path, path: &str) -> Option<PathBuf> {
    let relative = Path::new(path.trim_start_matches('/'));
    relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
        .then(|| folder.join(relative))
}

/// Must return quickly: it runs for every remote, also when a mount hangs.
pub(crate) fn path_is_mounted(path: &Path) -> bool {
    #[cfg(target_os = "linux")]
    {
        linux_mount_points().contains(&path.to_string_lossy().into_owned())
    }
    #[cfg(target_os = "windows")]
    {
        let path = path.to_path_buf();
        // Asking about a mount that no longer answers can block. The thread then
        // stays behind, and the folder counts as not mounted.
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
            let mounted = path
                .symlink_metadata()
                .map(|metadata| metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0)
                .unwrap_or(false);
            let _ = sender.send(mounted);
        });
        receiver
            .recv_timeout(Duration::from_millis(200))
            .unwrap_or(false)
    }
    #[cfg(target_os = "macos")]
    {
        let expected = path.to_string_lossy();
        Command::new("/sbin/mount")
            .output()
            .ok()
            .map(|output| {
                String::from_utf8_lossy(&output.stdout)
                    .lines()
                    .any(|line| line.contains(&format!(" on {expected} (")))
            })
            .unwrap_or(false)
    }
}

/// Folder names of all mounts, on Linux only. A fallback for when the mount folder
/// of a remote is unknown. Otherwise use [`path_is_mounted`].
pub(crate) fn mounted_remote_names() -> Vec<String> {
    linux_mount_points()
        .iter()
        .filter_map(|path| Path::new(path).file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect()
}

/// The kernel's list. Reading it never touches a mounted folder, so a mount that
/// no longer answers cannot block here.
pub(crate) fn linux_mount_points() -> Vec<String> {
    fs::read_to_string("/proc/self/mountinfo")
        .unwrap_or_default()
        .lines()
        .filter_map(|line| line.split_whitespace().nth(4))
        .map(|path| path.replace("\\040", " "))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_paths_stay_in_their_folder() {
        let folder = Path::new("/mounted/drive");
        for path in ["..", "../x", "a/../../b", "/../x"] {
            assert_eq!(local_path(folder, path), None, "{path}");
        }
        assert_eq!(local_path(folder, "").unwrap(), folder);
        // An absolute path would replace the folder.
        assert_eq!(local_path(folder, "/etc").unwrap(), folder.join("etc"));
        assert_eq!(local_path(folder, "a..b/c").unwrap(), folder.join("a..b/c"));
        #[cfg(windows)]
        for path in ["C:\\x", "C:x", "..\\x"] {
            assert_eq!(local_path(folder, path), None, "{path}");
        }
    }

    #[test]
    fn page_cannot_leave_the_start_folder() {
        for path in ["..", "../x", "a/../b", "a/.."] {
            assert!(checked_remote_path("example", path).is_err(), "{path}");
        }
        assert!(checked_remote_path(" ", "a").is_err());
        assert_eq!(
            checked_remote_path("mountlet-test-remote", "/a..b/c/").unwrap(),
            "mountlet-test-remote:a..b/c"
        );
        assert_eq!(
            checked_remote_path("mountlet-test-remote", "/").unwrap(),
            "mountlet-test-remote:"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn mounted_folder_is_told_from_an_ordinary_one() {
        assert!(path_is_mounted(Path::new("/proc")));
        assert!(!path_is_mounted(Path::new("/proc/self")));
        assert!(mounted_remote_names().contains(&"proc".to_string()));
    }
}
