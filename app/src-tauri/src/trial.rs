//! The clock of the free trial.
//!
//! The record is signed for this computer and has copies in several folders. The oldest one
//! counts, so deleting or replacing some of them never starts a new trial. The Python version
//! of Mountlet uses the same files.

use crate::license_files::{config_file, old_state_file, state_file, write_copy};
use crate::machine::machine_hint;
use crate::paths::home_relative;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use hmac::{Hmac, Mac};
use rand::{rngs::OsRng, RngCore};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::cmp::Reverse;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const TRIAL_SALT: &[u8] = b"mountlet trial state v1";
const DAY: f64 = 24.0 * 60.0 * 60.0;
const TRIAL_SECONDS: f64 = 7.0 * DAY;

/// Times are in seconds since 1970.
pub(crate) struct Trial {
    /// Random, made with the trial.
    pub(crate) install_id: String,
    pub(crate) ends_at: f64,
    pub(crate) remaining_seconds: f64,
    /// The app was used at a later time than the clock shows now.
    pub(crate) clock_went_back: bool,
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
}

/// Reads the trial, or starts it, and renews all copies.
pub(crate) fn current_trial() -> Trial {
    let current = now();
    let record = load_record(&machine_hint(), current);
    let last_seen = record["last_seen_at"].as_f64().unwrap_or(0.0);
    let ends_at = record["started_at"].as_f64().unwrap_or(current) + TRIAL_SECONDS;
    Trial {
        install_id: record["install_id"].as_str().unwrap_or("").into(),
        ends_at,
        remaining_seconds: (ends_at - now()).max(0.0),
        clock_went_back: now() + DAY < last_seen,
    }
}

pub(crate) fn trial_paths() -> Vec<PathBuf> {
    let mut paths = vec![
        state_file("trial.dat"),
        config_file(".license-trial"),
        old_state_file("trial.dat"),
        home_relative(&[".mountlet-license-trial"]),
    ];
    #[cfg(target_os = "windows")]
    {
        let below = |variable: &str, path: &str| {
            std::env::var_os(variable).map(|folder| PathBuf::from(folder).join(path))
        };
        paths.extend([
            below("LOCALAPPDATA", "Mountlet/.license-trial"),
            below("LOCALAPPDATA", "Mountlet/State/license/trial.dat"),
            below("LOCALAPPDATA", "Mountlet/Cache/.license-trial"),
            below("LOCALAPPDATA", "Microsoft/MountletTrial.dat"),
            below("APPDATA", "Microsoft/MountletTrial.dat"),
        ]);
    }
    #[cfg(target_os = "macos")]
    paths.extend([
        home_relative(&["Library/Caches/Mountlet/.license-trial"]),
        home_relative(&["Library/Preferences/.mountlet-license-trial"]),
        home_relative(&["Library/Application Support/.mountlet-license-trial"]),
    ]);
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    paths.extend([
        home_relative(&[".cache/mountlet/.license-trial"]),
        home_relative(&[".local/state/.mountlet-license-trial"]),
        home_relative(&[".config/.mountlet-license-trial"]),
    ]);
    let mut paths: Vec<PathBuf> = paths.into_iter().flatten().collect();
    paths.sort();
    paths.dedup();
    paths
}

fn load_record(hint: &str, current: f64) -> Value {
    let paths = trial_paths();
    let texts: Vec<String> = paths
        .iter()
        .filter_map(|path| fs::read_to_string(path).ok())
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
        .collect();
    // How many copies have the same contents.
    let mut copies = HashMap::<String, usize>::new();
    for text in &texts {
        *copies.entry(text.clone()).or_default() += 1;
    }
    let valid = texts
        .iter()
        .filter_map(|text| decode(text))
        .filter(|record| {
            record["version"].as_i64() == Some(2) && record["machine_hint"].as_str() == Some(hint)
        })
        .collect();
    let mut record = match oldest(valid, current).or_else(|| recover_moved(&copies, current)) {
        Some(mut record) => {
            let started = record["started_at"].as_f64().unwrap_or(current);
            let last_seen = record["last_seen_at"].as_f64().unwrap_or(current);
            record["started_at"] = json!(earlier_start(started, oldest_creation(&paths, current)));
            record["last_seen_at"] = json!(last_seen.max(current));
            record
        }
        None => {
            let mut random = [0u8; 24];
            OsRng.fill_bytes(&mut random);
            json!({
                "install_id": URL_SAFE_NO_PAD.encode(random),
                "started_at": current,
                "last_seen_at": current,
            })
        }
    };
    record["version"] = json!(2);
    record["machine_hint"] = json!(hint);
    let text = format!("{}\n", encode(&record, hint));
    for path in &paths {
        // Virus scanners, OneDrive or missing permissions can prevent some copies. That must
        // not stop the app.
        write_copy(path, &text);
    }
    record
}

fn signature(payload: &str, hint: &str) -> String {
    let key = Sha256::digest([TRIAL_SALT, hint.as_bytes()].concat());
    let mut mac = Hmac::<Sha256>::new_from_slice(&key).expect("HMAC key");
    mac.update(payload.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

fn encode(record: &Value, hint: &str) -> String {
    let payload = URL_SAFE_NO_PAD.encode(record.to_string());
    let envelope = json!({"signature": signature(&payload, hint), "payload": payload});
    URL_SAFE_NO_PAD.encode(envelope.to_string())
}

/// The record, if its signature belongs to the computer that it names.
fn decode(text: &str) -> Option<Value> {
    let json = |text: &str| -> Option<Value> {
        serde_json::from_slice(&URL_SAFE_NO_PAD.decode(text).ok()?).ok()
    };
    let envelope = json(text)?;
    let payload = envelope["payload"].as_str()?;
    let record = json(payload)?;
    let hint = record["machine_hint"].as_str()?;
    (envelope["signature"].as_str()? == signature(payload, hint)).then_some(record)
}

fn oldest(records: Vec<Value>, current: f64) -> Option<Value> {
    let started = |record: &Value| record["started_at"].as_f64().unwrap_or(current);
    records
        .into_iter()
        .min_by(|left, right| started(left).total_cmp(&started(right)))
}

/// A trial that was signed for another machine hint, which can change with an update of the
/// system or of Mountlet. Two equal copies must exist, and most copies win.
fn recover_moved(copies: &HashMap<String, usize>, current: f64) -> Option<Value> {
    let mut candidates: Vec<_> = copies.iter().filter(|(_, count)| **count >= 2).collect();
    candidates.sort_by_key(|(_, count)| Reverse(**count));
    candidates
        .into_iter()
        .filter_map(|(text, _)| decode(text))
        .find(|record| {
            let hint = record["machine_hint"].as_str().unwrap_or("");
            let started = record["started_at"].as_f64();
            let last_seen = record["last_seen_at"].as_f64();
            matches!(record["version"].as_i64(), Some(1 | 2))
                && hint.len() == 64
                && hint.bytes().all(|value| value.is_ascii_hexdigit())
                && started
                    .zip(last_seen)
                    .is_some_and(|(started, seen)| started <= current + DAY && seen >= started)
        })
}

/// The first Tauri versions replaced the record of the Python version. Windows keeps the time
/// at which a file was created, so the earlier start can be found there.
#[cfg(target_os = "windows")]
fn oldest_creation(paths: &[PathBuf], current: f64) -> Option<f64> {
    const YEAR_2020: f64 = 1_577_836_800.0;
    paths
        .iter()
        .filter_map(|path| fs::metadata(path).ok()?.created().ok())
        .filter_map(|created| created.duration_since(UNIX_EPOCH).ok())
        .map(|created| created.as_secs_f64())
        // Mountlet is not older. Some file systems report such dates for an unknown time.
        .filter(|created| (YEAR_2020..=current + DAY).contains(created))
        .min_by(f64::total_cmp)
}

#[cfg(not(target_os = "windows"))]
fn oldest_creation(_paths: &[PathBuf], _current: f64) -> Option<f64> {
    None
}

/// The creation of a file can only shorten a trial.
fn earlier_start(recorded: f64, created: Option<f64>) -> f64 {
    created.map_or(recorded, |created| recorded.min(created))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trial_migration_keeps_the_oldest_valid_clock() {
        let selected = oldest(
            vec![
                json!({"install_id":"tauri","started_at":200.0,"last_seen_at":210.0}),
                json!({"install_id":"python","started_at":100.0,"last_seen_at":190.0}),
            ],
            300.0,
        )
        .unwrap();
        assert_eq!(selected["install_id"], "python");
        assert_eq!(selected["started_at"], 100.0);
    }

    #[test]
    fn replica_creation_can_only_shorten_a_trial() {
        assert_eq!(earlier_start(200.0, Some(100.0)), 100.0);
        assert_eq!(earlier_start(100.0, Some(200.0)), 100.0);
        assert_eq!(earlier_start(100.0, None), 100.0);
    }

    #[test]
    fn trial_of_another_machine_hint_needs_two_equal_copies() {
        let old_hint = "a".repeat(64);
        let record = json!({
            "version": 2,
            "install_id": "python",
            "machine_hint": old_hint,
            "started_at": 100.0,
            "last_seen_at": 200.0
        });
        let text = encode(&record, &old_hint);
        let copies = |count| HashMap::from([(text.clone(), count)]);
        assert_eq!(recover_moved(&copies(2), 300.0), Some(record.clone()));
        assert_eq!(recover_moved(&copies(1), 300.0), None);
        let forged = encode(&record, &"b".repeat(64));
        assert_eq!(recover_moved(&HashMap::from([(forged, 2)]), 300.0), None);
    }
}
