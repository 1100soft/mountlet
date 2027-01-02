//! Signing in again, and the questions of rclone's setup wizard.
//!
//! OAuth services use [`reauthenticate_remote`], where the person only confirms in
//! the browser. iCloud and new remotes use [`config_wizard_step`]: the page shows
//! one question of rclone at a time and calls it again with the answer.
//!
//! Both can wait for the person for minutes, and both report a [`Failure`].
//! rclone's output can hold tokens, so redact what goes to the log.
//!
//! rclone waits for the browser without an end, and does not notice when the person closes
//! the page or the service shows an error there. So the person can cancel, and a new sign-in
//! ends the one that still waits.

use crate::app_state::{append_rclone_log, AppState};
use crate::child_process::Command;
use crate::folders::list_rclone_folder;
use crate::icloud_accounts::share_icloud_session;
use crate::oauth_clients::is_oauth_provider;
use crate::platform;
use crate::rclone_config::read_rclone_section;
use crate::rclone_messages::Failure;
use crate::rclone_process::{capture_rclone, output_text};
use crate::redaction::redact_sensitive_text;
use crate::remotes::refresh_remote_state;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::process::Output;
use std::time::Duration;
use tauri::Manager;

/// Signs in to an OAuth service again, with the client that the remote uses.
#[tauri::command]
pub(crate) async fn reauthenticate_remote(
    remote_id: String,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), Failure> {
    state.require_remote(&remote_id)?;
    let (rclone, config) = state.rclone_command()?;
    append_rclone_log(&state, format!("$ rclone config reconnect {remote_id}:"));
    tauri::async_runtime::spawn_blocking(move || {
        let raw = read_rclone_section(&config, &remote_id)?;
        let provider = raw.get("type").map(String::as_str).unwrap_or_default();
        if !is_oauth_provider(provider) {
            return Err(
                "This service doesn't use browser sign-in. Change it from its settings instead."
                    .into(),
            );
        }
        require_mountlet_client(&raw)?;
        end_waiting_sign_in(&app.state::<AppState>());
        let mut command = Command::new(&rclone);
        command.args(["--config"]).arg(&config).args([
            "config",
            "reconnect",
            &format!("{remote_id}:"),
            "--auto-confirm",
        ]);
        let output = capture_rclone(command, Some(app))?;
        if output.status.success() {
            return Ok(());
        }
        Err(Failure::from_rclone(output_text(&output)))
    })
    .await
    .map_err(|error| error.to_string())?
    .inspect_err(|failure: &Failure| append_rclone_log(&state, failure.log_text()))
}

/// A remote can be set to a Mountlet client that this build does not have, for
/// example after a change from an official build to a local one.
fn require_mountlet_client(remote: &HashMap<String, String>) -> Result<(), String> {
    let uses_mountlet = remote
        .get("mountlet_oauth_client")
        .is_some_and(|source| source == "mountlet");
    if uses_mountlet
        && remote
            .get("client_id")
            .is_none_or(|id| id.trim().is_empty())
    {
        return Err("This build has no Mountlet client for this service. Choose an available client in settings.".into());
    }
    Ok(())
}

/// The answer to the last question. `state` and `result` are empty at the start.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConfigWizardRequest {
    /// Whether the browser runs on this computer. Absent: as stored in the remote.
    #[serde(default)]
    pub(crate) config_is_local: Option<bool>,
    pub(crate) remote_id: String,
    pub(crate) state: String,
    pub(crate) result: String,
}

/// rclone's next question.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ConfigWizardStep {
    /// Send this back with the answer. Empty when the setup is complete.
    pub(crate) state: String,
    /// rclone's description of the option, with its own field names.
    pub(crate) option: serde_json::Value,
    pub(crate) error: Option<Failure>,
    pub(crate) result: String,
}

impl ConfigWizardStep {
    fn is_complete(&self) -> bool {
        self.state.is_empty() && self.error.is_none()
    }
}

/// Answers the last question and returns the next one.
#[tauri::command]
pub(crate) async fn config_wizard_step(
    request: ConfigWizardRequest,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<ConfigWizardStep, Failure> {
    state.require_remote(&request.remote_id)?;
    let (rclone, config) = state.rclone_command()?;
    let step = tauri::async_runtime::spawn_blocking(move || {
        let id = request.remote_id.clone();
        let is_icloud = read_rclone_section(&config, &id)?
            .get("type")
            .is_some_and(|provider| provider == "iclouddrive");
        let output = config_wizard_output(&rclone, &config, request, Some(app))?;
        if !output.status.success() {
            return Err(Failure::from_rclone(output_text(&output)));
        }
        let step = parse_wizard_step(&String::from_utf8_lossy(&output.stdout))?;
        if is_icloud && step.is_complete() {
            // Apple accepting a verification code does not guarantee access to
            // the cloud service. Check before copying the session or dismissing
            // the sign-in prompt.
            list_rclone_folder(&rclone, &config, &id, "iclouddrive", "")
                .map_err(Failure::after_icloud_verification)?;
            share_icloud_session(&config, &id, true)?;
        }
        Ok(step)
    })
    .await
    .map_err(|error| error.to_string())?;
    if let Some(failure) = step.as_ref().map_or_else(Some, |step| step.error.as_ref()) {
        // Output that is not a wizard step can repeat the settings with a token.
        append_rclone_log(&state, redact_sensitive_text(failure.log_text()));
    }
    let step = step?;
    if step.is_complete() {
        refresh_remote_state(&state)?;
    }
    Ok(step)
}

/// Runs the wizard up to the next question that needs the person, and answers the
/// questions about the OAuth client from the stored remote.
fn config_wizard_output(
    rclone: &str,
    config: &Path,
    request: ConfigWizardRequest,
    app: Option<tauri::AppHandle>,
) -> Result<Output, Failure> {
    let ConfigWizardRequest {
        remote_id,
        state: mut wizard_state,
        mut result,
        config_is_local,
    } = request;
    let raw = read_rclone_section(config, &remote_id)?;
    let provider = raw.get("type").map(String::as_str).unwrap_or_default();
    let local = config_is_local.unwrap_or_else(|| {
        raw.get("mountlet_oauth_local")
            .is_none_or(|value| value != "false")
    });
    if is_oauth_provider(provider) {
        require_mountlet_client(&raw)?;
        if let Some(app) = app.as_ref().filter(|_| local) {
            end_waiting_sign_in(&app.state::<AppState>());
        }
    }
    // rclone asks one question per call. The limit only stops an endless loop.
    for _ in 0..16 {
        let answer = (!wizard_state.is_empty()).then_some((&*wizard_state, &*result));
        let command = wizard_command(rclone, config, &remote_id, answer, local);
        let output = capture_rclone(command, app.clone())?;
        if !output.status.success() || !is_oauth_provider(provider) {
            return Ok(output);
        }
        let step = parse_wizard_step(&String::from_utf8_lossy(&output.stdout))?;
        if step.state.is_empty() {
            return Ok(output);
        }
        match automatic_oauth_answer(&raw, &step)? {
            Some(answer) => {
                wizard_state = step.state;
                result = answer;
            }
            None => return Ok(output),
        }
    }
    Err("OAuth setup did not advance. Review the selected client in settings.".into())
}

/// `answer` is rclone's state and the answer to its question. It can be a password or a
/// token. Other users of the computer can read the arguments of a program, but not its
/// environment, where rclone looks for its flags too.
fn wizard_command(
    rclone: &str,
    config: &Path,
    remote_id: &str,
    answer: Option<(&str, &str)>,
    local: bool,
) -> std::process::Command {
    let mut command = Command::new(rclone);
    command.args(["--config"]).arg(config).args([
        "config",
        "update",
        remote_id,
        "--non-interactive",
    ]);
    if let Some((state, result)) = answer {
        command
            .arg("--continue")
            .env("RCLONE_STATE", state)
            .env("RCLONE_RESULT", result);
    }
    command.args(["config_is_local", if local { "true" } else { "false" }]);
    command
}

/// `None` if only the person can answer.
fn automatic_oauth_answer(
    raw: &HashMap<String, String>,
    step: &ConfigWizardStep,
) -> Result<Option<String>, String> {
    let name = step.option["Name"].as_str().unwrap_or_default();
    if matches!(name, "config_shared_client_id" | "config_refresh_token") {
        return Ok(Some("true".into()));
    }
    let key = match name {
        "client_id" | "config_client_id" => "client_id",
        "client_secret" | "config_client_secret" => "client_secret",
        _ => return Ok(None),
    };
    let value = raw.get(key).cloned().unwrap_or_default();
    if value.is_empty() && step.option["Required"].as_bool() == Some(true) {
        return Err("The selected client is unavailable. Choose Mountlet or configure a client in settings.".into());
    }
    Ok(Some(value))
}

/// Finds the JSON object in rclone's output, which can have notices around it.
/// Empty output means that the setup is complete.
fn parse_wizard_step(output: &str) -> Result<ConfigWizardStep, Failure> {
    if output.trim().is_empty() {
        return Ok(ConfigWizardStep {
            state: String::new(),
            option: serde_json::json!({}),
            error: None,
            result: String::new(),
        });
    }
    for (offset, character) in output.char_indices() {
        if character != '{' {
            continue;
        }
        let mut values =
            serde_json::Deserializer::from_str(&output[offset..]).into_iter::<serde_json::Value>();
        let Some(Ok(value)) = values.next() else {
            continue;
        };
        if !value.is_object() {
            continue;
        }
        return Ok(ConfigWizardStep {
            state: value
                .get("State")
                .and_then(|item| item.as_str())
                .unwrap_or("")
                .to_string(),
            option: value
                .get("Option")
                .cloned()
                .unwrap_or_else(|| serde_json::json!({})),
            error: value
                .get("Error")
                .and_then(|item| item.as_str())
                .filter(|error| !error.trim().is_empty())
                .map(Failure::from_rclone),
            result: value
                .get("Result")
                .and_then(|item| item.as_str())
                .unwrap_or("")
                .to_string(),
        });
    }
    Err(Failure::from_rclone(output.trim()))
}

/// Ends the sign-in that waits for the browser. Its command then fails with
/// [`FailureKind::SignInCanceled`](crate::rclone_messages::FailureKind).
#[tauri::command(async)]
pub(crate) fn cancel_browser_sign_in(state: tauri::State<'_, AppState>) {
    cancel_waiting_sign_in(&state);
}

/// False if none was waiting.
pub(crate) fn cancel_waiting_sign_in(state: &AppState) -> bool {
    let waiting = state
        .browser_sign_in
        .lock()
        .ok()
        .and_then(|mut waiting| waiting.take());
    waiting.is_some_and(platform::terminate_process_id)
}

/// Frees the port for a new sign-in, also from one that an earlier run of Mountlet left
/// behind. Leaves other programs alone; rclone then reports the port.
fn end_waiting_sign_in(state: &AppState) {
    let canceled = cancel_waiting_sign_in(state);
    let ended = platform::oauth_port_status()
        .rclone_pid
        .filter(|process| platform::is_mountlet_sign_in(*process))
        .is_some_and(platform::terminate_process_id);
    if !canceled && !ended {
        return;
    }
    // The port is free a moment after the process has got the signal.
    for _ in 0..20 {
        if platform::oauth_port_status().available {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[tauri::command(async)]
pub(crate) fn oauth_port_status() -> platform::OauthPortStatus {
    platform::oauth_port_status()
}

#[tauri::command(async)]
pub(crate) fn terminate_oauth_rclone() -> bool {
    platform::oauth_port_status()
        .rclone_pid
        .is_some_and(platform::terminate_process_id)
}

#[tauri::command]
pub(crate) fn open_rclone_config_terminal(
    state: tauri::State<'_, AppState>,
) -> Result<String, String> {
    let rclone = state.rclone.as_deref().ok_or("rclone is unavailable")?;
    let config = state
        .rclone_config
        .as_ref()
        .ok_or("rclone configuration is unavailable")?;
    platform::open_rclone_config_terminal(rclone, config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rclone_process::find_rclone;
    use std::env;
    use std::fs;

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires a local rclone executable and the free port 53682"]
    fn new_sign_in_ends_only_what_mountlet_left_behind() {
        let path = env::temp_dir().join(format!("mountlet-waiting-{}.conf", std::process::id()));
        fs::write(&path, "[photos]\ntype = gphotos\n").unwrap();
        let start = |options: &[&str]| {
            let child = Command::new("rclone")
                .args(["--config", path.to_str().unwrap(), "config", "reconnect"])
                .arg("photos:")
                .args(options)
                // In place of a person who answers its questions.
                .env("RCLONE_AUTO_CONFIRM", "true")
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            while platform::oauth_port_status().rclone_pid != Some(child.id()) {
                std::thread::sleep(Duration::from_millis(50));
            }
            child
        };
        let mut left_behind = start(&["--auto-confirm"]);
        end_waiting_sign_in(&AppState::default());
        assert!(platform::oauth_port_status().available);
        assert!(!left_behind.wait().unwrap().success());

        let mut from_a_terminal = start(&[]);
        end_waiting_sign_in(&AppState::default());
        assert!(from_a_terminal.try_wait().unwrap().is_none());
        from_a_terminal.kill().unwrap();
        from_a_terminal.wait().unwrap();
        fs::remove_file(path).unwrap();
    }

    #[test]
    #[ignore = "requires a local rclone executable; uses isolated paste-mode fixtures only"]
    fn installed_rclone_oauth_skips_client_questions() {
        let path = env::temp_dir().join(format!(
            "mountlet-rclone-oauth-{}-{}.conf",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::write(&path, "[drive]\ntype = drive\nmountlet_oauth_client = rclone\nmountlet_oauth_local = false\n\n[photos]\ntype = gphotos\nmountlet_oauth_client = mountlet\nclient_id = fixture-client\nclient_secret = fixture-secret\nmountlet_oauth_local = false\n").unwrap();
        for id in ["drive", "photos"] {
            let output = config_wizard_output(
                &find_rclone(),
                &path,
                ConfigWizardRequest {
                    remote_id: id.into(),
                    state: String::new(),
                    result: String::new(),
                    config_is_local: None,
                },
                None,
            )
            .unwrap();
            assert!(output.status.success(), "rclone fixture failed");
            let step = parse_wizard_step(&String::from_utf8_lossy(&output.stdout)).unwrap();
            assert_eq!(step.option["Name"], "config_token", "paste-mode authentication should proceed directly to its token, not client questions");
        }
        assert!(!read_rclone_section(&path, "drive")
            .unwrap()
            .contains_key("client_id"));
        assert_eq!(
            read_rclone_section(&path, "photos").unwrap()["client_secret"],
            "fixture-secret"
        );
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn wizard_answers_are_not_arguments() {
        let command = wizard_command(
            "rclone",
            Path::new("c.conf"),
            "a",
            Some(("step", "secret")),
            true,
        );
        assert!(command
            .get_args()
            .all(|part| !part.to_string_lossy().contains("secret")));
        assert!(command
            .get_envs()
            .any(|(key, value)| key == "RCLONE_RESULT" && value == Some("secret".as_ref())));
    }

    #[test]
    fn oauth_wizard_uses_selected_clients_without_manual_credential_prompts() {
        let raw = HashMap::from([
            ("client_id".into(), "fixture-id".into()),
            ("client_secret".into(), "fixture-secret".into()),
        ]);
        let step = |name: &str, required: bool| ConfigWizardStep {
            state: "fixture".into(),
            option: serde_json::json!({"Name":name,"Required":required}),
            error: None,
            result: String::new(),
        };
        assert_eq!(
            automatic_oauth_answer(&raw, &step("config_shared_client_id", false))
                .unwrap()
                .as_deref(),
            Some("true")
        );
        assert_eq!(
            automatic_oauth_answer(&raw, &step("config_refresh_token", false))
                .unwrap()
                .as_deref(),
            Some("true")
        );
        assert_eq!(
            automatic_oauth_answer(&raw, &step("client_id", true))
                .unwrap()
                .as_deref(),
            Some("fixture-id")
        );
        assert_eq!(
            automatic_oauth_answer(&raw, &step("client_secret", false))
                .unwrap()
                .as_deref(),
            Some("fixture-secret")
        );
        assert_eq!(
            automatic_oauth_answer(&HashMap::new(), &step("client_secret", false))
                .unwrap()
                .as_deref(),
            Some("")
        );
        assert!(automatic_oauth_answer(&HashMap::new(), &step("client_id", true)).is_err());
        assert!(automatic_oauth_answer(&raw, &step("config_token", true))
            .unwrap()
            .is_none());
    }

    #[test]
    fn wizard_reply_is_found_between_notices() {
        // Constructed after rclone's `config update --non-interactive`.
        let step = parse_wizard_step(
            "2026/12/30 21:58:06 NOTICE: {x}: shared client\n{\n\t\"State\": \"*all-set,2,false\",\n\t\"Option\": {\"Name\": \"2fa\"},\n\t\"Error\": \"\",\n\t\"Result\": \"\"\n}\n",
        )
        .unwrap();
        assert_eq!(step.state, "*all-set,2,false");
        assert_eq!(step.option["Name"], "2fa");
        assert!(step.error.is_none());
        assert!(!step.is_complete());

        assert!(parse_wizard_step(" \n").unwrap().is_complete());
        let refused = parse_wizard_step(r#"{"State":"","Error":"wrong"}"#).unwrap();
        assert!(!refused.is_complete());
        assert!(parse_wizard_step("no reply").is_err());
    }
}
