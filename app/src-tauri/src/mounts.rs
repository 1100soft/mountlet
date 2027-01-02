//! Mounting remotes as drives, and releasing them.
//!
//! On Linux and macOS rclone runs as a daemon, so that drives outlive the app. A
//! mount is released through the system. On Windows rclone is an ordinary process,
//! which Mountlet has to stop.
//!
//! The person can work on a mounted drive at any time. Never force a mount that is
//! in use, and never touch one that is not Mountlet's.

use crate::app_settings::app_settings;
use crate::app_state::{append_rclone_log, AppState, Remote};
use crate::child_process::Command;
use crate::file_managers;
use crate::folders::EntryRequest;
use crate::mount_settings::{mount_settings, split_shell_words};
use crate::rclone_config::read_rclone_section;
use crate::rclone_messages::Failure;
use crate::remote_paths::{local_path, path_is_mounted, remote_mount_path, remote_source};
use std::fs;
use std::path::Path;
#[cfg(any(not(target_os = "windows"), test))]
use std::path::PathBuf;
use std::time::Duration;

/// Mounts a remote, or releases it if it is mounted. Returns whether it is mounted
/// afterwards.
#[tauri::command]
pub(crate) async fn toggle_mount(
    remote_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<bool, Failure> {
    toggle(&state, remote_id).await
}

pub(crate) async fn toggle(state: &AppState, remote_id: String) -> Result<bool, Failure> {
    let remote = state.require_remote(&remote_id)?;
    let path = remote_mount_path(&remote_id)?;
    let mounted = path_is_mounted(&path);
    let action = if mounted { "Unmounting" } else { "Mounting" };
    append_rclone_log(state, format!("{action} {remote_id}"));
    let command = state.rclone_command();
    let process = state
        .mount_pids
        .lock()
        .ok()
        .and_then(|pids| pids.get(&remote_id).copied());
    let result = tauri::async_runtime::spawn_blocking(move || {
        if mounted {
            let released = release(&remote, &path, process);
            #[cfg(not(target_os = "windows"))]
            if let (Ok(()), Ok(logs)) = (&released, log_folder()) {
                let _ = fs::remove_file(log_file(&logs, &remote_source(&remote.id)));
            }
            released
                .map(|()| None)
                .map_err(|details| format!("Unmount failed:\n{details}").into())
        } else {
            let (rclone, config) = command?;
            mount(&rclone, &config, &remote, &path)
        }
    })
    .await
    .map_err(|error| error.to_string())?;
    match result {
        Ok(process) => {
            if let Ok(mut pids) = state.mount_pids.lock() {
                match process {
                    Some(process) => pids.insert(remote_id, process),
                    None => pids.remove(&remote_id),
                };
            }
            Ok(!mounted)
        }
        Err(failure) => {
            append_rclone_log(state, failure.log_text());
            Err(if mounted {
                release_message(failure.log_text()).into()
            } else {
                failure
            })
        }
    }
}

/// Returns the rclone process on Windows, where Mountlet needs it to release the
/// mount.
fn mount(
    rclone: &str,
    config: &Path,
    remote: &Remote,
    path: &Path,
) -> Result<Option<u32>, Failure> {
    prepare_mount_folder(path)?;
    let mut command = Command::new(rclone);
    command.arg("--config").arg(config);
    let flags = mount_flags(config, &remote.id, &remote.provider);
    let source = remote_source(&remote.id);
    #[cfg(target_os = "windows")]
    let process = start_mount(command, &source, path, &flags)?;
    #[cfg(not(target_os = "windows"))]
    let process = start_mount(command, &source, path, &flags, &log_folder()?)?;
    if wait_until(path, true, Duration::from_secs(10)) {
        Ok(process)
    } else {
        Err("rclone started but the mount did not become available".into())
    }
}

/// Returns early when the folder is in the wanted state.
fn wait_until(path: &Path, mounted: bool, limit: Duration) -> bool {
    const INTERVAL: Duration = Duration::from_millis(200);
    for _ in 0..limit.as_millis() / INTERVAL.as_millis() {
        if path_is_mounted(path) == mounted {
            return true;
        }
        std::thread::sleep(INTERVAL);
    }
    false
}

#[cfg(not(target_os = "windows"))]
fn prepare_mount_folder(path: &Path) -> Result<(), Failure> {
    fs::create_dir_all(path).map_err(|error| error.to_string().into())
}

/// WinFsp creates the mount folder itself, so it must not exist.
#[cfg(target_os = "windows")]
fn prepare_mount_folder(path: &Path) -> Result<(), Failure> {
    let text = |error: std::io::Error| error.to_string();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(text)?;
    }
    if !path.is_dir() {
        return Ok(());
    }
    if fs::read_dir(path).map_err(text)?.next().is_some() {
        return Err(format!(
            "Mount folder {} contains local files. Move them before mounting.",
            path.display()
        )
        .into());
    }
    Ok(fs::remove_dir(path).map_err(text)?)
}

#[cfg(target_os = "windows")]
fn start_mount(
    mut command: std::process::Command,
    source: &str,
    path: &Path,
    flags: &[String],
) -> Result<Option<u32>, Failure> {
    command.arg("mount").arg(source).arg(path).args(flags);
    let process = command.spawn().map_err(|error| error.to_string())?;
    Ok(Some(process.id()))
}

/// Where the daemons write their errors, one file per remote. Private, because a log can
/// name files of the person.
#[cfg(not(target_os = "windows"))]
fn log_folder() -> Result<PathBuf, String> {
    Ok(crate::paths::mountlet_state_dir()
        .ok_or("Mountlet state directory is unavailable")?
        .join("mount-logs"))
}

#[cfg(not(target_os = "windows"))]
fn log_file(logs: &Path, source: &str) -> PathBuf {
    let remote_id = source.split(':').next().unwrap_or_default();
    logs.join(format!("{}.log", crate::paths::mount_slug(remote_id)))
}

/// Keeps the logs of the daemons small, as long as Mountlet runs. Does not return.
///
/// A daemon writes to its log until the drive is released, which can be weeks. Older
/// versions of rclone have no limit of their own.
pub(crate) fn limit_log_sizes() {
    #[cfg(not(target_os = "windows"))]
    if let Ok(logs) = log_folder() {
        loop {
            empty_large_logs(&logs);
            std::thread::sleep(Duration::from_secs(600));
        }
    }
}

/// rclone opens its log for appending, so it goes on at the new end.
#[cfg(not(target_os = "windows"))]
fn empty_large_logs(logs: &Path) {
    const LIMIT: u64 = 1024 * 1024;
    for entry in fs::read_dir(logs).into_iter().flatten().flatten() {
        if entry
            .metadata()
            .is_ok_and(|file| file.is_file() && file.len() > LIMIT)
        {
            let _ = fs::OpenOptions::new()
                .write(true)
                .open(entry.path())
                .and_then(|log| log.set_len(0));
        }
    }
}

/// Starts the daemon and waits until rclone reports that it runs.
///
/// If the daemon stops, rclone only reports its exit code. The reason is in the log
/// of the daemon, so that has to be read too. The log stays while the daemon runs: in a
/// deleted file, nothing could limit its size.
#[cfg(not(target_os = "windows"))]
fn start_mount(
    mut command: std::process::Command,
    source: &str,
    path: &Path,
    flags: &[String],
    logs: &Path,
) -> Result<Option<u32>, Failure> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(logs)
        .and_then(|()| fs::set_permissions(logs, fs::Permissions::from_mode(0o700)))
        .map_err(|error| error.to_string())?;
    let log = log_file(logs, source);
    let errors = log.with_extension("start");
    // A daemon that has not ended yet can still write to the old file.
    let _ = fs::remove_file(&log);
    let status = fs::File::create(&errors).and_then(|errors| {
        command
            .arg("--log-file")
            .arg(&log)
            .args(["--log-level", "ERROR"])
            .arg("mount")
            .arg(source)
            .arg(path)
            .args(flags)
            .arg("--daemon")
            // Not a pipe: the daemon keeps its end open, so reading it would
            // only end when the drive is released.
            .stdout(std::process::Stdio::null())
            .stderr(errors)
            .status()
    });
    let read = |file: &Path| {
        fs::read(file)
            .map(|text| String::from_utf8_lossy(&text).trim().to_string())
            .unwrap_or_default()
    };
    let details = format!("{}\n{}", read(&errors), read(&log));
    let _ = fs::remove_file(&errors);
    if status.as_ref().is_ok_and(|status| status.success()) {
        return Ok(None);
    }
    let _ = fs::remove_file(&log);
    status.map_err(|error| error.to_string())?;
    Err(Failure::from_rclone(
        crate::redaction::redact_sensitive_text(&details).trim(),
    ))
}

/// The options for `rclone mount`. The person's own flags come after the defaults, so
/// that they win.
fn mount_flags(config: &Path, remote_id: &str, provider: &str) -> Vec<String> {
    let mut flags: Vec<String> = default_mount_flags(provider)
        .iter()
        .map(|flag| flag.to_string())
        .collect();
    let options = read_rclone_section(config, remote_id).unwrap_or_default();
    if let Some(value) = options.get("mount_flags") {
        flags.extend(split_shell_words(value));
    }
    if let Some(settings) = mount_settings().remove(remote_id) {
        flags.extend(settings.mount_flags);
    }
    if provider == "iclouddrive" && options.get("service").is_some_and(|name| name == "photos") {
        flags.push("--read-only".into());
    }
    flags
}

fn default_mount_flags(provider: &str) -> &'static [&'static str] {
    match provider {
        "iclouddrive" => &[
            "--vfs-cache-mode",
            "full",
            "--dir-cache-time",
            "30s",
            "--poll-interval",
            "0",
        ],
        "drive" => &[
            "--vfs-cache-mode",
            "full",
            "--vfs-read-ahead",
            "64M",
            "--vfs-cache-max-size",
            "2G",
            "--buffer-size",
            "32M",
            "--dir-cache-time",
            "2m",
            "--poll-interval",
            "30s",
            "--attr-timeout",
            "1s",
            "--no-modtime",
            "--vfs-fast-fingerprint",
            "--links",
        ],
        "dropbox" | "koofr" | "mega" | "webdav" => {
            &["--vfs-cache-mode", "full", "--buffer-size", "16M"]
        }
        "protondrive" => &[
            "--vfs-cache-mode",
            "full",
            "--buffer-size",
            "16M",
            "--dir-cache-time",
            "30s",
        ],
        "s3" => &[
            "--vfs-cache-mode",
            "full",
            "--buffer-size",
            "32M",
            "--attr-timeout",
            "1s",
        ],
        _ => &["--vfs-cache-mode", "full"],
    }
}

/// Releases a mount. An error holds the details for the log.
///
/// `process` is known only if this run of the app started the mount.
#[cfg(target_os = "windows")]
fn release(_remote: &Remote, path: &Path, process: Option<u32>) -> Result<(), String> {
    if let Some(process) = process {
        let _ = Command::new("taskkill")
            .args(["/PID", &process.to_string(), "/T", "/F"])
            .status();
        if wait_until(path, false, Duration::from_secs(5)) {
            return Ok(());
        }
    }
    // A mount whose process is gone leaves an entry that can be removed.
    let _ = fs::remove_dir(path);
    if path_is_mounted(path) {
        Err(String::new())
    } else {
        Ok(())
    }
}

/// Releases a mount. An error holds the details for the log.
#[cfg(not(target_os = "windows"))]
fn release(remote: &Remote, path: &Path, _process: Option<u32>) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    const PROGRAMS: &[&str] = &[
        "/usr/bin/fusermount3",
        "/bin/fusermount3",
        "/usr/bin/fusermount",
        "/bin/fusermount",
        "fusermount3",
        "fusermount",
        "umount",
    ];
    #[cfg(target_os = "macos")]
    const PROGRAMS: &[&str] = &["/sbin/umount"];
    let mut failures = Vec::new();
    for program in PROGRAMS {
        let mut command = Command::new(program);
        if program.contains("fusermount") {
            command.args(["-u", "--"]);
        }
        match command.arg(path).output() {
            Ok(output) => {
                if !path_is_mounted(path) {
                    return Ok(());
                }
                let details = String::from_utf8_lossy(&output.stderr);
                failures.push(format!("{program}: {} {}", output.status, details.trim()));
                if details.to_ascii_lowercase().contains("busy") {
                    // Another program would not help, and stopping rclone could lose
                    // what is still being written.
                    return Err(failures.join("\n"));
                }
            }
            Err(error) => failures.push(format!("{program}: {error}")),
        }
    }
    #[cfg(target_os = "linux")]
    {
        // A daemon started by the desktop session may still be able
        // to release its own mount when this app cannot run FUSE.
        match signal_mount(&remote_source(&remote.id), path, "-TERM") {
            Ok(true) if wait_until(path, false, Duration::from_secs(5)) => return Ok(()),
            Ok(true) => {
                failures.push("rclone did not release the mount after a graceful stop".into())
            }
            Ok(false) => failures.push("No unique rclone daemon matched the mount".into()),
            Err(error) => {
                failures.push(format!("Could not request a graceful rclone stop: {error}"))
            }
        }
    }
    #[cfg(target_os = "macos")]
    let _ = remote;
    Err(failures.join("\n"))
}

/// Sends a signal to the daemon of a mount. Returns false if no process, or more than
/// one, has exactly this source and folder in its arguments.
#[cfg(target_os = "linux")]
pub(crate) fn signal_mount(source: &str, mount_path: &Path, signal: &str) -> std::io::Result<bool> {
    use std::os::unix::{ffi::OsStrExt, fs::MetadataExt};

    let uid = fs::metadata("/proc/self")?.uid();
    let mount_args = [
        b"mount".as_slice(),
        source.as_bytes(),
        mount_path.as_os_str().as_bytes(),
    ];
    let matches_mount = |process: &Path| {
        fs::metadata(process).is_ok_and(|metadata| metadata.uid() == uid)
            && fs::read_link(process.join("exe"))
                .is_ok_and(|exe| exe.file_name().is_some_and(|name| name == "rclone"))
            && fs::read(process.join("cmdline")).is_ok_and(|args| {
                args.split(|byte| *byte == 0)
                    .collect::<Vec<_>>()
                    .windows(3)
                    .any(|args| args == mount_args)
            })
    };
    let mut matching = fs::read_dir("/proc")?.flatten().filter(|entry| {
        entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.parse::<u32>().is_ok())
            && matches_mount(&entry.path())
    });
    let Some(process) = matching.next() else {
        return Ok(false);
    };
    // Look again, because the number can belong to another process by now.
    if matching.next().is_some() || !matches_mount(&process.path()) {
        return Ok(false);
    }
    Ok(Command::new("/bin/kill")
        .args([signal, "--"])
        .arg(process.file_name())
        .status()?
        .success())
}

/// What a person reads when a mount could not be released.
fn release_message(details: &str) -> &'static str {
    let text = details.to_ascii_lowercase();
    // The kernel sets this for a process that may not gain rights. fusermount needs
    // them, so no attempt from here can work.
    let restricted = || {
        cfg!(target_os = "linux")
            && fs::read_to_string("/proc/self/status").is_ok_and(|status| {
                status
                    .lines()
                    .filter_map(|line| line.split_once(':'))
                    .any(|(key, value)| key == "NoNewPrivs" && value.trim() == "1")
            })
    };
    let refused = [
        "permission denied",
        "operation not permitted",
        "not authorized",
        "not the owner",
    ];
    if text.contains("busy") {
        "The drive is in use. Close files, file manager windows, and terminals using it, then try unmounting again."
    } else if restricted() {
        "Linux blocked Mountlet from releasing this mount. The drive is still mounted. See Show rclone output for details."
    } else if refused.iter().any(|marker| text.contains(marker)) {
        "The system refused to unmount this drive. The drive is still mounted. See Show rclone output for details."
    } else {
        "The system could not unmount the drive. See Show rclone output for details."
    }
}

/// Releases mounts of remotes that no longer exist, and removes empty mount folders.
/// Runs once at the start, in its own thread.
#[cfg(target_os = "windows")]
pub(crate) fn cleanup_stale_mounts(_state: &AppState) {
    // WinFsp mount points can remain as blocking reparse points after an
    // interrupted rclone process. They are not safe to enumerate or remove as
    // ordinary directories; a later successful mount can reuse the path.
}

/// Releases mounts of remotes that no longer exist, and removes empty mount folders.
/// Runs once at the start, in its own thread.
#[cfg(not(target_os = "windows"))]
pub(crate) fn cleanup_stale_mounts(_state: &AppState) {
    let Some(root) = crate::paths::mountlet_root().map(|root| root.join("mounted")) else {
        return;
    };
    #[cfg(target_os = "linux")]
    release_unknown_mounts(_state, &root);
    for directory in cleanup_directories(&root, path_is_mounted) {
        if !path_is_mounted(&directory) {
            // Fails for a folder with files in it, which must stay.
            let _ = fs::remove_dir(&directory);
        }
    }
}

#[cfg(target_os = "linux")]
fn release_unknown_mounts(state: &AppState, root: &Path) {
    let expected: Vec<PathBuf> = state
        .remote_list()
        .unwrap_or_default()
        .iter()
        .filter_map(|remote| remote_mount_path(&remote.id).ok())
        .collect();
    for target in unknown_mounts(crate::remote_paths::linux_mount_points(), root, &expected) {
        // `-z` also releases a mount whose rclone is gone and that no longer answers.
        let released = [
            ("fusermount3", vec!["-u", "-z", &target]),
            ("fusermount3", vec!["-u", &target]),
            ("fusermount", vec!["-u", "-z", &target]),
            ("fusermount", vec!["-u", &target]),
            ("umount", vec![&target]),
        ]
        .iter()
        .any(|(program, arguments)| {
            Command::new(program)
                .args(arguments)
                .status()
                .is_ok_and(|status| status.success())
        });
        let result = if released {
            "Released"
        } else {
            "Could not release"
        };
        append_rclone_log(state, format!("{result} stale mount {target}"));
    }
}

/// The mounts inside `root` that belong to no remote.
///
/// Empty if no remote is known. The list is also empty when `rclone.conf` could not
/// be read, and then every drive in use would look unknown.
#[cfg(target_os = "linux")]
fn unknown_mounts(mounts: Vec<String>, root: &Path, expected: &[PathBuf]) -> Vec<String> {
    if expected.is_empty() {
        return Vec::new();
    }
    mounts
        .into_iter()
        .filter(|mount| {
            let path = Path::new(mount);
            path != root && path.starts_with(root) && !expected.iter().any(|known| known == path)
        })
        .collect()
}

/// All folders below `root` that are not inside a mount, the deepest first.
#[cfg(any(not(target_os = "windows"), test))]
fn cleanup_directories(root: &Path, is_mounted: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut directories = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        // Never walk into a live FUSE mount while cleaning empty mount-point
        // directories. A cloud provider can block directory enumeration and
        // hold the entire application startup indefinitely.
        if directory != root && is_mounted(&directory) {
            continue;
        }
        if let Ok(children) = fs::read_dir(&directory) {
            for child in children
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_dir())
            {
                pending.push(child.clone());
                directories.push(child);
            }
        }
    }
    directories.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
    directories
}

/// Opens a folder of a mounted remote in the file manager from the settings.
#[tauri::command(async)]
pub(crate) fn open_mounted_folder(request: EntryRequest) -> Result<(), String> {
    let root = remote_mount_path(&request.remote_id)?;
    let folder = local_path(&root, &request.path).ok_or("Invalid mounted folder path.")?;
    if !path_is_mounted(&root) {
        return Err("This remote folder is not currently mounted.".into());
    }
    let settings = app_settings();
    file_managers::open_mounted_folder(
        &folder,
        &settings.file_manager,
        &settings.open_folder_behavior,
        settings.focus_file_manager,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(not(target_os = "windows"))]
    use crate::rclone_messages::FailureKind;
    use std::env;

    #[cfg(target_os = "linux")]
    #[test]
    fn only_mounts_of_unknown_remotes_are_stale() {
        let root = Path::new("/home/a/Mountlet/mounted");
        let mounts = [
            "/",
            "/home/a/Mountlet/mounted",
            "/home/a/Mountlet/mounted/known",
            "/home/a/Mountlet/mounted/old name",
            "/home/a/Mountlet/mounted-elsewhere/disk",
        ];
        let unknown = |expected: &[PathBuf]| {
            unknown_mounts(mounts.map(String::from).to_vec(), root, expected)
        };
        assert_eq!(
            unknown(&[root.join("known")]),
            ["/home/a/Mountlet/mounted/old name"]
        );
        // As after a failure to read the configuration.
        assert!(unknown(&[]).is_empty());
    }

    #[test]
    fn stale_mount_cleanup_never_descends_into_live_mounts() {
        let root = env::temp_dir().join(format!("mountlet-cleanup-{}", std::process::id()));
        let mounted = root.join("mounted-remote");
        let mounted_child = mounted.join("provider-folder");
        let ordinary_child = root.join("ordinary").join("empty");
        fs::create_dir_all(&mounted_child).unwrap();
        fs::create_dir_all(&ordinary_child).unwrap();

        let directories = cleanup_directories(&root, |path| path == mounted);
        assert!(directories.contains(&mounted));
        assert!(!directories.contains(&mounted_child));
        assert!(directories.contains(&ordinary_child));

        let _ = fs::remove_dir_all(root);
    }

    // rclone's daemon keeps the error output of its parent open while it runs.
    #[cfg(not(target_os = "windows"))]
    #[test]
    fn mounting_does_not_wait_for_the_daemon_to_end() {
        let script = |text: &str| {
            let mut command = Command::new("sh");
            command.args(["-c", text]);
            command
        };
        let logs = env::temp_dir().join(format!("mountlet-logs-{}", std::process::id()));
        let started = std::time::Instant::now();
        let running = script("sleep 20 & exit 0");
        let result = start_mount(running, "a:", Path::new("/a"), &[], &logs);
        assert_eq!(result, Ok(None));
        assert!(started.elapsed() < Duration::from_secs(10));

        // What rclone says before it stops still counts.
        let failing = script("sleep 20 & echo 'ERROR : empty token' >&2; exit 1");
        let failure = start_mount(failing, "a:", Path::new("/a"), &[], &logs).unwrap_err();
        assert_eq!(failure.kind(), Some(FailureKind::SignInRequired));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(fs::read_dir(&logs).unwrap().count(), 0);
        fs::remove_dir_all(logs).unwrap();
    }

    #[cfg(not(target_os = "windows"))]
    #[test]
    fn log_of_a_running_daemon_stays_small() {
        use std::io::Write;
        let logs = env::temp_dir().join(format!("mountlet-limit-{}", std::process::id()));
        let mut command = Command::new("sh");
        // `$1` is the file that follows `--log-file`.
        command.args(["-c", "echo first > \"$1\""]);
        start_mount(command, "My drive:docs", Path::new("/a"), &[], &logs).unwrap();
        let log = logs.join("My_drive.log");
        let mut daemon = fs::OpenOptions::new().append(true).open(&log).unwrap();
        empty_large_logs(&logs);
        assert_eq!(fs::read(&log).unwrap(), b"first\n");
        daemon.write_all(&vec![b'x'; 2 * 1024 * 1024]).unwrap();
        empty_large_logs(&logs);
        daemon.write_all(b"next").unwrap();
        assert_eq!(fs::read(&log).unwrap(), b"next");
        fs::remove_dir_all(logs).unwrap();
    }
}
