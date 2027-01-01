//! Which build this is. The values are fixed when the app is compiled.

/// `production` unless the release workflow sets another channel.
pub(crate) const BUILD_CHANNEL: &str = match option_env!("MOUNTLET_BUILD_CHANNEL") {
    Some(channel) => channel,
    None => "production",
};

/// The short commit, or `local` for a build outside GitHub Actions.
pub(crate) fn build_revision() -> &'static str {
    option_env!("GITHUB_SHA")
        .and_then(|revision| revision.get(..7))
        .unwrap_or("local")
}

pub(crate) fn build_id() -> String {
    format!(
        "{}-{BUILD_CHANNEL}-{}",
        env!("CARGO_PKG_VERSION"),
        build_revision()
    )
}
