//! Starting other programs, on Windows without a console window.

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Stdio;

/// Makes a command. Use this and not `std::process::Command`, which would show a console
/// window on Windows for every program.
pub(crate) struct Command;

impl Command {
    #[allow(clippy::new_ret_no_self)]
    pub(crate) fn new<S: AsRef<OsStr>>(program: S) -> std::process::Command {
        #[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
        let mut command = std::process::Command::new(program);
        #[cfg(target_os = "windows")]
        std::os::windows::process::CommandExt::creation_flags(&mut command, CREATE_NO_WINDOW);
        command
    }

    /// For work that nobody waits for.
    pub(crate) fn low_priority<S: AsRef<OsStr>>(program: S) -> std::process::Command {
        #[cfg(target_os = "windows")]
        {
            let mut command = std::process::Command::new(program);
            std::os::windows::process::CommandExt::creation_flags(
                &mut command,
                CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS,
            );
            command
        }
        #[cfg(not(target_os = "windows"))]
        {
            let mut command = std::process::Command::new("nice");
            command.args(["-n", "10"]).arg(program);
            command
        }
    }
}

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
#[cfg(target_os = "windows")]
const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;

/// Starts a program that goes on by itself.
pub(crate) fn start_detached(command: &mut std::process::Command) -> Result<(), String> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| error.to_string())?;
    // An ended program stays in the process table until its parent has asked for its result.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Where a program is, by name or by path.
pub(crate) fn find_program(name: &str) -> Option<PathBuf> {
    if name.contains(['/', '\\']) {
        return Some(PathBuf::from(name)).filter(|path| path.exists());
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|folder| folder.join(name))
        .find(|path| path.is_file())
}
