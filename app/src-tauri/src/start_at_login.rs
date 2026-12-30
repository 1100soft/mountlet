//! Starts Mountlet when the person signs in to the computer: a registry value on
//! Windows, a launch agent on macOS, an autostart entry on Linux.

#[cfg(target_os = "windows")]
use crate::child_process::Command;
#[cfg(not(target_os = "windows"))]
use crate::paths::home_relative;
use std::env;
#[cfg(not(target_os = "windows"))]
use std::fs;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

/// Adds or removes the entry for the program that runs now.
pub(crate) fn apply_start_at_login(enabled: bool) -> Result<(), String> {
    let executable = env::current_exe().map_err(|error| error.to_string())?;
    #[cfg(target_os = "windows")]
    {
        let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
        let mut command = Command::new("reg");
        if enabled {
            command
                .args(["add", key, "/v", "Mountlet", "/t", "REG_SZ", "/d"])
                .arg(format!("\"{}\"", executable.display()))
                .arg("/f");
        } else {
            command.args(["delete", key, "/v", "Mountlet", "/f"]);
        }
        let status = command.status().map_err(|error| error.to_string())?;
        if !status.success() {
            return Err("Windows could not update the login startup entry".into());
        }
    }
    #[cfg(target_os = "macos")]
    {
        let path = home_relative(&["Library", "LaunchAgents", "app.mountlet.desktop.plist"])
            .ok_or("Could not resolve LaunchAgents")?;
        if enabled {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            let executable = xml_text(&executable.to_string_lossy());
            fs::write(&path, format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?><!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\"><plist version=\"1.0\"><dict><key>Label</key><string>app.mountlet.desktop</string><key>ProgramArguments</key><array><string>{executable}</string></array><key>RunAtLoad</key><true/></dict></plist>"))
                .map_err(|error| error.to_string())?;
        } else if path.exists() {
            fs::remove_file(path).map_err(|error| error.to_string())?;
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        let path = env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| home_relative(&[".config"]))
            .ok_or("Could not resolve the autostart folder")?
            .join("autostart/mountlet.desktop");
        if enabled {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            fs::write(&path, format!("[Desktop Entry]\nType=Application\nName=Mountlet\nExec={}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n", desktop_argument(&executable.to_string_lossy())))
                .map_err(|error| error.to_string())?;
        } else if path.exists() {
            fs::remove_file(path).map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

/// One argument for `Exec` in a desktop entry. The value is read twice: first as text,
/// where a backslash starts an escape, then as a command line with quotes.
#[cfg(any(target_os = "linux", test))]
fn desktop_argument(text: &str) -> String {
    let mut quoted = String::from('"');
    for character in text.chars() {
        match character {
            '"' | '`' | '$' => quoted.push_str(r"\\"),
            '\\' => quoted.push_str(r"\\\"),
            '%' => quoted.push('%'),
            _ => {}
        }
        quoted.push(character);
    }
    quoted + "\""
}

#[cfg(any(target_os = "macos", test))]
fn xml_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_of_the_program_is_escaped() {
        assert_eq!(
            desktop_argument("/usr/bin/mountlet"),
            "\"/usr/bin/mountlet\""
        );
        assert_eq!(
            desktop_argument(r#"/a b/100%/$x`"\y"#),
            r#""/a b/100%%/\\$x\\`\\"\\\\y""#
        );
        assert_eq!(xml_text("/a & <b>"), "/a &amp; &lt;b&gt;");
    }
}
