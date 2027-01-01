//! Which computer this is, for the license and the trial.

use crate::paths::home_relative;
use crate::platform::system_name;
use sha2::{Digest, Sha256};
use std::env;
use std::fs;

/// Changes with the computer, its system and the user. Stored trials and activated licenses
/// refer to it, so its parts must not change.
pub(crate) fn machine_hint() -> String {
    let home = home_relative(&[]).unwrap_or_default();
    let parts = format!(
        "{}|{}|{}|{}",
        system_name(),
        architecture(),
        machine_identifier(),
        home.to_str().unwrap_or("")
    );
    hex::encode(Sha256::digest(parts.as_bytes()))
}

/// The names that the Python version of Mountlet got from its system.
fn architecture() -> &'static str {
    match (env::consts::OS, env::consts::ARCH) {
        ("windows", "x86_64") => "AMD64",
        ("macos", "aarch64") => "arm64",
        (_, value) => value,
    }
}

fn machine_identifier() -> String {
    system_identifier().unwrap_or_else(|| env::var("HOSTNAME").unwrap_or_else(|_| "unknown".into()))
}

#[cfg(target_os = "linux")]
fn system_identifier() -> Option<String> {
    ["/etc/machine-id", "/var/lib/dbus/machine-id"]
        .into_iter()
        .filter_map(|path| fs::read_to_string(path).ok())
        .find(|value| !value.trim().is_empty())
        .map(|value| format!("machine-id:{}", value.trim()))
}

#[cfg(target_os = "windows")]
fn system_identifier() -> Option<String> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE)
        .open_subkey(r"SOFTWARE\Microsoft\Cryptography")
        .ok()?;
    let value: String = key.get_value("MachineGuid").ok()?;
    (!value.trim().is_empty()).then(|| format!("machine-guid:{}", value.trim()))
}

#[cfg(target_os = "macos")]
fn system_identifier() -> Option<String> {
    let output = crate::child_process::Command::new("ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    // The line is `"IOPlatformUUID" = "<value>"`, and this takes the white space after the
    // value, not the value. So this part is the same on every Mac. With the value, all
    // licensed Macs would count as new devices.
    let value = text.split("\"IOPlatformUUID\"").nth(1)?.split('"').nth(2)?;
    Some(format!("platform-uuid:{value}"))
}

fn host_name() -> String {
    let not_empty = |value: String| Some(value.trim().to_string()).filter(|name| !name.is_empty());
    env::var("HOSTNAME")
        .or_else(|_| env::var("COMPUTERNAME"))
        .ok()
        .and_then(not_empty)
        .or_else(|| fs::read_to_string("/etc/hostname").ok().and_then(not_empty))
        .unwrap_or_else(|| "This device".into())
}

/// Suggested as the name of this computer in the list of licensed devices.
pub(crate) fn default_device_label() -> String {
    format!("{} ({})", host_name(), system_name())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_license_device_label_identifies_the_machine_and_platform() {
        let label = default_device_label();
        let (machine, platform) = label.rsplit_once(" (").expect("platform suffix");
        assert!(!machine.trim().is_empty());
        assert!(platform.ends_with(')'));
    }
}
