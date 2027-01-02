//! Which computer this is, for the license and the trial.

use crate::paths::home_relative;
use crate::platform::system_name;
use sha2::{Digest, Sha256};
use std::env;
use std::fs;

/// Changes with the computer, its system and the user. Stored trials and activated licenses
/// refer to it, so its parts must not change.
pub(crate) fn machine_hint() -> String {
    hint(&machine_identifier())
}

/// What [`machine_hint`] was on a Mac up to version 0.7.8. It did not contain the hardware
/// ID. The license server needs it once, to recognize a device that was activated with it.
pub(crate) fn previous_machine_hint() -> Option<String> {
    #[cfg(target_os = "macos")]
    return Some(hint(&format!(
        "platform-uuid:{}",
        platform_uuid(&hardware()?)?.1
    )));
    #[cfg(not(target_os = "macos"))]
    None
}

fn hint(machine_identifier: &str) -> String {
    let home = home_relative(&[]).unwrap_or_default();
    let parts = format!(
        "{}|{}|{}|{}",
        system_name(),
        architecture(),
        machine_identifier,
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
    Some(format!("platform-uuid:{}", platform_uuid(&hardware()?)?.0))
}

#[cfg(target_os = "macos")]
fn hardware() -> Option<String> {
    let output = crate::child_process::Command::new("ioreg")
        .args(["-rd1", "-c", "IOPlatformExpertDevice"])
        .output()
        .ok()?;
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The ID from a line such as `"IOPlatformUUID" = "<ID>"`, and the white space after it,
/// which older versions took for the ID.
#[cfg(any(target_os = "macos", test))]
fn platform_uuid(hardware: &str) -> Option<(&str, &str)> {
    let mut parts = hardware
        .split("\"IOPlatformUUID\"")
        .nth(1)?
        .split('"')
        .skip(1);
    Some((parts.next().filter(|id| !id.is_empty())?, parts.next()?))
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
    fn mac_is_recognized_by_its_hardware_id() {
        let hardware =
            "+-o Mac\n    {\n      \"IOPlatformUUID\" = \"AB-12\"\n      \"model\" = <\"Mac\">\n";
        assert_eq!(platform_uuid(hardware), Some(("AB-12", "\n      ")));
        assert_eq!(platform_uuid("nothing"), None);
    }

    #[test]
    fn default_license_device_label_identifies_the_machine_and_platform() {
        let label = default_device_label();
        let (machine, platform) = label.rsplit_once(" (").expect("platform suffix");
        assert!(!machine.trim().is_empty());
        assert!(platform.ends_with(')'));
    }
}
