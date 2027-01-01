//! What differs between desktops and systems: the display server, what must be installed, the
//! port for signing in, terminals, file dialogs and notifications.

use crate::child_process::{find_program, start_detached, Command};
use crate::rclone_config::create_rclone_config;
use serde::Serialize;
use std::net::TcpListener;
use std::path::Path;

/// rclone waits here for the reply of the browser after a sign-in.
const RCLONE_OAUTH_LOCAL_PORT: u16 = 53682;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Prerequisite {
    key: &'static str,
    label: &'static str,
    ready: bool,
    detail: String,
    help_url: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DesktopHints {
    wayland: bool,
    gnome: bool,
    pub(crate) pin_supported: bool,
    system_name: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OauthPortStatus {
    pub(crate) available: bool,
    /// The program that uses the port, as the system describes it.
    owner: String,
    pub(crate) rclone_pid: Option<u32>,
}

/// The names that the Python version of Mountlet got from its system.
pub(crate) fn system_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "Darwin"
    } else {
        "Linux"
    }
}

pub(crate) fn desktop_hints() -> DesktopHints {
    let wayland = is_wayland();
    let gnome = is_gnome();
    DesktopHints {
        pin_supported: !(wayland && gnome),
        wayland,
        gnome,
        system_name: system_name(),
    }
}

pub(crate) fn is_wayland() -> bool {
    cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some()
}

pub(crate) fn is_gnome() -> bool {
    cfg!(target_os = "linux")
        && ["XDG_CURRENT_DESKTOP", "DESKTOP_SESSION"]
            .into_iter()
            .filter_map(|name| std::env::var(name).ok())
            .any(|value| value.to_ascii_lowercase().contains("gnome"))
}

/// Wayland does not let the app place a second window, so there is only one.
pub(crate) fn effective_window_mode(requested: &str) -> String {
    if is_wayland() || requested == "single" {
        "single".into()
    } else {
        "multiple".into()
    }
}

pub(crate) fn check_prerequisites(rclone: Option<&str>) -> Vec<Prerequisite> {
    let found = rclone.filter(|path| Path::new(path).is_file() || find_program(path).is_some());
    let (driver, driver_help, driver_guidance) = if cfg!(target_os = "windows") {
        (
            "WinFsp",
            "https://winfsp.dev/rel/",
            "Install WinFsp to enable filesystem mounts.",
        )
    } else if cfg!(target_os = "macos") {
        (
            "macFUSE",
            "https://macfuse.github.io/",
            "Install macFUSE to enable filesystem mounts.",
        )
    } else {
        (
            "FUSE",
            "https://rclone.org/install/#installing-on-linux",
            "Install FUSE: sudo apt install fuse3",
        )
    };
    let rclone_guidance = if cfg!(target_os = "linux") {
        "Install rclone: sudo apt install rclone"
    } else {
        "Install rclone."
    };
    let driver_ready = mount_driver_available();
    vec![
        Prerequisite {
            key: "rclone",
            label: "rclone",
            ready: found.is_some(),
            detail: found.map_or(rclone_guidance.into(), |path| format!("Found {path}")),
            help_url: "https://rclone.org/install/",
        },
        Prerequisite {
            key: "mount_driver",
            label: driver,
            ready: driver_ready,
            detail: if driver_ready {
                format!("Found {driver} mount support.")
            } else {
                driver_guidance.into()
            },
            help_url: driver_help,
        },
    ]
}

fn mount_driver_available() -> bool {
    let exists = |path: &str| Path::new(path).exists();
    if cfg!(target_os = "windows") {
        find_program("winfsp-x64.dll").is_some()
            || exists(r"C:\Program Files (x86)\WinFsp\bin\winfsp-x64.dll")
            || exists(r"C:\Program Files\WinFsp\bin\winfsp-x64.dll")
    } else if cfg!(target_os = "macos") {
        exists("/Library/Filesystems/macfuse.fs") || exists("/Library/Filesystems/osxfuse.fs")
    } else {
        find_program("fusermount3").is_some() || find_program("fusermount").is_some()
    }
}

/// For the diagnostics that people send with a report.
pub(crate) fn mount_driver_about_line() -> String {
    let state = || {
        if mount_driver_available() {
            "installed"
        } else {
            "unavailable"
        }
        .to_string()
    };
    if cfg!(target_os = "windows") {
        format!("WinFsp: {}", winfsp_version().unwrap_or_else(state))
    } else if cfg!(target_os = "macos") {
        format!("macFUSE: {}", state())
    } else {
        let program = find_program("fusermount3").or_else(|| find_program("fusermount"));
        let program = program.map(|path| path.display().to_string());
        format!("FUSE: {}", program.unwrap_or_else(state))
    }
}

fn winfsp_version() -> Option<String> {
    let text =
        output_of(Command::new("reg").args(["query", r"HKLM\SOFTWARE\WinFsp", "/v", "Version"]))?;
    let line = text.lines().find(|line| line.contains("Version"))?;
    line.split_whitespace().last().map(str::to_string)
}

/// What a program wrote, without surrounding spaces. `None` if it failed or wrote nothing.
fn output_of(command: &mut std::process::Command) -> Option<String> {
    let output = command.output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?.trim().to_string();
    (output.status.success() && !text.is_empty()).then_some(text)
}

pub(crate) fn oauth_port_status() -> OauthPortStatus {
    let available = TcpListener::bind(("127.0.0.1", RCLONE_OAUTH_LOCAL_PORT)).is_ok();
    let owner = if available {
        String::new()
    } else {
        port_owner(RCLONE_OAUTH_LOCAL_PORT)
    };
    OauthPortStatus {
        available,
        rclone_pid: rclone_pid(&owner),
        owner,
    }
}

pub(crate) fn terminate_process_id(pid: u32) -> bool {
    let pid = pid.to_string();
    let status = if cfg!(target_os = "windows") {
        Command::new("taskkill")
            .args(["/PID", &pid, "/T", "/F"])
            .status()
    } else {
        Command::new("kill").args(["-TERM", &pid]).status()
    };
    status.is_ok_and(|status| status.success())
}

/// Whether Mountlet started this rclone. A person who runs `rclone config` in a terminal does
/// not use these options.
pub(crate) fn is_mountlet_sign_in(pid: u32) -> bool {
    output_of(Command::new("ps").args(["-o", "args=", "-p", &pid.to_string()]))
        .is_some_and(|arguments| is_sign_in_command(&arguments))
}

fn is_sign_in_command(arguments: &str) -> bool {
    arguments.contains(" config ")
        && [" --auto-confirm", " --non-interactive"]
            .iter()
            .any(|option| arguments.contains(option))
}

/// The line of `ss` or `lsof` about the port. Empty if unknown, as on Windows, which has
/// neither.
fn port_owner(port: u16) -> String {
    let commands = [
        format!("ss -ltnp sport = :{port}"),
        format!("lsof -nP -iTCP:{port} -sTCP:LISTEN"),
    ];
    commands
        .iter()
        .filter_map(|command| command.split_once(' '))
        .filter(|(program, _)| find_program(program).is_some())
        .find_map(|(program, arguments)| {
            output_of(Command::new(program).args(arguments.split(' ')))
        })
        .map(|text| {
            // `ss` names the process only if it belongs to this user. The first line is a
            // heading.
            let line = text
                .lines()
                .find(|line| line.contains("pid="))
                .or_else(|| text.lines().nth(1))
                .unwrap_or(&text);
            line.trim().to_string()
        })
        .unwrap_or_default()
}

/// `ss` writes `pid=123`. In a line of `lsof`, the first number is the process.
fn rclone_pid(owner: &str) -> Option<u32> {
    if !owner.to_ascii_lowercase().contains("rclone") {
        return None;
    }
    let from = owner.split("pid=").nth(1).unwrap_or(owner);
    from.split(|character: char| !character.is_ascii_digit())
        .find(|digits| !digits.is_empty())?
        .parse()
        .ok()
}

/// For the settings that Mountlet does not have. Returns the path of the configuration.
pub(crate) fn open_rclone_config_terminal(rclone: &str, config: &Path) -> Result<String, String> {
    create_rclone_config(config)?;
    let path = config.display().to_string();
    #[cfg(target_os = "windows")]
    {
        // Not hidden, unlike other programs: the person types in this window.
        std::process::Command::new("cmd")
            .args([
                "/c",
                "start",
                "Mountlet rclone config",
                "cmd.exe",
                "/k",
                &format!("\"{rclone}\" --config \"{path}\" config"),
            ])
            .spawn()
            .map_err(|error| error.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        let line = format!(
            "{} --config {} config",
            shell_quoted(rclone),
            shell_quoted(&path)
        );
        start_detached(Command::new("osascript").args([
            "-e",
            &format!(
                "tell application \"Terminal\" to do script {}",
                applescript_text(&line)
            ),
        ]))?;
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    open_linux_terminal(&format!(
        "{} --config {} config; printf '\\nPress Enter to close this terminal...'; read _",
        shell_quoted(rclone),
        shell_quoted(&path)
    ))?;
    Ok(path)
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn open_linux_terminal(line: &str) -> Result<(), String> {
    let title = "Mountlet rclone config";
    let shell = ["sh", "-lc", line];
    // This one takes the command as one text.
    let quoted = format!("sh -lc {}", shell_quoted(line));
    let terminals: [(&str, &str, &str, &[&str]); 5] = [
        ("x-terminal-emulator", "-T", "-e", &shell),
        ("konsole", "--title", "-e", &shell),
        ("gnome-terminal", "--title", "--", &shell),
        ("xfce4-terminal", "--title", "-e", &[&quoted]),
        ("xterm", "-T", "-e", &shell),
    ];
    for (terminal, title_option, command_option, command) in terminals {
        if find_program(terminal).is_none() {
            continue;
        }
        let started = start_detached(
            Command::new(terminal)
                .args([title_option, title, command_option])
                .args(command),
        );
        if started.is_ok() {
            return Ok(());
        }
    }
    Err("No terminal emulator was found. Install x-terminal-emulator, Konsole, GNOME Terminal, XFCE Terminal, or xterm.".into())
}

/// Asks where to save or open a bundle. `None` if the person canceled, or if a Linux system has
/// no program for it.
pub(crate) fn pick_bundle_path(save: bool, suggested: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let prompt = "with prompt \"Mountlet config bundle\"";
        let choose = if save {
            let name = applescript_text(suggested);
            format!("choose file name {prompt} default name {name}")
        } else {
            format!("choose file {prompt}")
        };
        output_of(Command::new("osascript").args(["-e", &format!("POSIX path of ({choose})")]))
    }
    #[cfg(target_os = "windows")]
    {
        let kind = if save { "Save" } else { "Open" };
        let name = powershell_text(suggested);
        output_of(Command::new("powershell").args(["-NoProfile", "-Command", &format!(
            "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.{kind}FileDialog; $d.Filter = 'Mountlet bundle (*.mountlet)|*.mountlet|All files (*.*)|*.*'; $d.FileName = {name}; if ($d.ShowDialog() -eq 'OK') {{ $d.FileName }}"
        )]))
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    if find_program("zenity").is_some() {
        let mut command = Command::new("zenity");
        command.args([
            "--file-selection",
            "--title=Mountlet config bundle",
            "--file-filter=*.mountlet",
            &format!("--filename={suggested}"),
        ]);
        if save {
            command.args(["--save", "--confirm-overwrite"]);
        }
        output_of(&mut command)
    } else {
        find_program("kdialog")?;
        let kind = if save {
            "--getsavefilename"
        } else {
            "--getopenfilename"
        };
        output_of(Command::new("kdialog").args([kind, suggested, "*.mountlet"]))
    }
}

/// Shows nothing if the desktop has no notifications.
pub(crate) fn show_desktop_notification(title: &str, message: &str) {
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut command = Command::new("notify-send");
        command.args(["-a", "Mountlet", "--", title, message]);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("osascript");
        command.args([
            "-e",
            &format!(
                "display notification {} with title {}",
                applescript_text(message),
                applescript_text(title)
            ),
        ]);
        command
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut command = Command::new("powershell");
        command.args(["-NoProfile", "-Command", &format!(
            "[Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime] > $null; $template = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02); $text = $template.GetElementsByTagName('text'); $text.Item(0).AppendChild($template.CreateTextNode({})) > $null; $text.Item(1).AppendChild($template.CreateTextNode({})) > $null; [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('Mountlet').Show($template)",
            powershell_text(title),
            powershell_text(message)
        )]);
        command
    };
    let _ = start_detached(&mut command);
}

// Text inside a script. A message can contain names of files, which other people choose, so
// none of it may end the text and run as a command.

#[cfg(any(target_os = "macos", test))]
fn applescript_text(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// PowerShell takes typographic quotes for ordinary ones, also in `it’s`.
#[cfg(any(target_os = "windows", test))]
fn powershell_text(value: &str) -> String {
    let mut text = String::from("'");
    for character in value.chars() {
        text.push(character);
        if matches!(
            character,
            '\'' | '\u{2018}' | '\u{2019}' | '\u{201a}' | '\u{201b}'
        ) {
            text.push(character);
        }
    }
    text + "'"
}

#[cfg(any(not(target_os = "windows"), test))]
fn shell_quoted(value: &str) -> String {
    let plain = |character: char| {
        character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.' | '/' | ':')
    };
    if !value.is_empty() && value.chars().all(plain) {
        value.into()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wayland_forces_single_window_mode() {
        if is_wayland() {
            assert_eq!(effective_window_mode("multiple"), "single");
        } else {
            assert_eq!(effective_window_mode("multiple"), "multiple");
            assert_eq!(effective_window_mode("single"), "single");
        }
    }

    #[test]
    fn text_cannot_leave_its_quotes_in_a_script() {
        assert_eq!(applescript_text(r#"a\" & b"#), r#""a\\\" & b""#);
        assert_eq!(powershell_text("it’s 'x'; y"), "'it’’s ''x''; y'");
        assert_eq!(shell_quoted("/home/a/it's"), r"'/home/a/it'\''s'");
        assert_eq!(shell_quoted("/usr/bin/rclone"), "/usr/bin/rclone");
    }

    #[test]
    fn rclone_is_found_behind_the_sign_in_port() {
        let ss = r#"LISTEN 0 4096 127.0.0.1:53682 0.0.0.0:* users:(("rclone",pid=4242,fd=8))"#;
        assert_eq!(rclone_pid(ss), Some(4242));
        assert_eq!(
            rclone_pid("rclone  4242 me 8u IPv4 TCP 127.0.0.1:53682"),
            Some(4242)
        );
        assert_eq!(rclone_pid(r#"users:(("other",pid=4242,fd=8))"#), None);
        assert_eq!(rclone_pid(""), None);
        let config = "rclone --config /home/a/rclone.conf config";
        assert!(is_sign_in_command(&format!(
            "{config} reconnect a: --auto-confirm"
        )));
        assert!(is_sign_in_command(&format!(
            "{config} update a --non-interactive"
        )));
        assert!(!is_sign_in_command(&format!("{config} reconnect a:")));
    }
}
