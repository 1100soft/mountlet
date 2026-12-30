use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::Path;

const OAUTH_VARIABLES: [&str; 12] = [
    "MOUNTLET_DRIVE_CLIENT_ID",
    "MOUNTLET_DRIVE_CLIENT_SECRET",
    "MOUNTLET_GPHOTOS_CLIENT_ID",
    "MOUNTLET_GPHOTOS_CLIENT_SECRET",
    "MOUNTLET_DROPBOX_CLIENT_ID",
    "MOUNTLET_DROPBOX_CLIENT_SECRET",
    "MOUNTLET_ONEDRIVE_CLIENT_ID",
    "MOUNTLET_ONEDRIVE_CLIENT_SECRET",
    "MOUNTLET_BOX_CLIENT_ID",
    "MOUNTLET_BOX_CLIENT_SECRET",
    "MOUNTLET_PCLOUD_CLIENT_ID",
    "MOUNTLET_PCLOUD_CLIENT_SECRET",
];

fn main() {
    for name in OAUTH_VARIABLES {
        println!("cargo:rerun-if-env-changed={name}");
    }
    if let Some(path) =
        env::var_os("CARGO_MANIFEST_DIR").map(|dir| Path::new(&dir).join("../../.dev.vars"))
    {
        if path.is_file() {
            println!("cargo:rerun-if-changed={}", path.display());
            match read_dev_vars(&path) {
                Ok(values) => embed_local_oauth_clients(&values),
                Err(error) => println!("cargo:warning=Could not read .dev.vars ({error}); local OAuth clients were not embedded"),
            }
        }
    }
    let mut attributes = tauri_build::Attributes::new();
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        embed_windows_manifest();
        attributes = attributes
            .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
    }
    tauri_build::try_build(attributes).expect("tauri-build failed");
}

/// Asks Windows for the newer control library, which Tauri's dialogs need.
///
/// `tauri-build` does this for the app alone. The test program then ends with
/// `STATUS_ENTRYPOINT_NOT_FOUND` before the first test. A linker argument reaches
/// both, and two manifests in one program do not link.
fn embed_windows_manifest() {
    let manifest =
        Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("windows/app-manifest.xml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTUAC:NO");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
}

/// Fill OAuth registrations that are not already exported. CI exports the
/// release values, and those win over the gitignored local file.
fn embed_local_oauth_clients(values: &HashMap<String, String>) {
    for name in OAUTH_VARIABLES {
        if env::var_os(name).is_some_and(|value| !value.is_empty()) {
            continue;
        }
        if let Some(value) = values
            .get(name)
            .filter(|value| !value.is_empty() && !value.contains(['\n', '\r']))
        {
            println!("cargo:rustc-env={name}={value}");
        }
    }
}

fn read_dev_vars(path: &Path) -> Result<HashMap<String, String>, String> {
    let text = fs::read_to_string(path).map_err(|error| error.to_string())?;
    let mut values = HashMap::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, raw_value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        if !OAUTH_VARIABLES.contains(&key) {
            continue;
        }
        values.insert(key.to_string(), unquote(raw_value.trim()));
    }
    Ok(values)
}

fn unquote(value: &str) -> String {
    let bytes = value.as_bytes();
    let quoted = bytes.len() >= 2
        && ((bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\''));
    if !quoted {
        return value.to_string();
    }
    let inner = &value[1..value.len() - 1];
    if bytes[0] == b'\'' {
        return inner.to_string();
    }
    let mut decoded = String::with_capacity(inner.len());
    let mut escaped = false;
    for character in inner.chars() {
        if escaped {
            decoded.push(match character {
                'n' => '\n',
                'r' => '\r',
                't' => '\t',
                other => other,
            });
            escaped = false;
        } else if character == '\\' {
            escaped = true;
        } else {
            decoded.push(character);
        }
    }
    if escaped {
        decoded.push('\\');
    }
    decoded
}
