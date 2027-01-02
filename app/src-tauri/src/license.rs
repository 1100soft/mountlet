//! The license: the key, and the token that the server gives for it.
//!
//! A token is signed by the server and is valid for a limited time. The app checks it without
//! the network, and renews it with the key when it has expired. Without a license, the trial
//! counts, see `trial.rs`.

use crate::license_files::{clear, read_stored, store};
use crate::machine::{default_device_label, machine_hint, previous_machine_hint};
use crate::paths::{mountlet_config_dir, mountlet_state_dir};
use crate::platform::system_name;
use crate::trial::{current_trial, trial_paths};
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use p256::{
    ecdsa::{signature::Verifier, Signature, VerifyingKey},
    pkcs8::DecodePublicKey,
};
use reqwest::blocking::Client;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::env;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

const API: &str = "https://mountlet.app/api/license";
const TOKEN_FILE: &str = "license-token.jwt";
const KEY_FILE: &str = "license-key.txt";
/// A newer key of the server, kept after [`fetch_public_key`].
const PUBLIC_KEY_FILE: &str = "license-public.pem";
const INVALID_SIGNATURE: &str = "License token signature is not valid.";
// Public verification material is safe to distribute. Bundling it keeps local
// license checks independent of DNS, TLS and the availability of the website.
// The endpoint is still used as a rotation fallback when a signature does not
// match this key or a previously cached replacement.
const BUNDLED_PUBLIC_KEY: &str = "MFkwEwYHKoZIzj0CAQYIKoZIzj0DAQcDQgAENrcIcgvV+4hGhJI9dmZO3vEMA4Rz\
     e8kfNS97OhxF7xXuCeKjnV+ERmtJF+3Dhqw9NysrFiXEUgws/nd5e7Y3Cg==";

/// Held by everything that asks the server, because its reply replaces the stored token.
static LICENSE_WRITE_LOCK: Mutex<()> = Mutex::new(());

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Status {
    /// "licensed", "trial" or "expired". Only "expired" locks the app.
    state: &'static str,
    summary: String,
    trial_days_remaining: i64,
    license_key: String,
    licensed_email: String,
    plan: String,
    license_kind: String,
    max_devices: i64,
    device_label: String,
    expires_at: String,
}

#[derive(Debug)]
enum TokenError {
    Expired,
    Invalid(String),
}

impl From<&str> for TokenError {
    fn from(message: &str) -> Self {
        Self::Invalid(message.into())
    }
}

impl From<TokenError> for String {
    fn from(error: TokenError) -> Self {
        match error {
            TokenError::Expired => "License token has expired.".into(),
            TokenError::Invalid(message) => message,
        }
    }
}

// Commands. All of them work in the background: the disk, the server or the system can be slow,
// and the window must not freeze meanwhile.

async fn in_background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub(crate) async fn license_status() -> Result<Status, String> {
    in_background(|| Ok(status())).await
}

#[tauri::command]
pub(crate) async fn refresh_license() -> Result<Status, String> {
    in_background(refresh).await
}

#[tauri::command]
pub(crate) async fn activate_license(key: String, device_label: String) -> Result<Status, String> {
    in_background(move || {
        let _lock = lock()?;
        activate(&key, &device_label)
    })
    .await
}

#[tauri::command]
pub(crate) async fn license_devices() -> Result<Value, String> {
    in_background(devices).await
}

/// An empty ID means this device.
#[tauri::command]
pub(crate) async fn deactivate_license_device(device_id: String) -> Result<(), String> {
    in_background(move || deactivate(&device_id)).await
}

#[tauri::command]
pub(crate) async fn license_default_device_label() -> String {
    default_device_label()
}

fn lock() -> Result<MutexGuard<'static, ()>, String> {
    LICENSE_WRITE_LOCK
        .lock()
        .map_err(|_| "License state is unavailable".into())
}

/// What applies now, without asking the server.
fn status() -> Status {
    let token = read_stored(TOKEN_FILE);
    let key = read_stored(KEY_FILE);
    if token.is_empty() && key.is_empty() {
        return trial_status();
    }
    let checked = if token.is_empty() {
        Err(TokenError::Expired)
    } else {
        verify_token(&token, false)
    };
    let summary = match checked {
        Ok(payload) => return licensed_status(&payload, key),
        Err(TokenError::Expired) => "License needs renewal.".into(),
        Err(TokenError::Invalid(error)) => format!("License cannot be verified: {error}"),
    };
    Status {
        state: "expired",
        summary,
        license_key: key,
        ..Status::default()
    }
}

fn trial_status() -> Status {
    let trial = current_trial();
    if trial.clock_went_back {
        return Status {
            state: "expired",
            summary: "Trial needs activation".into(),
            ..Status::default()
        };
    }
    let days = (trial.remaining_seconds / 86_400.0).floor() as i64;
    let (state, summary) = match days {
        _ if trial.remaining_seconds <= 0.0 => ("expired", "Trial expired".into()),
        0 => ("trial", "less than 1 day left in trial".into()),
        1 => ("trial", "1 day left in trial".into()),
        _ => ("trial", format!("{days} days left in trial")),
    };
    Status {
        state,
        summary,
        trial_days_remaining: days,
        expires_at: OffsetDateTime::from_unix_timestamp(trial.ends_at as i64)
            .ok()
            .and_then(|time| time.format(&Rfc3339).ok())
            .unwrap_or_default(),
        ..Status::default()
    }
}

fn licensed_status(payload: &Value, license_key: String) -> Status {
    let text = |key: &str| payload[key].as_str().unwrap_or("").to_string();
    let license_kind = payload["licenseKind"].as_str().unwrap_or("paid");
    let kind = if license_kind == "beta" {
        "Beta license"
    } else {
        "Licensed"
    };
    let parts = [kind.into(), text("plan"), text("email")];
    let parts: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    Status {
        state: "licensed",
        summary: parts.join(" - "),
        trial_days_remaining: 0,
        license_key,
        licensed_email: text("email"),
        plan: text("plan"),
        license_kind: license_kind.into(),
        max_devices: payload["maxDevices"].as_i64().unwrap_or(0),
        device_label: text("deviceLabel"),
        expires_at: text("expiresAt"),
    }
}

/// Gets a new token if the old one has expired or cannot be verified. The key stays stored if
/// that fails.
fn refresh() -> Result<Status, String> {
    let _lock = lock()?;
    let current = status();
    if current.state == "licensed" || current.license_key.is_empty() {
        return Ok(current);
    }
    let old = unverified_payload(&read_stored(TOKEN_FILE));
    let label = old["deviceLabel"].as_str().unwrap_or_default();
    activate(&current.license_key, label)
}

/// The caller holds the lock.
fn activate(key: &str, label: &str) -> Result<Status, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Enter a license key.".into());
    }
    let label = Some(label.trim())
        .filter(|label| !label.is_empty())
        .map_or_else(default_device_label, str::to_string);
    let mut body = json!({
        "licenseKey": key,
        "deviceLabel": label,
        "deviceFingerprint": fingerprint(&machine_hint()),
        "platform": format!("{} {}", system_name(), env::consts::ARCH),
        "appVersion": env!("CARGO_PKG_VERSION"),
    });
    if let Some(previous) = previous_machine_hint() {
        body["previousFingerprint"] = json!(fingerprint(&previous));
    }
    let reply = post("activate", body)?;
    let token = reply["token"]
        .as_str()
        .ok_or("The license server did not return a license token.")?;
    let payload = verify_token(token, true)?;
    store(TOKEN_FILE, token)?;
    store(KEY_FILE, key)?;
    Ok(licensed_status(&payload, key.into()))
}

fn devices() -> Result<Value, String> {
    let _lock = lock()?;
    let token = read_stored(TOKEN_FILE);
    if token.is_empty() {
        return Err("Activate Mountlet before listing devices.".into());
    }
    let reply = post("devices", json!({"token": token}))?;
    if let Some(token) = reply["token"].as_str().filter(|token| !token.is_empty()) {
        verify_token(token, true)?;
        store(TOKEN_FILE, token)?;
    }
    Ok(reply)
}

fn deactivate(device_id: &str) -> Result<(), String> {
    let _lock = lock()?;
    let token = read_stored(TOKEN_FILE);
    if token.is_empty() {
        return Ok(());
    }
    let mut body = json!({"token": token});
    if !device_id.is_empty() {
        body["deviceId"] = json!(device_id);
    }
    post("deactivate", body)?;
    // Without the key, the next renewal would activate this device again.
    if device_id.is_empty() || unverified_payload(&token)["deviceId"] == device_id {
        clear(TOKEN_FILE);
        clear(KEY_FILE);
    }
    Ok(())
}

/// How the server recognizes this computer.
fn fingerprint(machine_hint: &str) -> String {
    let install_id = current_trial().install_id;
    let text = format!("{machine_hint}|{install_id}");
    hex::encode(Sha256::digest(text.as_bytes()))
}

// The token. It has three parts, separated by dots: header, payload and signature.

fn decode_part(value: &str) -> Result<Vec<u8>, TokenError> {
    URL_SAFE_NO_PAD
        .decode(value)
        .map_err(|_| "Invalid license token data.".into())
}

fn decode_json(value: &str) -> Result<Value, TokenError> {
    serde_json::from_slice(&decode_part(value)?).map_err(|_| "Invalid license token data.".into())
}

/// For what only repeats earlier input, such as the name of the device. Null without a token.
fn unverified_payload(token: &str) -> Value {
    token
        .split('.')
        .nth(1)
        .and_then(|part| decode_json(part).ok())
        .unwrap_or_default()
}

/// Returns the payload. With `ask_server`, a signature that no known key fits is also checked
/// with the current key of the server.
fn verify_token(token: &str, ask_server: bool) -> Result<Value, TokenError> {
    let parts: Vec<&str> = token.split('.').collect();
    let [header, payload, signature] = parts[..] else {
        return Err("Invalid license token format.".into());
    };
    let algorithm = decode_json(header)?;
    if !matches!(algorithm["alg"].as_str(), Some("ES256" | "ES256-DER")) {
        return Err("Unsupported license token signature.".into());
    }
    let signed = format!("{header}.{payload}");
    let payload = decode_json(payload)?;
    let expires = payload["expiresAt"].as_str().unwrap_or("");
    if OffsetDateTime::parse(expires, &Rfc3339).is_ok_and(|time| time < OffsetDateTime::now_utc()) {
        return Err(TokenError::Expired);
    }
    let bytes = decode_part(signature)?;
    let signature = if bytes.len() == 64 {
        Signature::from_slice(&bytes)
    } else {
        Signature::from_der(&bytes)
    }
    .map_err(|_| INVALID_SIGNATURE)?;
    verify_signature(signed.as_bytes(), &signature, ask_server)?;
    Ok(payload)
}

/// `MOUNTLET_LICENSE_PUBLIC_KEY` replaces all other keys.
fn verify_signature(
    signed: &[u8],
    signature: &Signature,
    ask_server: bool,
) -> Result<(), TokenError> {
    let fits = |key: VerifyingKey| key.verify(signed, signature).is_ok();
    let configured = env::var("MOUNTLET_LICENSE_PUBLIC_KEY").unwrap_or_default();
    let valid = if !configured.trim().is_empty() {
        fits(parse_public_key(&configured)?)
    } else {
        fits(parse_public_key(BUNDLED_PUBLIC_KEY)?)
            || parse_public_key(&read_stored(PUBLIC_KEY_FILE)).is_ok_and(fits)
            || (ask_server && fits(fetch_public_key().map_err(TokenError::Invalid)?))
    };
    valid.then_some(()).ok_or(INVALID_SIGNATURE.into())
}

/// Reads PEM, also with `\n` written out as in an environment variable, or only its contents.
fn parse_public_key(text: &str) -> Result<VerifyingKey, TokenError> {
    let text = text.replace("\\n", "\n");
    let invalid = |_| TokenError::from("License public key is invalid.");
    if text.starts_with("-----BEGIN") {
        return VerifyingKey::from_public_key_pem(&text).map_err(invalid);
    }
    let der = STANDARD
        .decode(text.split_whitespace().collect::<String>())
        .map_err(|_| "License public key is invalid.")?;
    VerifyingKey::from_public_key_der(&der).map_err(invalid)
}

// The server.

fn api() -> String {
    env::var("MOUNTLET_LICENSE_API_URL")
        .unwrap_or_else(|_| API.into())
        .trim_end_matches('/')
        .to_string()
}

fn client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|error| error.to_string())
}

fn fetch_public_key() -> Result<VerifyingKey, String> {
    let reply: Value = client()?
        .get(format!("{}/public-key", api()))
        .send()
        .and_then(|response| response.error_for_status())
        .and_then(|response| response.json())
        .map_err(|error| error.to_string())?;
    let pem = reply["publicKey"]
        .as_str()
        .ok_or("The license server did not return its public key.")?;
    let key = parse_public_key(pem)?;
    store(PUBLIC_KEY_FILE, pem)?;
    Ok(key)
}

fn post(action: &str, body: Value) -> Result<Value, String> {
    let response = client()?
        .post(format!("{}/{action}", api()))
        .header(
            "User-Agent",
            format!("Mountlet/{}", env!("CARGO_PKG_VERSION")),
        )
        .json(&body)
        .send()
        .map_err(|error| format!("Could not reach the license server: {error}"))?;
    let status = response.status();
    let reply: Value = response
        .json()
        .map_err(|_| "The license server returned invalid data.")?;
    if !status.is_success() || reply.get("error").is_some() {
        let message = reply["error"].as_str().unwrap_or("License request failed");
        return Err(message.into());
    }
    Ok(reply)
}

/// What decides about the license, and how long each step takes. Contains no key and no token.
pub(crate) fn write_diagnostics(path: &Path) -> Result<(), String> {
    let folder = |path: Option<std::path::PathBuf>| {
        path.map_or("unavailable".into(), |path| path.display().to_string())
    };
    let mut lines = vec![
        format!("Mountlet {}", env!("CARGO_PKG_VERSION")),
        format!("config: {}", folder(mountlet_config_dir())),
        format!("state: {}", folder(mountlet_state_dir())),
    ];
    let started = Instant::now();
    let mut step = Instant::now();
    let mut milliseconds = || {
        let elapsed = step.elapsed().as_millis();
        step = Instant::now();
        elapsed
    };
    machine_hint();
    lines.push(format!("machine_hint: {}ms", milliseconds()));
    let token = read_stored(TOKEN_FILE);
    lines.push(format!(
        "token_present: {} ({}ms)",
        !token.is_empty(),
        milliseconds()
    ));
    if !token.is_empty() {
        let result = match verify_token(&token, false) {
            Ok(_) => "ok".into(),
            Err(error) => String::from(error),
        };
        lines.push(format!("local_verify: {result} ({}ms)", milliseconds()));
    }
    lines.push("trial_paths:".into());
    lines.extend(
        trial_paths()
            .iter()
            .map(|path| format!("  {}", path.display())),
    );
    let status = status();
    lines.push(format!(
        "status: {} ({}) ({}ms)",
        status.state,
        status.summary,
        milliseconds()
    ));
    lines.push(format!("total: {}ms", started.elapsed().as_millis()));
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    std::fs::write(path, lines.join("\n") + "\n").map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::OsRng;
    use std::fs;

    #[test]
    fn activation_survives_process_restarts_and_expired_tokens_keep_the_key() {
        use p256::{
            ecdsa::{signature::Signer, SigningKey},
            pkcs8::{EncodePublicKey, LineEnding},
        };
        let signing = SigningKey::random(&mut OsRng);
        let pem = signing
            .verifying_key()
            .to_public_key_pem(LineEnding::LF)
            .unwrap();
        let make_token = |expiry: &str| {
            let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"ES256"}"#);
            let payload = URL_SAFE_NO_PAD.encode(
                serde_json::to_vec(
                    &json!({"licenseKind":"beta", "deviceLabel":"Fixture", "expiresAt":expiry}),
                )
                .unwrap(),
            );
            let signed = format!("{header}.{payload}");
            let signature: Signature = signing.sign(signed.as_bytes());
            format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
        };
        let token = make_token("2099-01-01T00:00:00Z");
        let expired = make_token("2000-01-01T00:00:00Z");
        let root = env::temp_dir().join(format!(
            "mountlet-license-restart-{}-{}",
            std::process::id(),
            rand::random::<u64>()
        ));
        fs::create_dir_all(&root).unwrap();
        let child = |action: &str, endpoint: &str| {
            let output = std::process::Command::new(env::current_exe().unwrap())
                .args([
                    "--exact",
                    "license::tests::persisted_license_restart_fixture",
                    "--ignored",
                    "--nocapture",
                ])
                .env("HOME", &root)
                .env("USERPROFILE", &root)
                .env("XDG_CONFIG_HOME", root.join("config"))
                .env("XDG_STATE_HOME", root.join("state"))
                .env("APPDATA", root.join("appdata"))
                .env("LOCALAPPDATA", root.join("localappdata"))
                .env("MOUNTLET_LICENSE_RESTART_ACTION", action)
                .env("MOUNTLET_LICENSE_TEST_TOKEN", &token)
                .env("MOUNTLET_LICENSE_TEST_EXPIRED", &expired)
                .env("MOUNTLET_LICENSE_TEST_PUBLIC_KEY", &pem)
                .env_remove("MOUNTLET_LICENSE_PUBLIC_KEY")
                .env("MOUNTLET_LICENSE_API_URL", endpoint)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "restart fixture {action}: {}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
        };
        child("save", "http://127.0.0.1:9");
        child("read", "http://127.0.0.1:9");
        child("expire", "http://127.0.0.1:9");
        child("expired-read", "http://127.0.0.1:9");
        child("key-only", "http://127.0.0.1:9");
        child("renew-failure", "http://127.0.0.1:9");

        // Exercise real renewal HTTP against a local fixture, never production.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let endpoint = format!("http://{}", listener.local_addr().unwrap());
        let response = json!({"token": token}).to_string();
        let server = std::thread::spawn(move || {
            use std::io::{Read, Write};
            let deadline = Instant::now() + std::time::Duration::from_secs(15);
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(connection) => break connection,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        std::thread::sleep(std::time::Duration::from_millis(10))
                    }
                    Err(error) => panic!("renewal fixture: {error}"),
                }
            };
            // macOS can inherit the listener's nonblocking mode on accept.
            // The request reader below uses blocking I/O with a bounded timeout.
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(std::time::Duration::from_secs(5)))
                .unwrap();
            let mut bytes = Vec::new();
            let mut chunk = [0u8; 4096];
            loop {
                let length = stream.read(&mut chunk).unwrap();
                assert!(length > 0);
                bytes.extend_from_slice(&chunk[..length]);
                let request = String::from_utf8_lossy(&bytes);
                if let Some((headers, body)) = request.split_once("\r\n\r\n") {
                    let length = headers
                        .lines()
                        .find_map(|line| {
                            line.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .and_then(|v| v.trim().parse::<usize>().ok())
                        })
                        .unwrap_or(0);
                    if body.len() >= length {
                        assert!(headers.starts_with("POST /activate "));
                        assert_eq!(
                            serde_json::from_str::<Value>(body).unwrap()["licenseKey"],
                            "MTB-restart-fixture"
                        );
                        break;
                    }
                }
            }
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", response.len(), response).unwrap();
        });
        child("renew", &endpoint);
        server.join().unwrap();
        child("read", "http://127.0.0.1:9");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    #[ignore = "child-process fixture, invoked by the restart test"]
    fn persisted_license_restart_fixture() {
        let Ok(action) = env::var("MOUNTLET_LICENSE_RESTART_ACTION") else {
            return;
        };
        if action == "save" {
            store("license-key.txt", "MTB-restart-fixture").unwrap();
            store(
                "license-token.jwt",
                &env::var("MOUNTLET_LICENSE_TEST_TOKEN").unwrap(),
            )
            .unwrap();
            store(
                "license-public.pem",
                &env::var("MOUNTLET_LICENSE_TEST_PUBLIC_KEY").unwrap(),
            )
            .unwrap();
        } else if action == "expire" {
            store(
                "license-token.jwt",
                &env::var("MOUNTLET_LICENSE_TEST_EXPIRED").unwrap(),
            )
            .unwrap();
        } else if action == "key-only" {
            clear("license-token.jwt");
        }
        if action == "renew-failure" {
            assert!(refresh().is_err());
        }
        let status = if action == "renew" {
            refresh().unwrap()
        } else {
            status()
        };
        assert_eq!(
            status.state,
            if action.contains("expire") || matches!(action.as_str(), "key-only" | "renew-failure")
            {
                "expired"
            } else {
                "licensed"
            }
        );
        assert_eq!(status.license_key, "MTB-restart-fixture");
        assert_eq!(read_stored("license-key.txt"), "MTB-restart-fixture");
        if action.contains("expire") {
            assert!(!read_stored("license-token.jwt").is_empty());
        }
    }

    #[test]
    fn bundled_license_public_key_is_valid() {
        parse_public_key(BUNDLED_PUBLIC_KEY).unwrap();
    }

    fn unsigned_token() -> String {
        let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"ES256"}"#);
        let payload = URL_SAFE_NO_PAD
            .encode(br#"{"email":"user@example.com","expiresAt":"2099-01-01T00:00:00Z"}"#);
        let signature = URL_SAFE_NO_PAD.encode([0u8; 64]);
        format!("{header}.{payload}.{signature}")
    }

    #[test]
    fn local_status_rejects_unknown_signatures_without_waiting_on_the_network() {
        let token = unsigned_token();
        let started = Instant::now();
        let error = verify_token(&token, false).expect_err("zero signatures must not verify");
        assert!(matches!(error, TokenError::Invalid(text) if text.contains("signature")));
        assert!(
            started.elapsed() < std::time::Duration::from_secs(2),
            "local verification waited on the network: {:?}",
            started.elapsed()
        );
    }
}
