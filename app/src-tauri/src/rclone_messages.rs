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
/// Only the last error decides, because rclone states the final cause last.
/// Errors before it can come from attempts that rclone repeated successfully.
pub(crate) fn rclone_user_message(raw: &str) -> String {
    if raw.trim().is_empty() {
        return "The remote could not be opened.".into();
    }
    let records = records(raw);
    let cause = records
        .iter()
        .filter(|record| !is_notice(record))
        .map(|record| without_log_prefix(record))
        .rfind(|message| !message.is_empty() && !is_daemon_status(message));
    if let Some(message) = cause {
        return known_failure(message).unwrap_or(message).to_string();
    }
    if records.iter().any(|record| is_daemon_status(record)) {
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
/// A record starts with a time or a level. The lines after it belong to it, for
/// example the JSON body of a web service's answer. Command help is left out.
fn records(raw: &str) -> Vec<String> {
    let mut records: Vec<String> = Vec::new();
    let mut in_help = false;
    for line in lines(raw) {
        let starts_record = timestamp_at(line, 0) || split_level(line).is_some();
        // Help has no end mark. It lasts until the next record.
        in_help = !starts_record && (in_help || starts_help(line));
        if in_help {
            continue;
        }
        match records.last_mut() {
            Some(record) if !starts_record => {
                record.push('\n');
                record.push_str(line);
            }
            _ => records.push(line.to_string()),
        }
    }
    records
}

/// Records can arrive joined without a line break, so a time inside a line
/// starts a new one.
fn lines(raw: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    for line in raw.split(['\n', '\r']) {
        let mut start = 0;
        for (index, _) in line.char_indices().skip(1) {
            if timestamp_at(line, index) {
                lines.push(line[start..index].trim());
                start = index;
            }
        }
        lines.push(line[start..].trim());
    }
    lines.retain(|line| !line.is_empty());
    lines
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

/// Splits a leading level from its message.
///
/// rclone pads the short ones, so `ERROR : <message>` has a space before the
/// colon.
fn split_level(text: &str) -> Option<(&'static str, &str)> {
    const LEVELS: [&str; 6] = [
        "critical",
        "error",
        "notice",
        "info",
        "debug",
        "fatal error",
    ];
    LEVELS.into_iter().find_map(|level| {
        let start = text.get(..level.len())?;
        let message = text[level.len()..].trim_start().strip_prefix(':')?;
        start
            .eq_ignore_ascii_case(level)
            .then_some((level, message.trim()))
    })
}

fn without_time(record: &str) -> &str {
    if timestamp_at(record, 0) {
        record[19..].trim()
    } else {
        record
    }
}

/// Removes the time and any levels: `<time> CRITICAL: Fatal error: <cause>`.
fn without_log_prefix(record: &str) -> &str {
    let mut message = without_time(record);
    while let Some((_, rest)) = split_level(message) {
        message = rest;
    }
    message
}

/// Whether the command help starts here, which rclone prints after some errors.
fn starts_help(line: &str) -> bool {
    let text = line.to_ascii_lowercase();
    ["usage:", "flags:", "use \"rclone"]
        .iter()
        .any(|start| text.starts_with(start))
}

/// Information that asks for no decision, such as the retirement of rclone's
/// shared Google client. rclone logs its final error at the same level, as
/// `NOTICE: Fatal error: …` or `NOTICE: Failed to <command>: …`.
fn is_notice(record: &str) -> bool {
    match split_level(without_time(record)) {
        Some(("notice" | "info" | "debug", message)) => {
            !matches!(split_level(message), Some(("fatal error", _)))
                && !message.to_ascii_lowercase().starts_with("failed to ")
        }
        Some(_) => false,
        None => contains_any(
            &record.to_ascii_lowercase(),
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

/// The first match wins, so the order matters. Others are shown as they are.
fn known_failure(message: &str) -> Option<&'static str> {
    let text = message.to_ascii_lowercase();
    let has = |markers: &[&str]| contains_any(&text, markers);
    // -21669 is Apple's code for a wrong two-factor code.
    if has(&["incorrect verification code"]) || (has(&["validate2facode"]) && has(&["-21669"])) {
        Some("That verification code was incorrect. Try signing in again with a new code.")
    } else if connection_interrupted(&text) {
        // Before the sign-in check: rclone can advise a new sign-in here, which
        // would need the same connection.
        Some("The connection to the cloud service was interrupted. Check your network and try again.")
    } else if needs_sign_in(&text) {
        // Before the web response check: the response can name the reason.
        Some(SIGN_IN_REQUIRED)
    } else if has(&[
        "http error",
        "returned body:",
        "validate2facode",
        "requestpcs(",
    ]) {
        // Responses from a web service are technical and can contain private data.
        Some("The cloud service couldn't complete the request. Try again.")
    } else if has(&["address already in use"]) {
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
    //! Where each rclone text comes from:
    //!
    //! - *Captured*: rclone v1.75.0 in the isolated runner, without a network.
    //! - *Reported*: a public post on forum.rclone.org, named by its topic number,
    //!   with names, addresses and long URLs shortened.
    //! - *Observed*: seen in Mountlet by a developer. The exact output was not kept.
    //! - *Constructed*: written for the test, because no real text was available.

    use super::*;

    const SIGN_IN: &str = "This remote needs to be signed in.";
    const INTERRUPTED: &str =
        "The connection to the cloud service was interrupted. Check your network and try again.";
    const SERVICE_REFUSED: &str = "The cloud service couldn't complete the request. Try again.";

    /// Captured: `lsjson` on a Google Drive remote without a token.
    const EMPTY_TOKEN: &str = r#"2026/12/30 21:58:06 NOTICE: nodrive: This remote uses rclone's shared Google Drive client_id, which is being retired and will stop working during 2026. Create your own client_id to avoid interruption: https://rclone.org/drive/#making-your-own-client-id
2026/12/30 21:58:06 CRITICAL: Failed to create file system for "nodrive:": drive: failed when making oauth client: failed to create oauth client: empty token found - please run "rclone config reconnect nodrive:""#;

    /// Captured: the first line of [`EMPTY_TOKEN`].
    const RETIREMENT_NOTICE: &str = "2026/12/30 21:58:06 NOTICE: nodrive: This remote uses rclone's shared Google Drive client_id, which is being retired and will stop working during 2026. Create your own client_id to avoid interruption: https://rclone.org/drive/#making-your-own-client-id";

    /// Captured: `lsjson` on a Google Drive remote that has a token.
    const OFFLINE: &str = r#"2026/12/30 21:58:16 CRITICAL: Failed to create file system for "badtok:": couldn't find root directory ID: Get "https://www.googleapis.com/drive/v3/files/root?alt=json&fields=id&prettyPrint=false&supportsAllDrives=true": couldn't fetch token: Post "https://oauth2.googleapis.com/token": dial tcp: lookup oauth2.googleapis.com on [::1]:53: read udp [::1]:43846->[::1]:53: read: connection refused"#;

    /// Reported: topic 30314, a revoked Google token.
    const REVOKED_TOKEN: &str = r#"2022/04/20 20:48:06 Failed to create file system for "GoogleDrive:": couldn't find root directory ID: Get "https://www.googleapis.com/drive/v3/files/root?alt=json&fields=id&prettyPrint=false&supportsAllDrives=true": couldn't fetch token - maybe it has expired? - refresh with "rclone config reconnect GoogleDrive:": oauth2: cannot fetch token: 400 Bad Request
Response: {
  "error": "invalid_grant",
  "error_description": "Token has been expired or revoked."
}"#;

    /// Reported: topic 49494, iCloud files behind Advanced Data Protection.
    const MISSING_PCS_COOKIES: &str = r#"2025/01/14 21:53:07 ERROR : : error listing: HTTP error 423 (423 Locked) returned body: "{\"requestUUID\":\"*redacted*\",\"errorReason\":\"Missing PCS cookies from the request\",\"errorCode\":423}"
2025/01/14 21:53:07 NOTICE: Failed to lsd with 2 errors: last error was: HTTP error 423 (423 Locked) returned body: "{\"requestUUID\":\"*redacted*\",\"errorReason\":\"Missing PCS cookies from the request\",\"errorCode\":423}""#;

    /// Captured: `config reconnect` while another program holds the sign-in port.
    const PORT_BUSY: &str = r#"2026/12/30 21:58:19 NOTICE: Make sure your Redirect URL is set to "http://127.0.0.1:53682/" in your custom config.
Error: config failed to refresh token: failed to start auth webserver: listen tcp 127.0.0.1:53682: bind: address already in use
Usage:
  rclone config reconnect remote: [flags]

Flags:
  -h, --help   help for reconnect

Use "rclone [command] --help" for more information about a command.
Use "rclone help flags" for to see the global flags.
Use "rclone help backends" for a list of supported services.

2026/12/30 21:58:19 NOTICE: Fatal error: config failed to refresh token: failed to start auth webserver: listen tcp 127.0.0.1:53682: bind: address already in use"#;

    /// Captured: `config reconnect` on a WebDAV remote.
    const RECONNECT_UNSUPPORTED: &str = r#"Error: backend doesn't support reconnect or authorize
Usage:
  rclone config reconnect remote: [flags]

Flags:
  -h, --help   help for reconnect

Use "rclone [command] --help" for more information about a command.
Use "rclone help flags" for to see the global flags.
Use "rclone help backends" for a list of supported services.

2026/12/30 21:58:17 NOTICE: Fatal error: backend doesn't support reconnect or authorize"#;

    /// Captured: the log of `mount --daemon` on a folder that holds a file.
    const MOUNT_NOT_EMPTY: &str = r#"2026/12/30 21:58:17 CRITICAL: Fatal error: failed to mount FUSE fs: "/home/mountlet-test/mnt" is not empty, use --allow-non-empty to mount anyway
2026/12/30 21:58:18 ERROR : Daemon timed out. Failed to terminate daemon pid 284: os: process already finished
2026/12/30 21:58:18 CRITICAL: Fatal error: daemon exited with error code 1"#;

    /// Captured: `copy` into a folder without write permission.
    const COPY_DENIED: &str = r#"2026/12/30 21:58:17 ERROR : a.txt: Failed to copy: open /home/mountlet-test/dst/a.txt.64957beb.partial: permission denied
2026/12/30 21:58:17 ERROR : Attempt 1/1 failed with 1 errors and: open /home/mountlet-test/dst/a.txt.64957beb.partial: permission denied
2026/12/30 21:58:17 NOTICE: Failed to copy: open /home/mountlet-test/dst/a.txt.64957beb.partial: permission denied"#;

    #[test]
    fn padded_level_is_removed() {
        let first = COPY_DENIED.lines().next().unwrap();
        assert_eq!(
            rclone_user_message(first),
            "a.txt: Failed to copy: open /home/mountlet-test/dst/a.txt.64957beb.partial: permission denied"
        );
        // Constructed: rclone pads INFO and DEBUG as well.
        assert_eq!(rclone_user_message("INFO  : a.txt: Copied (new)"), "");
    }

    /// Captured: `lsjson` on a folder that does not exist.
    const FOLDER_MISSING: &str = "2026/12/30 21:58:17 ERROR : error listing: directory not found
2026/12/30 21:58:17 NOTICE: Failed to lsjson with 2 errors: last error was: error in ListJSON: directory not found";

    #[test]
    fn failure_at_notice_level_is_reported() {
        // The line that rclone ends with, also when it logged no error before.
        let last = FOLDER_MISSING.lines().last().unwrap();
        assert!(rclone_user_message(last).ends_with("directory not found"));
    }

    /// Constructed: the message is from topic 2788 (reported). The layout with
    /// details in the middle and the reason at the end is that of Google's client
    /// library for errors that carry details.
    const API_DISABLED: &str = r#"2026/12/30 21:58:17 ERROR : error listing: couldn't list directory: googleapi: Error 403: Drive API has not been used in project 123 before or it is disabled. Enable it by visiting https://console.developers.google.com/apis/api/drive.googleapis.com/overview?project=123 then retry.
Details:
[
  {
    "@type": "type.googleapis.com/google.rpc.ErrorInfo",
    "reason": "SERVICE_DISABLED"
  }
]
, accessNotConfigured"#;

    /// Captured, with most of the flags left out: a command with an unknown flag.
    const UNKNOWN_FLAG: &str = r#"Error: unknown flag: --badflag
Usage:
  rclone lsjson remote:path [flags]

Flags:
      --dirs-only               Show only directories in the listing
  -M, --metadata                Add metadata to the listing

Flags for listing directories (flag group Listing):
      --fast-list           Use recursive list if available; uses more memory but fewer transactions

Use "rclone [command] --help" for more information about a command.
Use "rclone help flags" for to see the global flags.
Use "rclone help backends" for a list of supported services.
"#;

    #[test]
    fn continuation_lines_belong_to_their_record() {
        let message = rclone_user_message(API_DISABLED);
        assert!(
            message.contains("has not been used in project"),
            "{message}"
        );
    }

    #[test]
    fn command_help_is_never_the_cause() {
        assert_eq!(rclone_user_message(UNKNOWN_FLAG), "unknown flag: --badflag");
    }

    /// Reported: topic 29779, a request that rclone then repeated. The date is
    /// written the way rclone does it by itself.
    const RESET_THEN_RETRIED: &str = r#"2022/03/18 15:35:43 DEBUG : pacer: low level retry 1/10 (error Post "https://content.dropboxapi.com/2/files/upload_session/append_v2": read tcp 5.0.0.9:50904->162.125.65.14:443: read: connection reset by peer)"#;

    /// Constructed after the captured `Attempt 1/1 failed` line in
    /// [`COPY_DENIED`]: the first attempt lost its connection.
    const ATTEMPT_RESET: &str = "2026/12/30 21:58:16 ERROR : Attempt 1/3 failed with 1 errors and: read tcp 192.0.2.1:50904->192.0.2.2:443: read: connection reset by peer";

    #[test]
    fn recovered_connection_does_not_hide_the_final_cause() {
        for recovered in [RESET_THEN_RETRIED, ATTEMPT_RESET] {
            assert_eq!(
                rclone_user_message(&format!("{recovered}\n{EMPTY_TOKEN}")),
                SIGN_IN
            );
            assert!(rclone_user_message(&format!("{recovered}\n{COPY_DENIED}"))
                .ends_with("permission denied"));
        }
    }

    #[test]
    fn earlier_web_response_does_not_hide_the_final_cause() {
        assert!(
            rclone_user_message(&format!("{MISSING_PCS_COOKIES}\n{COPY_DENIED}"))
                .ends_with("permission denied")
        );
    }

    #[test]
    fn debug_line_about_a_token_does_not_ask_for_sign_in() {
        // Reported: topic 30314. rclone then asks for a new token by itself.
        let ignored = "2022/04/20 20:48:03 DEBUG : GoogleDrive: Loaded invalid token from config file - ignoring";
        assert!(rclone_user_message(&format!("{ignored}\n{FOLDER_MISSING}"))
            .ends_with("directory not found"));
    }

    #[test]
    fn lost_connection_wins_over_sign_in_advice_in_the_same_record() {
        // Constructed: signing in would need the same connection.
        assert_eq!(
            rclone_user_message(
                r#"2026/12/30 21:58:16 CRITICAL: couldn't fetch token - maybe it has expired? - refresh with "rclone config reconnect x:": dial tcp: connection refused"#
            ),
            INTERRUPTED
        );
    }

    #[test]
    fn missing_token_asks_for_sign_in() {
        assert_eq!(rclone_user_message(EMPTY_TOKEN), SIGN_IN);
    }

    #[test]
    fn records_joined_without_a_line_break_are_separated() {
        assert_eq!(
            rclone_user_message(&EMPTY_TOKEN.replace('\n', " ")),
            SIGN_IN
        );
    }

    #[test]
    fn retirement_notice_alone_reports_nothing() {
        assert_eq!(rclone_user_message(RETIREMENT_NOTICE), "");
    }

    #[test]
    fn revoked_token_asks_for_sign_in() {
        assert_eq!(rclone_user_message(REVOKED_TOKEN), SIGN_IN);
    }

    #[test]
    fn rejected_icloud_session_asks_for_sign_in() {
        // Observed.
        for raw in [
            r#"ERROR : error listing: HTTP error 421 (421 Misdirected Request) returned body: "{\"reason\":\"Invalid global session\",\"error\":2}""#,
            "requestPCS(iclouddrive): Missing X-APPLE-WEBAUTH-TOKEN cookie",
        ] {
            assert_eq!(rclone_user_message(raw), SIGN_IN, "{raw}");
        }
    }

    #[test]
    fn missing_icloud_trust_token_asks_for_sign_in() {
        // Captured: `lsjson` on an iCloud remote that was never signed in.
        assert_eq!(
            rclone_user_message(
                r#"2026/12/30 21:58:17 CRITICAL: Failed to create file system for "icl:": missing icloud trust token: try refreshing it with "rclone config reconnect icl:""#
            ),
            SIGN_IN
        );
    }

    #[test]
    fn service_response_is_not_shown() {
        assert_eq!(rclone_user_message(MISSING_PCS_COOKIES), SERVICE_REFUSED);
        // Constructed: a status without a reason does not ask for sign-in.
        assert_eq!(
            rclone_user_message("ERROR : HTTP error 421 (421 Misdirected Request)"),
            SERVICE_REFUSED
        );
    }

    #[test]
    fn lost_connection_is_not_a_sign_in_problem() {
        assert_eq!(rclone_user_message(OFFLINE), INTERRUPTED);
        // Observed.
        assert_eq!(
            rclone_user_message(
                "authSRPInit: Post https://idmsa.apple.com: connection reset by peer"
            ),
            INTERRUPTED
        );
    }

    #[test]
    fn wrong_verification_code_is_named() {
        // Observed.
        assert_eq!(
            rclone_user_message(
                "validate2FACode failed: HTTP error 400\nIncorrect Verification Code"
            ),
            "That verification code was incorrect. Try signing in again with a new code."
        );
    }

    #[test]
    fn busy_sign_in_port_names_the_open_sign_in() {
        assert_eq!(
            rclone_user_message(PORT_BUSY),
            "Sign-in is already open in the browser. Finish that, then try again."
        );
    }

    #[test]
    fn service_without_browser_sign_in_is_named() {
        assert_eq!(
            rclone_user_message(RECONNECT_UNSUPPORTED),
            "This service doesn't use browser sign-in. Change it from its settings instead."
        );
    }

    #[test]
    fn incomplete_configuration_is_named() {
        // Captured: `lsjson` on an unknown remote and on an unknown service.
        assert_eq!(
            rclone_user_message(
                r#"2026/12/30 21:58:17 CRITICAL: Failed to create file system for "missing:": didn't find section in config file ("missing")"#
            ),
            "This remote is missing from the saved configuration."
        );
        assert_eq!(
            rclone_user_message(
                r#"2026/12/30 21:58:17 CRITICAL: Failed to create file system for "weird:": didn't find backend called "nosuchbackend""#
            ),
            "This remote's service is not supported."
        );
    }

    #[test]
    fn mount_failure_names_the_cause_instead_of_the_daemon() {
        assert_eq!(
            rclone_user_message(MOUNT_NOT_EMPTY),
            r#"failed to mount FUSE fs: "/home/mountlet-test/mnt" is not empty, use --allow-non-empty to mount anyway"#
        );
    }

    #[test]
    fn daemon_status_is_used_if_no_cause_remains() {
        // Captured: the last two lines of `MOUNT_NOT_EMPTY`.
        let (_, status) = MOUNT_NOT_EMPTY.split_once('\n').unwrap();
        assert_eq!(
            rclone_user_message(status),
            "The mount process quit before the drive was available."
        );
    }

    #[test]
    fn mountlet_wording_passes_through() {
        for message in ["The mounted filesystem could not be released", SIGN_IN] {
            assert_eq!(rclone_user_message(message), message);
        }
    }

    #[test]
    fn icloud_listing_after_verification_names_the_obstacle() {
        // Constructed, except for `MISSING_PCS_COOKIES`.
        for (raw, expected) in [
            (MISSING_PCS_COOKIES, "did not grant file access"),
            (
                "requestPCS(iclouddrive): HTTP error 421",
                "did not grant file access",
            ),
            ("Folder listing timed out", "connection dropped"),
            ("trust token expired", "rejected the session"),
            ("directory not found", "could not list your iCloud files"),
        ] {
            let message = icloud_access_message(raw);
            assert!(message.contains(expected), "{raw}: {message}");
            assert!(!message.contains("HTTP error"), "{raw}: {message}");
        }
    }

    #[test]
    fn browser_sign_in_prompt_is_recognized() {
        // Observed.
        assert!(browser_auth_line(
            "NOTICE: If your browser doesn't open automatically go to the following link"
        ));
        assert!(browser_auth_line("Waiting for code...\n"));
        assert!(!browser_auth_line(RETIREMENT_NOTICE));
    }
}
