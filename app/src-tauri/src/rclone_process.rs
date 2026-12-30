//! Finds the rclone program and runs it for short tasks.
//!
//! Always start rclone off the UI thread. A command can take minutes when the
//! network is slow, and a sign-in lasts until the person finishes it.

use crate::app_state::{CacheState, FileEntry};
use crate::child_process::Command;
use crate::rclone_messages::{browser_auth_line, Failure};
use serde::Deserialize;
use std::env;
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};
use tauri::Emitter;

/// The rclone program: chosen by a variable, bundled with Mountlet, or the one on
/// the `PATH`, in this order.
pub(crate) fn find_rclone() -> String {
    if let Some(configured) = env::var_os("RCLONE_BINARY").or_else(|| env::var_os("RCLONE_PATH")) {
        return PathBuf::from(configured).to_string_lossy().into_owned();
    }
    let executable = if cfg!(target_os = "windows") {
        "rclone.exe"
    } else {
        "rclone"
    };
    if let Ok(current) = env::current_exe() {
        let version = env!("CARGO_PKG_VERSION");
        let target = format!("{}-{}", env::consts::OS, env::consts::ARCH);
        for ancestor in current.ancestors().take(6) {
            for candidate in [
                ancestor
                    .join("rclone")
                    .join(version)
                    .join(&target)
                    .join(executable),
                ancestor
                    .join("resources")
                    .join("rclone")
                    .join(version)
                    .join(&target)
                    .join(executable),
                ancestor
                    .join("resources")
                    .join("vendor")
                    .join("rclone")
                    .join(version)
                    .join(&target)
                    .join(executable),
                ancestor
                    .join("vendor")
                    .join("rclone")
                    .join(version)
                    .join(&target)
                    .join(executable),
                ancestor.join("vendor").join("rclone").join(executable),
                ancestor.join(executable),
            ] {
                if candidate.is_file() {
                    return prepare_bundled_rclone(&candidate)
                        .to_string_lossy()
                        .into_owned();
                }
            }
        }
    }
    executable.into()
}

fn prepare_bundled_rclone(source: &Path) -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        // Mount processes can outlive the UI. Run the bundled binary from an
        // app-versioned, installer-external directory so an upgrade never has
        // to terminate those rclone processes or overwrite their executable.
        use std::fs;
        if let Some(root) = env::var_os("LOCALAPPDATA").map(PathBuf::from) {
            let destination = root
                .join("Mountlet/runtime")
                .join(env!("CARGO_PKG_VERSION"))
                .join("rclone.exe");
            if !destination.is_file() {
                if let Some(parent) = destination.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if fs::copy(source, &destination).is_err() {
                    return source.to_path_buf();
                }
            }
            return destination;
        }
    }
    source.to_path_buf()
}

/// Runs a command and collects its output.
///
/// Tells the page with `browser-auth-started` as soon as rclone waits for the
/// browser, so that it can explain what to do. Pass no app to skip that.
pub(crate) fn capture_rclone(
    mut command: std::process::Command,
    app: Option<tauri::AppHandle>,
) -> Result<Output, String> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let mut stdout = child.stdout.take().ok_or("Could not read rclone output")?;
    let stderr = child.stderr.take().ok_or("Could not read rclone errors")?;
    let stdout_reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        stdout.read_to_end(&mut bytes).map(|_| bytes)
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut line = String::new();
        let mut bytes = Vec::new();
        let mut announced = false;
        loop {
            line.clear();
            let count = reader
                .read_line(&mut line)
                .map_err(|error| error.to_string())?;
            if count == 0 {
                break;
            }
            if !announced && browser_auth_line(&line) {
                announced = true;
                if let Some(app) = &app {
                    let _ = app.emit("browser-auth-started", ());
                }
            }
            bytes.extend_from_slice(line.as_bytes());
        }
        Ok::<Vec<u8>, String>(bytes)
    });
    let status = child.wait().map_err(|error| error.to_string())?;
    let stdout = stdout_reader
        .join()
        .map_err(|_| "Could not join rclone output reader")?
        .map_err(|error| error.to_string())?;
    let stderr = stderr_reader
        .join()
        .map_err(|_| "Could not join rclone error reader")??;
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// Runs a command that has nothing to return, such as a copy.
pub(crate) fn run_rclone(
    rclone: &str,
    config: &Path,
    operation: &str,
    addresses: &[impl AsRef<OsStr>],
) -> Result<(), Failure> {
    let output = Command::new(rclone)
        .arg("--config")
        .arg(config)
        .arg(operation)
        .args(addresses)
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(Failure::from_rclone(output_text(&output)))
    }
}

/// Runs a command and collects its output. Stops it after `timeout`, and then
/// returns `None`.
pub(crate) fn output_within(
    command: &mut std::process::Command,
    timeout: Duration,
) -> Result<Option<Output>, String> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    // rclone stops when a pipe is full, so read both while it runs.
    let stdout = read_in_background(child.stdout.take());
    let stderr = read_in_background(child.stderr.take());
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let [stdout, stderr] = [stdout, stderr].map(|reader| {
        reader
            .join()
            .map_err(|_| "Could not read rclone output".to_string())?
            .map_err(|error| error.to_string())
    });
    Ok(Some(Output {
        status,
        stdout: stdout?,
        stderr: stderr?,
    }))
}

fn read_in_background(
    pipe: Option<impl Read + Send + 'static>,
) -> std::thread::JoinHandle<std::io::Result<Vec<u8>>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            pipe.read_to_end(&mut bytes)?;
        }
        Ok(bytes)
    })
}

/// One item of `rclone lsjson`.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ListedEntry {
    pub(crate) name: String,
    /// Relative to the folder that was listed.
    pub(crate) path: String,
    pub(crate) is_dir: bool,
    /// Negative if the service does not say.
    #[serde(default)]
    size: i64,
    /// Such as `2024-05-06T07:08:09.123Z`.
    #[serde(default)]
    pub(crate) mod_time: String,
}

impl ListedEntry {
    /// `path` is the full path in the remote. The time keeps its minutes only.
    pub(crate) fn into_file_entry(self, remote_id: &str, path: String) -> FileEntry {
        FileEntry {
            id: format!("{remote_id}:{path}"),
            remote_id: remote_id.into(),
            path,
            name: self.name,
            is_dir: self.is_dir,
            size: self.size.max(0) as u64,
            modified: self
                .mod_time
                .get(..16)
                .unwrap_or(&self.mod_time)
                .replace('T', " "),
            cache: CacheState::default(),
        }
    }
}

/// Everything that rclone wrote, for [`Failure::from_rclone`].
pub(crate) fn output_text(output: &Output) -> String {
    [&output.stdout, &output.stderr]
        .map(|bytes| String::from_utf8_lossy(bytes).trim().to_string())
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Encodes a password the way `rclone.conf` stores it. This hides it from a glance
/// only. Anyone with the file can decode it.
pub(crate) fn obscure_secret(rclone: &str, value: &str) -> Result<String, Failure> {
    // rclone reads one line, and would drop the rest without an error.
    if value.contains(['\n', '\r']) {
        return Err("A password cannot contain a line break.".into());
    }
    // Other users of the computer can read a program's arguments, so the password
    // goes through standard input.
    let mut child = Command::new(rclone)
        .args(["obscure", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| error.to_string())?;
    let mut input = child.stdin.take().ok_or("Could not write to rclone")?;
    let written = writeln!(input, "{value}");
    drop(input);
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    let obscured = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !output.status.success() || obscured.is_empty() {
        return Err(Failure::from_rclone(output_text(&output)));
    }
    written.map_err(|error| error.to_string())?;
    Ok(obscured)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn slow_command_is_stopped_and_large_output_is_complete() {
        let run = |script: &str, seconds| {
            let mut command = Command::new("sh");
            command.args(["-c", script]);
            output_within(&mut command, Duration::from_secs(seconds)).unwrap()
        };
        assert!(run("exec sleep 30", 0).is_none());
        // More than a pipe holds.
        let output = run("head -c 300000 /dev/zero; echo late >&2; exit 3", 30).unwrap();
        assert_eq!(output.stdout.len(), 300_000);
        assert_eq!(output.stderr, b"late\n");
        assert_eq!(output.status.code(), Some(3));
    }
}
