//! The runtime log, crash detection, and problem reports.

use crate::app_state::AppState;
use crate::build_info::{build_id, build_revision, BUILD_CHANNEL};
use crate::json_file::{read_json, write_json};
use crate::paths::{mountlet_config_dir, mountlet_state_dir};
use crate::redaction::redact_sensitive_text;
use crate::{platform, work_area};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::env;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

// Lines in the runtime log. Crash detection searches for them.
const RUNTIME_SESSION_MARKER: &str = "Mountlet Rust runtime started";
const PANIC_MARKER: &str = "Unhandled Rust panic";
const SHUTDOWN_MARKER: &str = "Mountlet shutdown cleanly";

/// Characters of each log in a report.
const LOG_LIMIT: usize = 18_000;

fn runtime_log_path() -> Result<PathBuf, String> {
    Ok(mountlet_state_dir()
        .ok_or("Mountlet state directory is unavailable")?
        .join("tauri-runtime.log"))
}

/// Only the running instance may call this. A second launch that ends at once must
/// not start a session in its log.
pub(crate) fn begin_runtime_log_session() {
    append_runtime_log(&format!(
        "{RUNTIME_SESSION_MARKER}: Mountlet {} at {}",
        env!("CARGO_PKG_VERSION"),
        now()
    ));
}

/// Errors are ignored: Mountlet must start and stop without a log too.
fn append_runtime_log(text: &str) {
    let Ok(path) = runtime_log_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(mut file) = fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "\n{text}\n");
    }
}

/// Seconds since 1970.
fn now() -> u64 {
    SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(crate) fn install_panic_log() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        append_runtime_log(&format!("{PANIC_MARKER}\n{info}"));
        previous(info);
    }));
}

pub(crate) fn mark_clean_shutdown() {
    append_runtime_log(SHUTDOWN_MARKER);
}

fn current_runtime_session(text: &str) -> &str {
    text.rfind(RUNTIME_SESSION_MARKER)
        .map(|start| &text[start..])
        .unwrap_or("")
}

fn previous_runtime_session(text: &str) -> &str {
    let current_start = text.rfind(RUNTIME_SESSION_MARKER).unwrap_or(text.len());
    let previous = &text[..current_start];
    previous
        .rfind(RUNTIME_SESSION_MARKER)
        .map(|start| &previous[start..])
        .unwrap_or("")
}

/// The panic that ended the previous session, or an empty text. A panic in a
/// background thread does not count if Mountlet was closed normally afterwards.
#[tauri::command]
pub(crate) fn unreported_crash() -> Result<String, String> {
    let text = fs::read_to_string(runtime_log_path()?).unwrap_or_default();
    let crash = fatal_panic(previous_runtime_session(&text));
    let reported = read_json(last_report_path().ok());
    let known = reported.is_some_and(|value| value["fingerprint"] == crash_fingerprint(&crash));
    Ok(if known { String::new() } else { crash })
}

fn fatal_panic(session: &str) -> String {
    let Some(panic) = session.rfind(PANIC_MARKER) else {
        return String::new();
    };
    if session
        .rfind(SHUTDOWN_MARKER)
        .is_some_and(|shutdown| shutdown > panic)
    {
        return String::new();
    }
    last_characters(&session[panic..], LOG_LIMIT)
}

fn last_characters(text: &str, count: usize) -> String {
    let skipped = text.chars().count().saturating_sub(count);
    text.chars().skip(skipped).collect()
}

fn last_report_path() -> Result<PathBuf, String> {
    Ok(mountlet_state_dir()
        .ok_or("Mountlet state directory is unavailable")?
        .join("last-crash-report.json"))
}

/// The person sent or dismissed the report, so do not offer it again.
#[tauri::command]
pub(crate) fn mark_crash_reported(crash: String) -> Result<(), String> {
    if crash.is_empty() {
        return Ok(());
    }
    write_json(
        &last_report_path()?,
        &json!({"fingerprint": crash_fingerprint(&crash), "reportedAt": now()}),
    )
}

fn crash_fingerprint(text: &str) -> String {
    let normalized = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    hex::encode(Sha256::digest(normalized.as_bytes()))
}

/// Sends the report and returns the address of the issue, if the server gives one.
#[tauri::command]
pub(crate) async fn submit_bug_report(
    kind: String,
    message: String,
    contact: String,
    include_logs: bool,
    crash: String,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    let diagnostics = app_diagnostics(window, state.clone());
    let rclone = if include_logs {
        rclone_output(state)
    } else {
        String::new()
    };
    tauri::async_runtime::spawn_blocking(move || {
        let payload = bug_report_payload(
            &kind,
            &message,
            &contact,
            include_logs,
            &crash,
            &diagnostics,
            &rclone,
        );
        let url = send_report(&payload)?;
        if kind == "crash" {
            mark_crash_reported(crash)?;
        }
        Ok(url)
    })
    .await
    .map_err(|error| error.to_string())?
}

fn send_report(payload: &Value) -> Result<String, String> {
    let endpoint = env::var("MOUNTLET_REPORT_API_URL")
        .unwrap_or_else(|_| "https://mountlet.app/api/report".into());
    let version = env!("CARGO_PKG_VERSION");
    let response = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|error| error.to_string())?
        .post(endpoint)
        .header(
            "User-Agent",
            format!("Mountlet/{version} (+https://mountlet.app)"),
        )
        .json(payload)
        .send()
        .map_err(|error| format!("Could not reach report server: {error}"))?;
    let status = response.status();
    let reply: Value = response
        .json()
        .map_err(|_| "Report server returned an invalid response.")?;
    if !status.is_success() || reply["ok"] != true {
        let error = reply["error"]
            .as_str()
            .unwrap_or("Report was not accepted.");
        return Err(error.into());
    }
    let url = reply.get("issueUrl").or_else(|| reply.get("url"));
    Ok(url.and_then(Value::as_str).unwrap_or_default().into())
}

#[tauri::command]
pub(crate) fn bug_report_preview(
    kind: String,
    message: String,
    contact: String,
    include_logs: bool,
    crash: String,
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    serde_json::to_string_pretty(&bug_report_payload(
        &kind,
        &message,
        &contact,
        include_logs,
        &crash,
        &app_diagnostics(window, state.clone()),
        &rclone_output(state),
    ))
    .map_err(|error| error.to_string())
}

/// What a report contains. The page shows exactly this before it is sent.
fn bug_report_payload(
    kind: &str,
    message: &str,
    contact: &str,
    include_logs: bool,
    crash: &str,
    diagnostics: &str,
    rclone: &str,
) -> Value {
    let logs = if include_logs {
        let runtime = if crash.is_empty() {
            let log = runtime_log_path()
                .and_then(|path| fs::read_to_string(path).map_err(|error| error.to_string()));
            let session = current_runtime_session(log.as_deref().unwrap_or_default());
            format!("{diagnostics}\nCurrent runtime session:\n{session}")
        } else {
            crash.into()
        };
        let part = |text: &str| redact_sensitive_text(&last_characters(text, LOG_LIMIT));
        json!({"runtime": part(&runtime), "rclone": part(rclone)})
    } else {
        json!({})
    };
    let first = |text: &str, count: usize| text.chars().take(count).collect::<String>();
    json!({
        "kind": if kind == "crash" { "crash" } else { "bug" },
        "message": first(&redact_sensitive_text(message.trim()), 8000),
        "contact": first(contact.trim(), 240),
        "metadata": {
            "appVersion": env!("CARGO_PKG_VERSION"),
            "buildChannel": BUILD_CHANNEL,
            "buildId": build_id(),
            "platform": format!("{} {}", env::consts::OS, env::consts::ARCH),
            "rust": true,
            "node": env::var("HOSTNAME").unwrap_or_default(),
            "frozen": true,
        },
        "logs": logs,
    })
}

pub(crate) fn app_diagnostics(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, AppState>,
) -> String {
    let rclone_version = state
        .rclone
        .as_ref()
        .map(|binary| format!("configured ({binary})"))
        .unwrap_or_else(|| "unavailable".into());
    let remote_count = state
        .remotes
        .read()
        .map(|remotes| remotes.len())
        .unwrap_or(0);
    let work_area = window
        .current_monitor()
        .ok()
        .flatten()
        .map(|monitor| {
            let position = monitor.position();
            let size = monitor.size();
            let area = work_area::resolve(work_area::WorkArea {
                x: position.x as f64,
                y: position.y as f64,
                width: size.width as f64,
                height: size.height as f64,
            });
            format!("{},{} {}x{}", area.x, area.y, area.width, area.height)
        })
        .unwrap_or_else(|| "unknown".into());
    format!(
        "Mountlet {} (Tauri)\nPlatform: {} {}\nRust target: {}\nrclone: {}\n{}\nRemotes: {}\nConfig: {}\nMountlet config: {}\nWork area: {}\n",
        env!("CARGO_PKG_VERSION"), env::consts::OS, env::consts::ARCH, env::consts::FAMILY,
        rclone_version, platform::mount_driver_about_line(), remote_count,
        state.rclone_config.as_ref().map(|path| path.display().to_string()).unwrap_or_else(|| "unavailable".into()),
        mountlet_config_dir().map(|path| path.display().to_string()).unwrap_or_else(|| "unavailable".into()), work_area,
    )
}

#[tauri::command]
pub(crate) async fn app_version() -> String {
    if BUILD_CHANNEL == "production" && build_revision() == "local" {
        env!("CARGO_PKG_VERSION").into()
    } else {
        format!(
            "{} ({BUILD_CHANNEL} {})",
            env!("CARGO_PKG_VERSION"),
            build_revision()
        )
    }
}

#[tauri::command]
pub(crate) fn rclone_output(state: tauri::State<'_, AppState>) -> String {
    state
        .rclone_log
        .lock()
        .map(|log| log.iter().cloned().collect::<Vec<_>>().join("\n"))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_reports_only_the_current_rust_session() {
        let log = "old Qt warning\nMountlet Rust runtime started: Mountlet 0.7.0 at 1\nfirst session\nMountlet shutdown cleanly\nMountlet Rust runtime started: Mountlet 0.7.0 at 2\ncurrent session\n";
        assert_eq!(
            current_runtime_session(log),
            "Mountlet Rust runtime started: Mountlet 0.7.0 at 2\ncurrent session\n"
        );
        assert_eq!(
            previous_runtime_session(log),
            "Mountlet Rust runtime started: Mountlet 0.7.0 at 1\nfirst session\nMountlet shutdown cleanly\n"
        );
        assert!(!current_runtime_session(log).contains("Qt warning"));
    }

    #[test]
    fn only_a_panic_that_ended_the_session_is_a_crash() {
        let panic = "Unhandled Rust panic\nat main\n";
        assert_eq!(fatal_panic("started\n"), "");
        assert_eq!(fatal_panic(&format!("started\n{panic}")), panic);
        assert_eq!(
            fatal_panic(&format!("{panic}Mountlet shutdown cleanly\n")),
            ""
        );
        let last = format!("Mountlet shutdown cleanly\n{panic}");
        assert_eq!(fatal_panic(&last), panic);
        assert_eq!(last_characters("aäö", 2), "äö");
    }
}
