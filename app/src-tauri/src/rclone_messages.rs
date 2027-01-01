//! Turns the output of a failed rclone command into a [`Failure`]: what went
//! wrong, and the one sentence that a person sees.
//!
//! Every command passes rclone's errors through here before they reach the WebView. The
//! raw text belongs in the rclone log, which **Show rclone output** displays.
//!
//! Code that reacts to a failure uses its [`FailureKind`], never its wording. All
//! wording is in [`FailureKind::message`].
//!
//! These functions only map text to values. Keep them free of state, files and
//! processes, so that every message can be tested with a literal.

use serde::{ser::SerializeStruct, Serialize, Serializer};

/// Why an operation failed. The frontend receives `{ kind, message }`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    /// `output` is rclone's own text. It is for the log and is never sent.
    Rclone { kind: FailureKind, output: String },
    /// A sentence that Mountlet wrote itself, so nothing has to be recognized.
    Mountlet(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum FailureKind {
    SignInRequired,
    WrongVerificationCode,
    SignInPortBusy,
    /// By the person, or by starting another sign-in. The page shows nothing.
    SignInCanceled,
    SignInRefused,
    OauthClientRejected,
    BrowserSignInUnsupported,
    ConnectionInterrupted,
    TimedOut,
    TooManyRequests,
    GooglePhotosQuota,
    ApiDisabled,
    ServiceError,
    ServiceTypeMissing,
    RemoteNotConfigured,
    ServiceNotSupported,
    NotFound,
    PermissionDenied,
    StorageFull,
    MountFolderNotEmpty,
    MountSupportMissing,
    MountProcessEnded,
    IcloudConnectionDropped,
    IcloudAccessNotGranted,
    IcloudSessionRejected,
    IcloudFilesUnavailable,
    /// The output holds only information that asks for no decision.
    OnlyNotices,
    NoOutput,
    Unrecognized,
}

impl FailureKind {
    fn message(self) -> &'static str {
        match self {
            Self::SignInRequired => "This remote needs to be signed in.",
            Self::WrongVerificationCode => "That verification code was incorrect. Try signing in again with a new code.",
            Self::SignInPortBusy => "Another program is using port 53682, which is needed for signing in. Close that program, then try again.",
            Self::SignInCanceled => "The sign-in was canceled.",
            Self::SignInRefused => "The sign-in in the browser was canceled or refused. Try again, and allow the access that is asked for.",
            Self::OauthClientRejected => "The cloud service doesn't accept this remote's OAuth client. Check the client in settings.",
            Self::BrowserSignInUnsupported => "This service doesn't use browser sign-in. Change it from its settings instead.",
            Self::ConnectionInterrupted => "The connection to the cloud service was interrupted. Check your network and try again.",
            Self::TimedOut => "The cloud service took too long to answer. Check your network and try again.",
            Self::TooManyRequests => "The cloud service is limiting requests at the moment. Wait a few minutes, then try again.",
            Self::GooglePhotosQuota => "Google Photos API request quota is exhausted. Google resets the quota daily; try again after the reset or raise the Photos Library API quota for this OAuth client.",
            Self::ApiDisabled => "The Google project of this remote's OAuth client doesn't have the required API turned on. Turn it on in Google Cloud, or choose another client in settings.",
            Self::ServiceError => "The cloud service couldn't complete the request. Try again.",
            Self::ServiceTypeMissing => "This remote has no service type, so it can't be signed in again.",
            Self::RemoteNotConfigured => "This remote is missing from the saved configuration.",
            Self::ServiceNotSupported => "This remote's service is not supported.",
            Self::NotFound => "The file or folder was not found. It may have been moved or deleted.",
            Self::PermissionDenied => "Access was denied. Check the permissions of the file or folder.",
            Self::StorageFull => "There is not enough free space.",
            Self::MountFolderNotEmpty => "The mount folder is not empty. Move its files elsewhere, then mount again.",
            Self::MountSupportMissing => "The system component for mounting drives is missing. See Show rclone output for details.",
            Self::MountProcessEnded => "The mount process quit before the drive was available.",
            Self::IcloudConnectionDropped => "Apple accepted the verification code, but the connection dropped while checking file access. Check your connection and try again.",
            Self::IcloudAccessNotGranted => "Apple accepted verification but did not grant file access. Open iCloud.com, open the affected service, and approve any access request on your trusted device before retrying.",
            Self::IcloudSessionRejected => "Apple accepted verification but rejected the session when Mountlet tried to open your files. Check that the same service opens on iCloud.com before trying again.",
            Self::IcloudFilesUnavailable => "Apple verification finished, but Mountlet could not list your iCloud files. Check that the same service opens on iCloud.com before trying again.",
            Self::OnlyNotices | Self::NoOutput => "rclone stopped without giving a reason. Try again.",
            Self::Unrecognized => "rclone reported a problem that Mountlet doesn't recognize. See Show rclone output for details.",
        }
    }
}

/// Lower-case text that identifies a kind.
///
/// The first match wins. The order matters where a comment says so.
const MARKERS: &[(FailureKind, &[&str])] = &[
    // Before the sign-in markers: rclone can advise a new sign-in here, which
    // would need the same connection.
    (
        FailureKind::ConnectionInterrupted,
        &[
            "connection reset by peer",
            "connection refused",
            "network is unreachable",
            "unexpected eof",
            "no such host",
            "no route to host",
            "i/o timeout",
            "handshake timeout",
            "context deadline exceeded",
            "temporary failure in name resolution",
            // Windows words these errors in its own way.
            "forcibly closed by the remote host",
            "actively refused it",
        ],
    ),
    // Before the sign-in markers: a new sign-in would use the same client.
    (
        FailureKind::OauthClientRejected,
        &["invalid_client", "unauthorized_client", "deleted_client"],
    ),
    // The page of the service sent the browser back without a permission.
    (
        FailureKind::SignInRefused,
        &["no code returned by remote server"],
    ),
    // The saved session is missing, expired or refused.
    (
        FailureKind::SignInRequired,
        &[
            "empty token",
            "rclone config reconnect",
            "invalid_grant",
            "unauthorized",
            "unauthorised",
            "login required",
            "token expired",
            "token invalid",
            "invalid token",
            "expired token",
            "invalid access token",
            "expired access token",
            "invalid refresh token",
            "expired refresh token",
            "invalid trust token",
            "expired trust token",
            "invalid icloud trust token",
            "expired icloud trust token",
            "invalid credentials",
            "invalidcredentials",
            "invalid global session",
            WEB_AUTH_COOKIE,
            "interaction_required",
            "authentication required",
            "authentication is required",
            // The person left out a permission, or the service has changed them since.
            "insufficient authentication scopes",
        ],
    ),
    // Mountlet ends its own waiting sign-ins first, so this is another program.
    (
        FailureKind::SignInPortBusy,
        &[
            "address already in use",
            "only one usage of each socket address",
        ],
    ),
    (
        FailureKind::BrowserSignInUnsupported,
        &["doesn't support reconnect", "does not support reconnect"],
    ),
    (
        FailureKind::ServiceTypeMissing,
        &["couldn't find type field", "could not find type field"],
    ),
    (
        FailureKind::RemoteNotConfigured,
        &["didn't find section", "did not find section"],
    ),
    (
        FailureKind::ServiceNotSupported,
        &["couldn't find backend", "didn't find backend"],
    ),
    (FailureKind::ApiDisabled, &["accessnotconfigured"]),
    (
        FailureKind::TooManyRequests,
        &[
            "ratelimitexceeded",
            "resource_exhausted",
            "quota exceeded",
            "too many requests",
        ],
    ),
    (
        FailureKind::StorageFull,
        &[
            "no space left on device",
            "not enough space on the disk",
            "storagequotaexceeded",
        ],
    ),
    (FailureKind::MountFolderNotEmpty, &["is not empty, use"]),
    // Before `NotFound`: a missing program is also a file that was not found.
    (
        FailureKind::MountSupportMissing,
        &[
            "executable file not found",
            "fuse device not found",
            "cannot find fuse",
            "cannot find winfsp",
        ],
    ),
    (
        FailureKind::NotFound,
        &[
            "directory not found",
            "object not found",
            "file not found",
            "no such file or directory",
            "cannot find the file specified",
            "cannot find the path specified",
        ],
    ),
    (
        FailureKind::PermissionDenied,
        &[
            "permission denied",
            "access is denied",
            "insufficientpermissions",
            "insufficientfilepermissions",
            ", forbidden",
        ],
    ),
    // Last: the web response can name one of the causes above.
    (
        FailureKind::ServiceError,
        &[
            "http error",
            "returned body:",
            "validate2facode",
            "requestpcs(",
        ],
    ),
];

const WEB_AUTH_COOKIE: &str = "missing x-apple-webauth-token cookie";

fn contains_any(text: &str, markers: &[&str]) -> bool {
    markers.iter().any(|marker| text.contains(marker))
}

impl Failure {
    /// Classifies the output of a failed rclone command.
    ///
    /// Only the last error decides, because rclone states the final cause last.
    /// Errors before it can come from attempts that rclone repeated successfully.
    pub(crate) fn from_rclone(output: impl Into<String>) -> Self {
        let output = output.into();
        let records = records(&output);
        let cause = records
            .iter()
            .filter(|record| !is_notice(record))
            .map(|record| without_log_prefix(record))
            .rfind(|message| !message.is_empty() && !is_daemon_status(message));
        let kind = if let Some(message) = cause {
            recognize(message)
        } else if records.iter().any(|record| is_daemon_status(record)) {
            FailureKind::MountProcessEnded
        } else if records.is_empty() {
            FailureKind::NoOutput
        } else {
            FailureKind::OnlyNotices
        };
        Self::Rclone { kind, output }
    }

    /// `None` for Mountlet's own messages.
    pub(crate) fn kind(&self) -> Option<FailureKind> {
        match self {
            Self::Rclone { kind, .. } => Some(*kind),
            Self::Mountlet(_) => None,
        }
    }

    pub(crate) fn message(&self) -> &str {
        match self {
            Self::Rclone { kind, .. } => kind.message(),
            Self::Mountlet(message) => message,
        }
    }

    /// The most detailed text, for the rclone log.
    pub(crate) fn log_text(&self) -> &str {
        match self {
            Self::Rclone { output, .. } => output,
            Self::Mountlet(message) => message,
        }
    }

    /// Explains why files are unavailable although Apple accepted the sign-in.
    ///
    /// Only for the listing that follows a successful iCloud verification. The
    /// person has just entered a code, so "sign in again" would be misleading.
    pub(crate) fn after_icloud_verification(self) -> Self {
        let output = self.log_text().to_string();
        // PCS is the extra approval of Advanced Data Protection. It is given on a
        // trusted device, not with the verification code.
        let needs_approval = contains_any(
            &output.to_ascii_lowercase(),
            &["requestpcs", "missing pcs cookies", WEB_AUTH_COOKIE],
        );
        let kind = match self.kind() {
            Some(FailureKind::ConnectionInterrupted | FailureKind::TimedOut) => {
                FailureKind::IcloudConnectionDropped
            }
            _ if needs_approval => FailureKind::IcloudAccessNotGranted,
            Some(FailureKind::SignInRequired) => FailureKind::IcloudSessionRejected,
            _ => FailureKind::IcloudFilesUnavailable,
        };
        Self::Rclone { kind, output }
    }
}

/// For errors of Mountlet itself. Pass rclone's text to [`Failure::from_rclone`].
impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::Mountlet(message)
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        Self::Mountlet(message.into())
    }
}

impl Serialize for Failure {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut value = serializer.serialize_struct("Failure", 2)?;
        value.serialize_field("kind", &self.kind())?;
        value.serialize_field("message", self.message())?;
        value.end()
    }
}

fn recognize(message: &str) -> FailureKind {
    let text = message.to_ascii_lowercase();
    // -21669 is Apple's code for a wrong two-factor code.
    if text.contains("incorrect verification code")
        || (text.contains("validate2facode") && text.contains("-21669"))
    {
        return FailureKind::WrongVerificationCode;
    }
    MARKERS
        .iter()
        .find(|(_, markers)| contains_any(&text, markers))
        .map_or(FailureKind::Unrecognized, |(kind, _)| *kind)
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

#[cfg(test)]
mod tests {
    //! Where each rclone text comes from:
    //!
    //! - *Captured*: rclone v1.75.0 in the isolated runner, without a network.
    //! - *Reported*: a public post on forum.rclone.org, named by its topic number,
    //!   with names, addresses and long URLs shortened.
    //! - *Observed*: seen in Mountlet by a developer. The exact output was not kept.
    //! - *Constructed*: written for the test, because no real text was available.

    use super::{FailureKind::*, *};

    fn kind(output: &str) -> FailureKind {
        Failure::from_rclone(output).kind().unwrap()
    }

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
    fn padded_level_is_recognized() {
        // Constructed: rclone pads INFO and DEBUG as well as ERROR.
        for (level, expected) in [("INFO  ", OnlyNotices), ("ERROR ", PermissionDenied)] {
            assert_eq!(
                kind(&format!("{level}: a.txt: permission denied")),
                expected
            );
        }
    }

    /// Captured: `lsjson` on a folder that does not exist.
    const FOLDER_MISSING: &str = "2026/12/30 21:58:17 ERROR : error listing: directory not found
2026/12/30 21:58:17 NOTICE: Failed to lsjson with 2 errors: last error was: error in ListJSON: directory not found";

    #[test]
    fn failure_at_notice_level_is_reported() {
        // The line that rclone ends with, also when it logged no error before.
        assert_eq!(kind(FOLDER_MISSING.lines().last().unwrap()), NotFound);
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
        // The reason is on the last line, and the level on the first.
        assert_eq!(kind(API_DISABLED), ApiDisabled);
        assert_eq!(
            kind(&API_DISABLED.replace("ERROR :", "DEBUG :")),
            OnlyNotices
        );
    }

    #[test]
    fn command_help_is_never_the_cause() {
        assert_eq!(kind(UNKNOWN_FLAG), Unrecognized);
        // Help about signing in is not a request to sign in.
        let (_, help) = RECONNECT_UNSUPPORTED.split_once('\n').unwrap();
        let help = &help[..help.find("2026/").unwrap()];
        assert_eq!(kind(help), NoOutput);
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
            for (last, expected) in [
                (EMPTY_TOKEN, SignInRequired),
                (COPY_DENIED, PermissionDenied),
                (UNKNOWN_FLAG, Unrecognized),
            ] {
                assert_eq!(kind(&format!("{recovered}\n{last}")), expected);
            }
        }
    }

    #[test]
    fn earlier_web_response_does_not_hide_the_final_cause() {
        assert_eq!(
            kind(&format!("{MISSING_PCS_COOKIES}\n{COPY_DENIED}")),
            PermissionDenied
        );
    }

    #[test]
    fn debug_line_about_a_token_does_not_ask_for_sign_in() {
        // Reported: topic 30314. rclone then asks for a new token by itself.
        let ignored = "2022/04/20 20:48:03 DEBUG : GoogleDrive: Loaded invalid token from config file - ignoring";
        assert_eq!(kind(&format!("{ignored}\n{FOLDER_MISSING}")), NotFound);
    }

    #[test]
    fn lost_connection_wins_over_sign_in_advice_in_the_same_record() {
        // Constructed: signing in would need the same connection.
        assert_eq!(
            kind(
                r#"2026/12/30 21:58:16 CRITICAL: couldn't fetch token - maybe it has expired? - refresh with "rclone config reconnect x:": dial tcp: connection refused"#
            ),
            ConnectionInterrupted
        );
    }

    #[test]
    fn missing_token_asks_for_sign_in() {
        assert_eq!(kind(EMPTY_TOKEN), SignInRequired);
    }

    #[test]
    fn records_joined_without_a_line_break_are_separated() {
        assert_eq!(kind(&EMPTY_TOKEN.replace('\n', " ")), SignInRequired);
    }

    #[test]
    fn output_without_an_error_is_told_apart() {
        assert_eq!(kind(RETIREMENT_NOTICE), OnlyNotices);
        assert_eq!(kind(" \n"), NoOutput);
    }

    #[test]
    fn revoked_token_asks_for_sign_in() {
        assert_eq!(kind(REVOKED_TOKEN), SignInRequired);
    }

    #[test]
    fn rejected_icloud_session_asks_for_sign_in() {
        // Observed.
        for raw in [
            r#"ERROR : error listing: HTTP error 421 (421 Misdirected Request) returned body: "{\"reason\":\"Invalid global session\",\"error\":2}""#,
            "requestPCS(iclouddrive): Missing X-APPLE-WEBAUTH-TOKEN cookie",
        ] {
            assert_eq!(kind(raw), SignInRequired, "{raw}");
        }
    }

    #[test]
    fn missing_icloud_trust_token_asks_for_sign_in() {
        // Captured: `lsjson` on an iCloud remote that was never signed in.
        assert_eq!(
            kind(
                r#"2026/12/30 21:58:17 CRITICAL: Failed to create file system for "icl:": missing icloud trust token: try refreshing it with "rclone config reconnect icl:""#
            ),
            SignInRequired
        );
    }

    #[test]
    fn service_response_is_not_shown() {
        assert_eq!(kind(MISSING_PCS_COOKIES), ServiceError);
        // Constructed: a status without a reason does not ask for sign-in.
        assert_eq!(
            kind("ERROR : HTTP error 421 (421 Misdirected Request)"),
            ServiceError
        );
    }

    #[test]
    fn lost_connection_is_not_a_sign_in_problem() {
        assert_eq!(kind(OFFLINE), ConnectionInterrupted);
        // Observed.
        assert_eq!(
            kind("authSRPInit: Post https://idmsa.apple.com: connection reset by peer"),
            ConnectionInterrupted
        );
    }

    #[test]
    fn wrong_verification_code_is_named() {
        // Observed.
        assert_eq!(
            kind("validate2FACode failed: HTTP error 400\nIncorrect Verification Code"),
            WrongVerificationCode
        );
    }

    #[test]
    fn busy_sign_in_port_is_named() {
        assert_eq!(kind(PORT_BUSY), SignInPortBusy);
    }

    #[test]
    fn refused_browser_sign_in_is_named() {
        // Captured, with the answer that a service sends for each reason.
        for reason in [": access_denied", ": admin_policy_enforced", ""] {
            let output = PORT_BUSY.replace(
                "failed to start auth webserver: listen tcp 127.0.0.1:53682: bind: address already in use",
                &format!("Error: Auth Error\nCode: \"\"\nDescription: No code returned by remote server{reason}\nHelp: "),
            );
            assert_eq!(kind(&output), SignInRefused);
        }
    }

    #[test]
    fn rejected_oauth_client_does_not_ask_for_a_new_sign_in() {
        // Constructed from the error format of rclone's OAuth library.
        assert_eq!(
            kind(r#"Error: failed to get token: oauth2: "invalid_client" "Unauthorized""#),
            OauthClientRejected
        );
    }

    #[test]
    fn missing_permission_needs_a_new_sign_in() {
        // Observed in the log of a Google Photos drive.
        assert_eq!(
            kind("2026/12/30 01:31:37 ERROR : IO error: couldn't list files: Request had insufficient authentication scopes. (403 PERMISSION_DENIED)"),
            SignInRequired
        );
    }

    #[test]
    fn service_without_browser_sign_in_is_named() {
        assert_eq!(kind(RECONNECT_UNSUPPORTED), BrowserSignInUnsupported);
    }

    #[test]
    fn incomplete_configuration_is_named() {
        // Captured: `lsjson` on an unknown remote and on an unknown service.
        assert_eq!(
            kind(
                r#"2026/12/30 21:58:17 CRITICAL: Failed to create file system for "missing:": didn't find section in config file ("missing")"#
            ),
            RemoteNotConfigured
        );
        assert_eq!(
            kind(
                r#"2026/12/30 21:58:17 CRITICAL: Failed to create file system for "weird:": didn't find backend called "nosuchbackend""#
            ),
            ServiceNotSupported
        );
    }

    #[test]
    fn mount_failure_names_the_cause_instead_of_the_daemon() {
        assert_eq!(kind(MOUNT_NOT_EMPTY), MountFolderNotEmpty);
    }

    #[test]
    fn daemon_status_is_used_if_no_cause_remains() {
        // Captured: the last two lines of `MOUNT_NOT_EMPTY`.
        let (_, status) = MOUNT_NOT_EMPTY.split_once('\n').unwrap();
        assert_eq!(kind(status), MountProcessEnded);
    }

    #[test]
    fn mountlet_wording_is_never_classified() {
        let failure = Failure::from("permission denied: unauthorized");
        assert_eq!(failure.kind(), None);
        assert_eq!(failure.message(), "permission denied: unauthorized");
    }

    #[test]
    fn missing_mount_support_is_not_a_missing_file() {
        // Captured: `mount` without `fusermount3`.
        assert_eq!(
            kind(
                r#"2026/12/30 22:01:45 CRITICAL: Fatal error: failed to mount FUSE fs: fusermount: exec: "fusermount3": executable file not found in $PATH"#
            ),
            MountSupportMissing
        );
    }

    #[test]
    fn web_response_can_name_the_cause() {
        // Constructed.
        assert_eq!(
            kind(r#"ERROR : HTTP error 429 (429 Too Many Requests) returned body: "{}""#),
            TooManyRequests
        );
    }

    #[test]
    fn limits_of_the_service_are_named() {
        // Reported: topic 11054.
        assert_eq!(
            kind("2019/07/29 15:02:23 Failed to copy with 2 errors: last error was: googleapi: Error 403: Forbidden, forbidden"),
            PermissionDenied
        );
        // Constructed.
        assert_eq!(
            kind("ERROR : googleapi: Error 403: User Rate Limit Exceeded., userRateLimitExceeded"),
            TooManyRequests
        );
        assert_eq!(
            kind("ERROR : a.txt: Failed to copy: write /home/x/a.txt: no space left on device"),
            StorageFull
        );
    }

    #[test]
    fn frontend_receives_the_kind_and_the_wording_only() {
        // `scripts/test-remote-auth.mjs` reads the same shape.
        assert_eq!(
            serde_json::to_string(&Failure::from_rclone(EMPTY_TOKEN)).unwrap(),
            r#"{"kind":"signInRequired","message":"This remote needs to be signed in."}"#
        );
        assert_eq!(
            serde_json::to_string(&Failure::from("Remote not found")).unwrap(),
            r#"{"kind":null,"message":"Remote not found"}"#
        );
        // rclone's own words can contain private data.
        let unknown = Failure::from_rclone(UNKNOWN_FLAG);
        assert!(!serde_json::to_string(&unknown).unwrap().contains("badflag"));
        assert_eq!(unknown.log_text(), UNKNOWN_FLAG);
    }

    #[test]
    fn every_marker_is_lower_case_and_listed_once() {
        let all = MARKERS
            .iter()
            .flat_map(|(_, markers)| *markers)
            .collect::<Vec<_>>();
        for (index, marker) in all.iter().enumerate() {
            assert_eq!(**marker, marker.to_ascii_lowercase());
            assert!(!all[..index].contains(marker), "{marker}");
        }
    }

    #[test]
    fn icloud_listing_after_verification_names_the_obstacle() {
        // Constructed, except for `MISSING_PCS_COOKIES` and `OFFLINE`.
        for (raw, expected) in [
            (MISSING_PCS_COOKIES, IcloudAccessNotGranted),
            (
                "requestPCS(iclouddrive): Missing X-APPLE-WEBAUTH-TOKEN cookie",
                IcloudAccessNotGranted,
            ),
            (OFFLINE, IcloudConnectionDropped),
            ("trust token expired", IcloudSessionRejected),
            ("directory not found", IcloudFilesUnavailable),
        ] {
            let failure = Failure::from_rclone(raw).after_icloud_verification();
            assert_eq!(failure.kind(), Some(expected), "{raw}");
            assert_eq!(failure.log_text(), raw);
        }
        let timed_out = Failure::Rclone {
            kind: TimedOut,
            output: String::new(),
        };
        assert_eq!(
            timed_out.after_icloud_verification().kind(),
            Some(IcloudConnectionDropped)
        );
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
