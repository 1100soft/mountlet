//! Encrypted `.mountlet` files with the whole configuration, for export, import and sync.
//!
//! A bundle is a ZIP file with a manifest and the files. With a password, that ZIP file is
//! encrypted and put into another one, whose manifest says how. The Python version of
//! Mountlet reads and writes the same format, so names and numbers here must not change.
//!
//! A bundle contains credentials. Everything here is written so that only this user can
//! read it.

use crate::app_settings::{app_settings, AppSettings};
use crate::paths::{app_config_path, mountlet_config_dir};
use crate::rclone_config::replace_private_file;
use crate::toml_text::toml_string;
use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Nonce};
use pbkdf2::pbkdf2_hmac;
use rand::{rngs::OsRng, RngCore};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipArchive, ZipWriter};

const FORMAT: &str = "mountlet-config-bundle";
const AAD: &[u8] = b"mountlet-config-bundle-v1";
const ITERATIONS: u32 = 390_000;
const MANIFEST: &str = "manifest.json";
/// The encrypted ZIP file inside the outer one.
const PAYLOAD: &str = "payload.bin";

const RCLONE_CONFIG: &str = "rclone.conf";
const APP_CONFIG: &str = "config.toml";
const MOUNTS_CONFIG: &str = "mounts.toml";
/// Files with the OAuth client of a Google Cloud project, which people keep beside
/// `rclone.conf`.
const SECRETS: &str = "secrets/";

type Files = BTreeMap<String, Vec<u8>>;
type Archive = ZipArchive<Cursor<Vec<u8>>>;

fn mounts_config_path() -> Option<PathBuf> {
    mountlet_config_dir().map(|folder| folder.join(MOUNTS_CONFIG))
}

fn seconds_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// The configuration of this computer, by the names in the bundle.
fn local_files(rclone: &Path) -> Result<Files, String> {
    let mut paths = BTreeMap::from([(RCLONE_CONFIG.to_string(), rclone.to_path_buf())]);
    paths.extend(app_config_path().map(|path| (APP_CONFIG.into(), path)));
    paths.extend(mounts_config_path().map(|path| (MOUNTS_CONFIG.into(), path)));
    let beside = rclone.parent().and_then(|folder| fs::read_dir(folder).ok());
    for entry in beside.into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("client_secret") && name.ends_with(".json") {
            paths.insert(format!("{SECRETS}{name}"), entry.path());
        }
    }
    paths
        .into_iter()
        .filter(|(_, path)| path.is_file())
        .map(|(name, path)| Ok((name, fs::read(path).map_err(|error| error.to_string())?)))
        .collect()
}

/// Tells two configurations apart without opening an encrypted bundle.
fn config_hash(files: &Files) -> String {
    let mut digest = Sha256::new();
    for (name, contents) in files {
        digest.update(name.as_bytes());
        digest.update([0]);
        digest.update(contents);
        digest.update([0]);
    }
    hex::encode(digest.finalize())
}

fn manifest(files: &Files, backup: bool) -> Value {
    use std::env::consts::{ARCH, OS};
    let mut value = json!({
        "format": FORMAT,
        "version": 1,
        "files": files.keys().collect::<Vec<_>>(),
        "created_at": seconds_now().to_string(),
        "device": std::env::var("HOSTNAME").unwrap_or_else(|_| "unknown device".into()),
        "system": OS,
        "platform": format!("{OS}-{ARCH}"),
        "config_hash": config_hash(files),
    });
    if backup {
        value["backup"] = json!(true);
    }
    value
}

fn zipped(manifest: &Value, files: &Files) -> Result<Vec<u8>, String> {
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let manifest = serde_json::to_vec_pretty(manifest).map_err(|error| error.to_string())?;
    let files = files
        .iter()
        .map(|(name, contents)| (name.as_str(), contents));
    for (name, contents) in std::iter::once((MANIFEST, &manifest)).chain(files) {
        archive
            .start_file(name, options)
            .map_err(|error| error.to_string())?;
        archive
            .write_all(contents)
            .map_err(|error| error.to_string())?;
    }
    let output = archive.finish().map_err(|error| error.to_string())?;
    Ok(output.into_inner())
}

fn cipher(password: &str, salt: &[u8], iterations: u32) -> Result<Aes256Gcm, String> {
    let mut key = [0u8; 32];
    pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, iterations, &mut key);
    Aes256Gcm::new_from_slice(&key).map_err(|error| error.to_string())
}

fn encrypted(manifest: &Value, files: &Files, password: &str) -> Result<Vec<u8>, String> {
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce);
    let message = Payload {
        msg: &zipped(manifest, files)?,
        aad: AAD,
    };
    let payload = cipher(password, &salt, ITERATIONS)?
        .encrypt(Nonce::from_slice(&nonce), message)
        .map_err(|_| "Could not encrypt config bundle")?;
    let mut outer = json!({
        "format": FORMAT,
        "version": 1,
        "encrypted": true,
        "cipher": "AES-256-GCM",
        "kdf": "PBKDF2-HMAC-SHA256",
        "iterations": ITERATIONS,
        "salt": hex::encode(salt),
        "nonce": hex::encode(nonce),
    });
    // The names of the files stay secret.
    for key in ["created_at", "device", "system", "platform", "config_hash"] {
        outer[key] = manifest[key].clone();
    }
    zipped(&outer, &Files::from([(PAYLOAD.into(), payload)]))
}

/// Without a password, the bundle is not encrypted. Returns the path with its extension.
pub(crate) fn export(
    destination: &Path,
    rclone: &Path,
    password: &str,
    backup: bool,
) -> Result<PathBuf, String> {
    let named = destination
        .extension()
        .is_some_and(|value| value.eq_ignore_ascii_case("mountlet"));
    let destination = if named {
        destination.to_path_buf()
    } else {
        destination.with_extension("mountlet")
    };
    let files = local_files(rclone)?;
    if !files.contains_key(RCLONE_CONFIG) {
        return Err(format!("Config file not found: {}", rclone.display()));
    }
    let manifest = manifest(&files, backup);
    let bundle = if password.is_empty() {
        zipped(&manifest, &files)?
    } else {
        encrypted(&manifest, &files, password)?
    };
    replace_private_file(&destination, &bundle)?;
    Ok(destination)
}

fn read_entry(archive: &mut Archive, name: &str) -> Result<Vec<u8>, String> {
    let mut entry = archive
        .by_name(name)
        .map_err(|_| format!("This bundle does not contain {name}."))?;
    let mut value = Vec::new();
    entry
        .read_to_end(&mut value)
        .map_err(|error| error.to_string())?;
    Ok(value)
}

fn opened(source: &Path, password: &str) -> Result<Archive, String> {
    let bytes = fs::read(source).map_err(|error| error.to_string())?;
    let mut outer = ZipArchive::new(Cursor::new(bytes)).map_err(|error| error.to_string())?;
    let manifest: Value = serde_json::from_slice(&read_entry(&mut outer, MANIFEST)?)
        .map_err(|_| "This bundle has an invalid manifest.")?;
    if manifest["format"] != FORMAT {
        return Err("This is not a Mountlet config bundle.".into());
    }
    if manifest["encrypted"] != true {
        return Ok(outer);
    }
    if password.is_empty() {
        return Err("This bundle is encrypted. Enter its password to import it.".into());
    }
    let bytes = |key: &str| {
        hex::decode(manifest[key].as_str().unwrap_or("")).map_err(|_| "Invalid encryption metadata")
    };
    let (salt, nonce) = (bytes("salt")?, bytes("nonce")?);
    if nonce.len() != 12 {
        return Err("Invalid encryption metadata".into());
    }
    let iterations = manifest["iterations"]
        .as_u64()
        .map_or(ITERATIONS, |value| value as u32);
    let message = Payload {
        msg: &read_entry(&mut outer, PAYLOAD)?,
        aad: AAD,
    };
    let inner = cipher(password, &salt, iterations)?
        .decrypt(Nonce::from_slice(&nonce), message)
        .map_err(|_| "The bundle password is incorrect.")?;
    ZipArchive::new(Cursor::new(inner)).map_err(|error| error.to_string())
}

/// The imported `config.toml`, but with the settings that depend on this computer: its
/// folder, its file manager, and whether it starts Mountlet at login.
fn merged_app_config(incoming: &[u8], local: &AppSettings) -> Vec<u8> {
    let text = String::from_utf8_lossy(incoming);
    let mut section = "";
    let mut lines = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            section = name;
        }
        let key = line.split_once('=').map_or("", |(key, _)| key.trim());
        let value = match (section, key) {
            ("app", "mount_base") => Some(toml_string(&local.mount_base)),
            ("app", "start_at_login") => Some(local.start_at_login.to_string()),
            ("tray", "file_manager") => Some(toml_string(&local.file_manager)),
            ("tray", "open_folder_behavior") => Some(toml_string(&local.open_folder_behavior)),
            ("tray", "focus_file_manager") => Some(local.focus_file_manager.to_string()),
            _ => None,
        };
        lines.push(value.map_or_else(|| raw.to_string(), |value| format!("{key} = {value}")));
    }
    lines.join("\n").into_bytes()
}

/// Replaces the configuration. Returns the path of a backup of the old one, or `None` if
/// there was none.
pub(crate) fn import(
    source: &Path,
    rclone: &Path,
    password: &str,
) -> Result<Option<PathBuf>, String> {
    let mut archive = opened(source, password)?;
    let backup = if rclone.is_file() {
        let folder = mountlet_config_dir().ok_or("Mountlet config directory unavailable")?;
        let name = format!("backups/mountlet-config-backup-{}", seconds_now());
        Some(export(&folder.join(name), rclone, "", true)?)
    } else {
        None
    };
    // Read everything first, so that a damaged bundle changes nothing.
    let mut files = vec![(
        rclone.to_path_buf(),
        read_entry(&mut archive, RCLONE_CONFIG)?,
    )];
    let names: Vec<String> = archive.file_names().map(str::to_string).collect();
    for name in names {
        let path = match name.as_str() {
            APP_CONFIG => app_config_path(),
            MOUNTS_CONFIG => mounts_config_path(),
            // Only the last part, so that no name leads out of the folder.
            _ if name.starts_with(SECRETS) && !name.ends_with('/') => rclone
                .parent()
                .zip(Path::new(&name).file_name())
                .map(|(folder, file)| folder.join(file)),
            _ => None,
        };
        let Some(path) = path else { continue };
        let mut contents = read_entry(&mut archive, &name)?;
        if name == APP_CONFIG {
            contents = merged_app_config(&contents, &app_settings());
        }
        files.push((path, contents));
    }
    for (path, contents) in files {
        replace_private_file(&path, &contents)?;
    }
    Ok(backup)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let path =
            std::env::temp_dir().join(format!("mountlet-bundle-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn encrypted_bundle_opens_only_with_its_password() {
        let folder = folder("password");
        let config = folder.join("rclone.conf");
        fs::write(&config, "[test]\ntype = drive\n").unwrap();
        let bundle = export(&folder.join("config"), &config, "correct horse", false).unwrap();
        assert_eq!(bundle, folder.join("config.mountlet"));
        let mut archive = opened(&bundle, "correct horse").unwrap();
        assert_eq!(
            read_entry(&mut archive, RCLONE_CONFIG).unwrap(),
            b"[test]\ntype = drive\n"
        );
        assert!(opened(&bundle, "wrong password").is_err());
        assert!(opened(&bundle, "").is_err());
        fs::remove_dir_all(folder).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn credentials_stay_unreadable_for_other_users() {
        use std::os::unix::fs::PermissionsExt;
        let folder = folder("private");
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let config = folder.join("old/rclone.conf");
        replace_private_file(&config, b"[test]\ntoken = x\n").unwrap();
        fs::write(folder.join("old/client_secret_1.json"), "{}").unwrap();
        let bundle = export(&folder.join("config"), &config, "", false).unwrap();
        assert_eq!(mode(&bundle), 0o600);

        // Without a configuration, there is no backup, and `config.toml` is not touched.
        let mut archive = opened(&bundle, "").unwrap();
        let only = Files::from([
            (
                RCLONE_CONFIG.to_string(),
                read_entry(&mut archive, RCLONE_CONFIG).unwrap(),
            ),
            ("secrets/../../client_secret_1.json".into(), b"{}".to_vec()),
        ]);
        let bundle = folder.join("only.mountlet");
        fs::write(&bundle, zipped(&manifest(&only, false), &only).unwrap()).unwrap();
        let new = folder.join("new/rclone.conf");
        assert_eq!(import(&bundle, &new, "").unwrap(), None);
        assert_eq!(fs::read(&new).unwrap(), b"[test]\ntoken = x\n");
        assert_eq!(mode(&new), 0o600);
        assert_eq!(mode(&folder.join("new/client_secret_1.json")), 0o600);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn import_keeps_what_belongs_to_this_computer() {
        let mut local = app_settings();
        local.mount_base = "/home/me/Cloud".into();
        local.file_manager = "nemo".into();
        let merged = merged_app_config(
            b"# note\n[app]\nmount_base = \"/Users/x\"\ntheme = \"dark\"\n[tray]\nfile_manager = \"finder\"\n[other]\nfile_manager = \"kept\"",
            &local,
        );
        assert_eq!(
            String::from_utf8(merged).unwrap(),
            "# note\n[app]\nmount_base = \"/home/me/Cloud\"\ntheme = \"dark\"\n[tray]\nfile_manager = \"nemo\"\n[other]\nfile_manager = \"kept\""
        );
    }
}
