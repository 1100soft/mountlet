//! Removes secrets from text before it is shown, logged or sent with a report.
//!
//! This is a safety net for text from other programs. Do not rely on it for
//! values that Mountlet handles itself: leave those out in the first place.

/// Hides the value of each `key = value` line whose key sounds like a secret.
///
/// Parts of a key count, so `keyboard = …` is hidden as well. That is acceptable:
/// hiding too much does no harm.
pub(crate) fn redact_config(text: &str) -> String {
    text.lines()
        .map(|line| {
            let Some((key, _)) = line.split_once('=') else {
                return line.to_string();
            };
            if [
                "token", "pass", "password", "secret", "cookie", "key", "bearer", "otp", "trust",
            ]
            .iter()
            .any(|word| key.trim().to_ascii_lowercase().contains(word))
            {
                format!("{} = <redacted>", key.trim())
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Hides license keys, secrets in web addresses and assigned secrets.
pub(crate) fn redact_sensitive_text(text: &str) -> String {
    use std::sync::OnceLock;
    static LICENSE: OnceLock<regex::Regex> = OnceLock::new();
    static ASSIGNMENT: OnceLock<regex::Regex> = OnceLock::new();
    static URL_SECRET: OnceLock<regex::Regex> = OnceLock::new();
    let value = LICENSE
        .get_or_init(|| regex::Regex::new(r"(?i)\bMNT-[A-Z0-9-]{8,}\b").unwrap())
        .replace_all(text, "MNT-[redacted]");
    let value = URL_SECRET
        .get_or_init(|| {
            regex::Regex::new(r"(?i)([?&](?:token|key|secret|password|code)=)[^&\s]+").unwrap()
        })
        .replace_all(&value, "$1[redacted]");
    let value = ASSIGNMENT.get_or_init(|| regex::Regex::new(r#"(?i)\b(token|secret|password|pass|access_key|secret_key|client_secret)\b([\"'\s:=]+)([^\"'\s,;]+)"#).unwrap())
        .replace_all(&value, "$1$2[redacted]");
    redact_config(&value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnostic_redaction_never_leaks_credentials() {
        let source = "[remote]\ntype = drive\ntoken = secret-token\nclient_secret = secret\nuser = visible@example.com\n";
        let redacted = redact_config(source);
        assert!(!redacted.contains("secret-token"));
        assert!(!redacted.contains("client_secret = secret"));
        assert!(redacted.contains("type = drive"));
        assert!(redacted.contains("user = visible@example.com"));
        let arbitrary =
            redact_sensitive_text("MNT-ABCDEFGH token: abc https://x.test/?code=123&safe=yes");
        assert!(!arbitrary.contains("ABCDEFGH"));
        assert!(!arbitrary.contains("token: abc"));
        assert!(!arbitrary.contains("code=123"));
    }
}
