//! Notices from the Mountlet server: fetching, history, seen and deleted.

use crate::build_info::{build_id, BUILD_CHANNEL};
use crate::json_file::{read_json, write_json};
use crate::paths::mountlet_state_dir;
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::env;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NoticeView {
    pub(crate) key: String,
    pub(crate) title: String,
    pub(crate) message: String,
    pub(crate) level: String,
    pub(crate) url: String,
    pub(crate) seen: bool,
    pub(crate) deletable: bool,
    pub(crate) received_at: i64,
    pub(crate) updated_at: String,
    pub(crate) critical: bool,
    pub(crate) archived: bool,
}

/// Asks the server, and returns the notices that the person has not seen.
#[tauri::command]
pub(crate) async fn poll_notifications() -> Result<Vec<NoticeView>, String> {
    tauri::async_runtime::spawn_blocking(fetch_and_remember_notices)
        .await
        .map_err(|error| error.to_string())?
}

fn fetch_and_remember_notices() -> Result<Vec<NoticeView>, String> {
    let response = fetch_notices()?;
    let (path, mut state) = load_notice_state()?;
    let fetched = remember_notices(&response, group(&mut state, "history")?, now());
    write_json(&path, &state)?;
    let mut notices = notification_history()?;
    notices.retain(|notice| fetched.contains(&notice.key) && !notice.seen);
    Ok(notices)
}

fn fetch_notices() -> Result<Value, String> {
    let endpoint = env::var("MOUNTLET_NOTICE_API_URL")
        .unwrap_or_else(|_| "https://mountlet.app/api/notices".into());
    let version = env!("CARGO_PKG_VERSION");
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|error| error.to_string())?
        .get(endpoint.trim_end_matches('/'))
        .query(&[
            ("appVersion", version),
            ("buildChannel", BUILD_CHANNEL),
            ("buildId", &build_id()),
        ])
        .header("Accept", "application/json")
        .header("User-Agent", format!("Mountlet/{version}"))
        .send()
        .map_err(|error| format!("Could not reach the notice server: {error}"))?
        .error_for_status()
        .map_err(|error| error.to_string())?
        .json()
        .map_err(|_| "The notice server returned invalid data.".to_string())
}

/// Puts the notices that apply now into the history and returns their keys.
///
/// A key is `<id>:<version>`. A new version replaces the old one and counts as
/// unseen, but keeps the time when the person first got the notice.
fn remember_notices(response: &Value, history: &mut Map<String, Value>, now: u64) -> Vec<String> {
    let mut keys = Vec::new();
    for raw in response["notices"].as_array().into_iter().flatten() {
        let text = |name: &str| raw[name].as_str().unwrap_or_default().trim();
        let id = text("id");
        if id.is_empty() || text("title").is_empty() || text("message").is_empty() {
            continue;
        }
        let archived = raw["archived"].as_bool().unwrap_or(false)
            || text("status").eq_ignore_ascii_case("archived");
        let time =
            |name: &str, old_name: &str| notice_time(raw.get(name).or_else(|| raw.get(old_name)));
        let early = time("startsAt", "starts_at").is_some_and(|start| (now as f64) < start);
        let late = time("endsAt", "ends_at").is_some_and(|end| now as f64 > end);
        if !archived && (early || late) {
            continue;
        }
        let version = notice_text(raw.get("version"), "1");
        let key = format!("{id}:{version}");
        let received = history
            .values()
            .find(|notice| notice["id"] == id)
            .and_then(|notice| notice["receivedAt"].as_i64())
            .unwrap_or(now as i64);
        history.retain(|_, notice| notice["id"] != id);
        let level = raw["level"]
            .as_str()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let kind = raw["type"].as_str().unwrap_or("general");
        let mut notice = raw.clone();
        notice["level"] = match level.as_str() {
            "important" | "critical" => json!(level),
            _ => json!("info"),
        };
        notice["type"] = json!(kind.to_ascii_lowercase());
        notice["version"] = json!(version);
        notice["archived"] = json!(archived);
        notice["receivedAt"] = json!(received);
        history.insert(key.clone(), notice);
        keys.push(key);
    }
    keys
}

/// Seconds since 1970. The server sends a number, the number as text, or a date.
fn notice_time(value: Option<&Value>) -> Option<f64> {
    let value = value?;
    if let Some(number) = value.as_f64() {
        return Some(number);
    }
    let text = value.as_str()?.trim();
    text.parse::<f64>().ok().or_else(|| {
        time::OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339)
            .ok()
            .map(|value| value.unix_timestamp() as f64)
    })
}

fn notice_text(value: Option<&Value>, fallback: &str) -> String {
    match value {
        Some(Value::String(value)) => value.trim().to_string(),
        Some(Value::Number(value)) => value.to_string(),
        Some(Value::Bool(value)) => value.to_string(),
        _ => fallback.to_string(),
    }
}

/// All notices that are not deleted, the newest first.
#[tauri::command]
pub(crate) fn notification_history() -> Result<Vec<NoticeView>, String> {
    let (_, state) = load_notice_state()?;
    let mut notices = state["history"]
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, _)| state["deleted"].get(key).is_none())
        .filter_map(|(key, raw)| {
            let text = |name: &str| raw[name].as_str().unwrap_or_default().to_string();
            let archived = raw["archived"].as_bool().unwrap_or(false);
            let level = raw["level"].as_str().unwrap_or("info");
            // Notices about the price count as critical.
            let critical = level == "critical" || raw["type"] == "price";
            Some(NoticeView {
                key: key.clone(),
                title: raw["title"].as_str()?.into(),
                message: raw["message"].as_str()?.into(),
                level: level.into(),
                url: text("url"),
                seen: archived || state["seen"].get(key).is_some(),
                deletable: !critical,
                received_at: raw["receivedAt"].as_i64().unwrap_or(0),
                updated_at: if raw.get("updatedAt").is_some() {
                    text("updatedAt")
                } else {
                    text("updated_at")
                },
                critical,
                archived,
            })
        })
        .collect::<Vec<_>>();
    notices.sort_by_key(|notice| std::cmp::Reverse(notice.received_at));
    Ok(notices)
}

#[tauri::command]
pub(crate) fn mark_notification_seen(key: String) -> Result<(), String> {
    mark_notifications_seen(vec![key])
}

#[tauri::command]
pub(crate) fn mark_notifications_seen(keys: Vec<String>) -> Result<(), String> {
    let (path, mut state) = load_notice_state()?;
    let seen = group(&mut state, "seen")?;
    let now = now();
    seen.extend(keys.into_iter().map(|key| (key, json!(now))));
    write_json(&path, &state)
}

/// False if the notice does not exist or must stay.
#[tauri::command]
pub(crate) fn delete_notification(key: String) -> Result<bool, String> {
    if !notification_history()?
        .iter()
        .any(|notice| notice.key == key && notice.deletable)
    {
        return Ok(false);
    }
    let (path, mut state) = load_notice_state()?;
    group(&mut state, "seen")?.remove(&key);
    group(&mut state, "deleted")?.insert(key, json!(now()));
    write_json(&path, &state)?;
    Ok(true)
}

/// The file and its contents: `seen` and `deleted` hold times by notice key,
/// `history` the notices. All three groups are always present.
fn load_notice_state() -> Result<(PathBuf, Value), String> {
    let path = mountlet_state_dir()
        .ok_or("Mountlet state directory is unavailable")?
        .join(format!("notices-{BUILD_CHANNEL}.json"));
    let mut groups = match read_json(Some(path.clone())) {
        Some(Value::Object(groups)) => groups,
        _ => Map::new(),
    };
    const GROUPS: [&str; 3] = ["seen", "deleted", "history"];
    if !GROUPS.iter().any(|group| groups.contains_key(*group)) {
        // An older version stored only what is now `seen`.
        groups = Map::from_iter([("seen".to_string(), Value::Object(groups))]);
    }
    for group in GROUPS {
        if !groups.get(group).is_some_and(Value::is_object) {
            groups.insert(group.into(), json!({}));
        }
    }
    Ok((path, Value::Object(groups)))
}

fn group<'a>(state: &'a mut Value, name: &str) -> Result<&'a mut Map<String, Value>, String> {
    state[name]
        .as_object_mut()
        .ok_or_else(|| "Invalid notice state".into())
}

/// Seconds since 1970.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notice_times_accept_server_numbers_and_rfc3339_strings() {
        assert_eq!(
            notice_time(Some(&serde_json::json!(1_800_000_000.5))),
            Some(1_800_000_000.5)
        );
        assert_eq!(
            notice_time(Some(&serde_json::json!("1970-01-01T00:00:10Z"))),
            Some(10.0)
        );
        assert_eq!(notice_time(Some(&serde_json::json!(null))), None);
    }

    #[test]
    fn a_new_version_replaces_a_notice_and_keeps_its_first_time() {
        let mut history = Map::new();
        let notice = |version: u64| {
            json!({"notices": [
                {"id": "sale", "title": "T", "message": "M", "version": version, "level": "Critical"},
                {"id": "later", "title": "T", "message": "M", "startsAt": 1_000},
                {"id": "over", "title": "T", "message": "M", "ends_at": "99"},
                {"id": "old", "title": "T", "message": "M", "endsAt": 1, "status": "Archived"},
                {"id": "empty", "title": " ", "message": "M"},
            ]})
        };
        let first = remember_notices(&notice(1), &mut history, 100);
        assert_eq!(first, ["sale:1", "old:1"]);
        remember_notices(&notice(2), &mut history, 200);
        assert_eq!(history.keys().collect::<Vec<_>>(), ["old:1", "sale:2"]);
        assert_eq!(history["sale:2"]["receivedAt"], 100);
        assert_eq!(history["sale:2"]["level"], "critical");
        assert_eq!(history["old:1"]["archived"], true);
    }
}
