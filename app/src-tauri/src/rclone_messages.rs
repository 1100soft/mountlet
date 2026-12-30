//! Turns rclone output into the one sentence that a person sees.
//!
//! Folder refresh, mounting, sign-in and the setup wizard pass rclone's errors
//! through here before they reach the WebView. The raw text belongs in the rclone
//! log, which **Show rclone output** displays.
//!
//! These functions only map text to text. Keep them free of state, files and
//! processes, so that every message can be tested with a literal.
//!
//! `src/remote_auth.ts` classifies the same text again in the frontend, because
//! some errors reach it unchanged. Change the markers in both files. The frontend
//! also recognizes [`SIGN_IN_REQUIRED`] and offers to sign in, so its wording is
//! part of the contract.

const SIGN_IN_REQUIRED: &str = "This remote needs to be signed in.";

/// Any of these means that the saved session is missing, expired or refused.
const SIGN_IN_MARKERS: [&str; 18] = [
    "empty token",
    "rclone config reconnect",
    "needs to be signed in",
    "invalid_grant",
    "unauthorized",
    "unauthorised",
    "login required",
    "token expired",
    "token invalid",
    "invalid token",
    "expired token",
    "invalid credentials",
    "invalid global session",
    "missing x-apple-webauth-token cookie",
    "invalidcredentials",
    "interaction_required",
    "authentication required",
    "authentication is required",
];

fn contains_any(text: &str, markers: &[&str]) -> bool {
    markers.iter().any(|marker| text.contains(marker))
}

/// Translates the output of a failed rclone command.
///
/// Returns an empty string if the output holds only notices that need no
/// decision. Each caller then chooses between staying silent and a general
/// message.
///
/// The order matters. A lost connection can also mention a token, and signing in
/// again would not help. After that a sign-in marker wins, because nothing else
/// can succeed until the person has signed in.
pub(crate) fn rclone_user_message(raw: &str) -> String {
    let text = raw.to_ascii_lowercase();
    if connection_interrupted(&text) {
        return "The connection to the cloud service was interrupted. Check your network and try again.".into();
    }
    // -21669 is Apple's code for a wrong two-factor code.
    if text.contains("incorrect verification code")
        || (text.contains("validate2facode") && text.contains("-21669"))
    {
        return "That verification code was incorrect. Try signing in again with a new code."
            .into();
    }
    if raw.trim().is_empty() {
        return "The remote could not be opened.".into();
    }
    let records = records(raw)
        .into_iter()
        .filter(|record| !is_usage_text(record))
        .collect::<Vec<_>>();
    if records.iter().any(|record| needs_sign_in(record)) {
        return SIGN_IN_REQUIRED.into();
    }
    // Responses from a web service are technical and can contain private data.
    if contains_any(
        &text,
        &[
            "http error",
            "returned body:",
            "validate2facode",
            "requestpcs(",
        ],
    ) {
        return "The cloud service couldn't complete the request. Try again.".into();
    }
    // rclone states the cause last, after any retries.
    let cause = records
        .iter()
        .filter(|record| !is_notice(record))
        .map(|record| without_log_prefix(record))
        .rfind(|message| {
            !message.is_empty() && !is_usage_text(message) && !is_daemon_status(message)
        });
    if let Some(message) = cause {
        return known_failure(message).unwrap_or(message).to_string();
    }
    if text.contains("daemon exited with error code") {
        return "The mount process quit before the drive was available.".into();
    }
    String::new()
}

/// Explains why files are unavailable although Apple accepted the sign-in.
///
/// Only for the listing that follows a successful iCloud verification. The person
/// has just entered a code, so "sign in again" alone would be misleading.
pub(crate) fn icloud_access_message(error: &str) -> String {
    let text = error.to_ascii_lowercase();
    if connection_interrupted(&text) || text.contains("timed out") {
        "Apple accepted the verification code, but the connection dropped while checking file access. Check your connection and try again."
    } else if contains_any(
        &text,
        &[
            "requestpcs",
            "missing pcs cookies",
            "missing x-apple-webauth-token cookie",
        ],
    ) {
        // PCS is the extra approval of Advanced Data Protection. It is given on
        // a trusted device, not with the verification code.
        "Apple accepted verification but did not grant file access. Open iCloud.com, open the affected service, and approve any access request on your trusted device before retrying."
    } else if needs_sign_in(error) {
        "Apple accepted verification but rejected the session when Mountlet tried to open your files. Check that the same service opens on iCloud.com before trying again."
    } else {
        "Apple verification finished, but Mountlet could not list your iCloud files. Check that the same service opens on iCloud.com before trying again."
    }
    .into()
}

/// Whether this line shows that rclone now waits for a sign-in in the browser.
pub(crate) fn browser_auth_line(line: &str) -> bool {
    contains_any(
        &line.to_ascii_lowercase(),
        &[
            "waiting for code",
            "if your browser doesn't open",
            "if your browser does not open",
            "log in and authorize rclone",
        ],
    )
}

/// Expects lower-case text.
fn connection_interrupted(text: &str) -> bool {
    contains_any(
        text,
        &[
            "connection reset by peer",
            "connection refused",
            "network is unreachable",
            "unexpected eof",
        ],
    )
}

fn needs_sign_in(record: &str) -> bool {
    let text = record.to_ascii_lowercase();
    contains_any(&text, &SIGN_IN_MARKERS)
        || (text.contains("trust token") && contains_any(&text, &["invalid", "expired"]))
}

/// Splits output into log records.
///
/// A record normally is a line. Records can also arrive joined without a line
/// break, so a timestamp inside a line starts a new one.
fn records(raw: &str) -> Vec<&str> {
    let mut records = Vec::new();
    for line in raw.split(['\n', '\r']) {
        let mut start = 0;
        for (index, _) in line.char_indices().skip(1) {
            if timestamp_at(line, index) {
                records.push(line[start..index].trim());
                start = index;
            }
        }
        records.push(line[start..].trim());
    }
    records.retain(|record| !record.is_empty());
    records
}

/// Whether rclone's log time, such as `2026/11/25 12:44:54`, starts at `index`.
fn timestamp_at(text: &str, index: usize) -> bool {
    const PATTERN: &[u8; 19] = b"0000/00/00 00:00:00";
    text.as_bytes()
        .get(index..index + PATTERN.len())
        .is_some_and(|bytes| {
            bytes.iter().zip(PATTERN).all(|(byte, expected)| {
                if *expected == b'0' {
                    byte.is_ascii_digit()
                } else {
                    byte == expected
                }
            })
        })
}

/// Removes the time and any levels: `<time> CRITICAL: Fatal error: <cause>`.
fn without_log_prefix(record: &str) -> &str {
    const LEVELS: [&str; 6] = [
        "CRITICAL:",
        "ERROR:",
        "NOTICE:",
        "INFO:",
        "DEBUG:",
        "FATAL ERROR:",
    ];
    let mut message = record;
    if timestamp_at(message, 0) {
        message = message[19..].trim();
    }
    while let Some(level) = LEVELS.iter().find(|level| {
        message
            .get(..level.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(level))
    }) {
        message = message[level.len()..].trim();
    }
    message
}

/// Command help that rclone prints after an error.
fn is_usage_text(record: &str) -> bool {
    let text = record.trim().to_ascii_lowercase();
    [
        "usage:",
        "flags:",
        "use \"rclone",
        "rclone config ",
        "rclone [command]",
        "-h,",
        "--",
    ]
    .iter()
    .any(|start| text.starts_with(start))
}

/// Information that asks for no decision, such as the retirement of rclone's
/// shared Google client. rclone logs some fatal errors at the same level.
fn is_notice(record: &str) -> bool {
    let text = record.to_ascii_lowercase();
    let body = text.trim_start_matches(|character: char| {
        character.is_ascii_digit() || " /:-".contains(character)
    });
    let notice = ["notice:", "info:", "debug:"]
        .iter()
        .find_map(|level| body.strip_prefix(level));
    match notice {
        Some(rest) => !rest.trim_start().starts_with("fatal error:"),
        None => contains_any(
            &text,
            &[
                "client_id, which is being retired",
                "making-your-own-client-id",
                "shared google photos client",
                "shared google drive client",
            ],
        ),
    }
}

/// The parent of a mount daemon only knows that its child ended. The cause is in
/// the child's own log, so these lines are used only if nothing else remains.
fn is_daemon_status(message: &str) -> bool {
    contains_any(
        &message.to_ascii_lowercase(),
        &[
            "daemon exited with error code",
            "daemon timed out",
            "failed to terminate daemon",
        ],
    )
}

/// Plain wording for errors about the local setup. Others are shown as they are.
fn known_failure(message: &str) -> Option<&'static str> {
    let text = message.to_ascii_lowercase();
    let has = |markers: &[&str]| contains_any(&text, markers);
    if has(&["address already in use"]) {
        // Port 53682 belongs to the sign-in that is still waiting.
        Some("Sign-in is already open in the browser. Finish that, then try again.")
    } else if has(&["doesn't support reconnect", "does not support reconnect"]) {
        Some("This service doesn't use browser sign-in. Change it from its settings instead.")
    } else if has(&["couldn't find type field", "could not find type field"]) {
        Some("This remote has no service type, so it can't be signed in again.")
    } else if has(&["didn't find section", "did not find section"]) {
        Some("This remote is missing from the saved configuration.")
    } else if has(&["couldn't find backend", "didn't find backend"]) {
        Some("This remote's service is not supported.")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rclone_messages_hide_technical_logs_and_request_sign_in_once() {
        let photos = "2026/11/25 12:44:54 NOTICE: R Package__Google Photos: This remote uses rclone's shared Google Photos client_id, which is being retired and will stop working during 2026. Create your own client_id to avoid interruption: https://rclone.org/googlephotos/#making-your-own-client-id 2026/11/25 12:44:54 CRITICAL: Failed to create file system for \"R Package__Google Photos:\": failed to configure google photos: empty token found - please run \"rclone config reconnect R Package__Google Photos:\"";
        assert_eq!(
            rclone_user_message(photos),
            "This remote needs to be signed in."
        );
        assert_eq!(
            rclone_user_message("2026/11/25 12:44:54 NOTICE: Example: This remote uses rclone's shared Google Photos client_id, which is being retired and will stop working during 2026."),
            ""
        );
        assert_eq!(
            rclone_user_message(
                r#"ERROR : error listing: HTTP error 421 (421 Misdirected Request) returned body: "{\"reason\":\"Invalid global session\",\"error\":2}""#
            ),
            "This remote needs to be signed in."
        );
        assert_eq!(
            rclone_user_message("requestPCS(iclouddrive): Missing X-APPLE-WEBAUTH-TOKEN cookie"),
            "This remote needs to be signed in."
        );
        let blocked = icloud_access_message("requestPCS(iclouddrive): HTTP error 421");
        assert!(blocked.contains("did not grant file access"));
        assert!(!blocked.contains("HTTP error"));
        assert!(icloud_access_message("Folder listing timed out").contains("connection dropped"));
        assert!(icloud_access_message("trust token expired").contains("rejected the session"));
        assert_eq!(
            rclone_user_message("authSRPInit: Post https://idmsa.apple.com: connection reset by peer"),
            "The connection to the cloud service was interrupted. Check your network and try again."
        );
        assert_eq!(
            rclone_user_message(
                "validate2FACode failed: HTTP error 400\nIncorrect Verification Code"
            ),
            "That verification code was incorrect. Try signing in again with a new code."
        );
        assert_ne!(
            rclone_user_message("ERROR : HTTP error 421 (421 Misdirected Request)"),
            "This remote needs to be signed in."
        );
        assert_eq!(
            rclone_user_message("This remote needs to be signed in."),
            "This remote needs to be signed in."
        );
        assert_eq!(
            rclone_user_message("The mounted filesystem could not be released"),
            "The mounted filesystem could not be released"
        );
        let reconnect_usage = "Error: config failed to refresh token: failed to start auth webserver: listen tcp 127.0.0.1:53682: bind: address already in use\nUsage:\n  rclone config reconnect remote: [flags]\nFlags:\n  -h, --help   help for reconnect\nUse \"rclone [command] --help\" for more information about a command.\nUse \"rclone help flags\" for to see the global flags.\nUse \"rclone help backends\" for a list of supported services.\n2026/11/26 16:59:50 NOTICE: Fatal error: config failed to refresh token: failed to start auth webserver: listen tcp 127.0.0.1:53682: bind: address already in use";
        assert_eq!(
            rclone_user_message(reconnect_usage),
            "Sign-in is already open in the browser. Finish that, then try again."
        );
        assert_eq!(
            rclone_user_message("Error: backend doesn't support reconnect or authorize\nUse \"rclone help backends\" for a list of supported services."),
            "This service doesn't use browser sign-in. Change it from its settings instead."
        );
        let daemon_only = "2026/12/06 21:48:26 ERROR : Daemon timed out. Failed to terminate daemon pid 1: os: process already finished\n2026/12/06 21:48:26 CRITICAL: Fatal error: daemon exited with error code 1";
        assert_eq!(
            rclone_user_message(daemon_only),
            "The mount process quit before the drive was available."
        );
        let daemon_with_cause = "2026/12/06 21:48:26 CRITICAL: Fatal error: failed to mount FUSE fs: \"/tmp/point\" is not empty, use --allow-non-empty to mount anyway\n2026/12/06 21:48:26 ERROR : Daemon timed out. Failed to terminate daemon pid 1: os: process already finished\n2026/12/06 21:48:26 CRITICAL: Fatal error: daemon exited with error code 1";
        assert_eq!(
            rclone_user_message(daemon_with_cause),
            "failed to mount FUSE fs: \"/tmp/point\" is not empty, use --allow-non-empty to mount anyway"
        );
        assert!(browser_auth_line(
            "NOTICE: If your browser doesn't open automatically go to the following link"
        ));
        assert!(browser_auth_line("Waiting for code...\n"));
        assert!(!browser_auth_line(
            "NOTICE: This remote uses rclone's shared Google Photos client_id"
        ));
    }
}
