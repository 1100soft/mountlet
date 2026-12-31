# Desktop remote pairing and sign-in

Accepted decisions from reviewed commits
`b08f0693c81e824e7baa707d998f1c6d4b2a4085` (Group iCloud services and
streamline remote sign-in),
`21a6f14ba292acf0aee8a32d61f29a62d9efee54` (Keep iCloud sign-in errors with
the affected remote), and
`058e50159924370661e7a23fdef0b8ac31e58d06` (Improve remote refresh and website
onboarding and support). Operator setup and OAuth client registration remain in
[app/docs/oauth-clients.md](../app/docs/oauth-clients.md). iCloud recovery steps
are in [app/docs/icloud-troubleshooting.md](../app/docs/icloud-troubleshooting.md).
Regression-sensitive desktop rules remain in
[app/DEVELOPMENT.md](../app/DEVELOPMENT.md). Website support routing remains in
[web/README.md](../web/README.md).

## Accepted decisions

### iCloud Drive and Photos share one account card

**Decision.** One Apple Account owns at most one Drive remote and one Photos
remote as a linked card. Session fields are shared only after Apple verification
succeeds **and** Mountlet can list the signed-in service.

**Rationale.** rclone uses one `iclouddrive` backend with a `service` field.
Users treat iCloud as one account with two views, matching the Google card
model without inventing a second OAuth client. Apple accepting a verification
code does not guarantee Drive or Photos file access, especially under Advanced
Data Protection.

**Owners.** Pairing and session in `app/src-tauri/src/icloud_accounts.rs`
(`icloud_companion`, `share_icloud_session`), sign-in in `sign_in.rs`
(`config_wizard_step`), discovery in `remotes.rs` (`discover_state`); frontend card grouping in `app/src/google_remotes.ts` and
service toggle in `app/src/remote_mount.ts` (`switchService`).

**Invariants.**

- Pair by trimmed case-insensitive `apple_id`, never by card display name.
- Require a unique Drive/Photos opposite for that account; ambiguous duplicates
  stay unpaired and are not merged.
- Synthesize the UI group as `icloud:{driveRemoteId}` on the shared
  `googleGroup` field. Do not persist a separate Mountlet iCloud group key in
  rclone config.
- After a remote has a non-empty `trust_token`, prepare a missing companion
  section (copying `password`, `trust_token`, `cookies`, and `client_id`) or,
  when refreshing an existing companion, overwrite only those session fields
  while preserving the companion's `service` and unrelated settings.
- Startup prepares companions without interactive auth (`refresh_existing =
  false`). Post-wizard success lists the remote root before calling
  `share_icloud_session(..., true)`; a listing failure returns one of
  the iCloud kinds of `Failure` and does not copy the session or clear the sign-in
  prompt.
- Photos mounts remain read-only; Drive listing refresh follows rclone's cache
  defaults.

### Sign-in failures stay with the affected remote

**Decision.** Remotes that need authentication are tracked per remote ID. The
browser pane shows an in-pane Sign-in required layer for the selected remote,
including the last sign-in attempt failure for that remote. Successful auth
emits `remote-authenticated` with the cleared remote IDs (both iCloud services
when linked). Failed interactive sign-in emits `remote-attention` with
`signInAttempt: true`.

**Rationale.** Global toasts and status-only Sign in buttons made it easy to
lose which remote failed, especially when verification succeeded but listing
did not. Keeping the error on the remote preserves recovery context and iCloud
troubleshooting links.

**Owners.** Frontend state in `app/src/remote_state.ts`
(`needSignIn`, `errors`) and `app/src/remote_sign_in.ts`
(`applyRemoteAttention`), overlay in `app/src/sign_in_panel.ts`; event contracts in `app/src/backend.ts`
(`RemoteAttention`, `remote-authenticated`, `remote-attention`).

**Invariants.**

- Folder polling does not refresh a remote that is marked as needing sign-in.
- Clearing sign-in state happens only after successful authentication for that
  remote (and its linked iCloud companion IDs when applicable), not merely after
  dismissing a dialog.
- Credentials never cross into the WebView; only sanitized messages and remote
  IDs do.
- iCloud overlays may offer Open iCloud and a troubleshooting deep link; they
  must not embed passwords, codes, or session cookies.

### Quiet, actionable remote failures

**Decision.** rclone technical logs are reduced to one user-facing result:
either a silent ignore, a single “needs to be signed in” outcome with a Sign in
action, or one plain failure message. Opening a browser for OAuth emits
`browser-auth-started` so the UI can show a top notice while sign-in is in
progress. Native folder/mount attention uses `remote-attention`.

**Rationale.** Shared-client retirement notices and rclone usage chrome are not
decisions the user can act on in Mountlet. Sign-in recovery must be obvious for
OAuth providers and iCloud without dumping reconnect command text into the
browser status line.

**Owners.** Classification and wording in
`app/src-tauri/src/rclone_messages.rs` (`Failure`); OAuth membership in
`app/src/remote_auth.ts`; stream capture in
`app/src-tauri/src/rclone_process.rs` (`capture_rclone`); UI wiring in `app/src/remote_sign_in.ts`,
`app/src/dialogs.ts`, and `app/src/backend.ts`.

**Invariants.**

- Every command that runs rclone sends a typed `Failure` for its errors
  (`kind` and `message`). Code reacts to the kind and never to the wording.
- The last error that rclone prints decides. Earlier ones can come from attempts
  that rclone repeated successfully.
- An error that Mountlet does not recognize gets a general message that points to
  **Show rclone output**. rclone's own words go to that log only.
- Mountlet's own messages are never classified.
- Shared Google client retirement notices alone produce no toast or status
  error.
- rclone waits for the browser without an end, and does not notice an error page
  or a closed one. The notice therefore has **Cancel sign-in**, quitting ends the
  wait, and a new sign-in ends one that still waits, also from an earlier run of
  Mountlet (not on Windows, where the owner of the port is unknown). A canceled
  sign-in shows no error.
- Port `53682` in use by another program is reported as such. Mountlet does not
  end processes that it did not start.
- Sign-in actions are offered for OAuth providers and `iclouddrive` only.
- Treat invalid global session and missing `X-APPLE-WEBAUTH-TOKEN` as sign-in
  required. Incorrect verification codes stay non-sign-in actionable messages.
  Generic HTTP/body dumps collapse to a retryable cloud-service failure unless
  they name a known cause.
- Lost connections and timeouts map to an interrupted-connection message rather
  than a raw OS error, also when the same line advises a new sign-in.
- Prefer the rclone mount child's ERROR/CRITICAL log over the daemon parent's
  “daemon exited with error code …” wrapper. Strip wrapper-only lines when a
  real cause is present; otherwise show that the mount process quit before the
  drive was available.

### Folder listings refresh without remounting

**Decision.** `list_folder` returns the cached snapshot immediately and, unless
`cachedOnly` is set, starts at most one in-flight rclone refresh per
`(remoteId, path)`. Periodic browser polling uses the live path (not
`cachedOnly`) and surfaces refresh failures on that remote. Manual invalidation
drops the in-memory snapshot; on Linux it also sends `SIGHUP` to the unique
matching `rclone mount` daemon so the VFS directory cache clears without
remounting.

**Rationale.** Selection and paint must stay on cached immutable snapshots.
Background refresh and Linux mount-cache hints keep the integrated browser and
native mounts coherent without a hosted push relay or remount.

**Owners.** Rust `list_folder` and `invalidate_folder` in `folders.rs`, and
`signal_mount` in `mounts.rs`; frontend
`listFolder`/`invalidateFolder` in `app/src/backend.ts` and polling in
`app/src/browser_navigation.ts`. Linux/macOS daemon mount logging invariants live in
[app/DEVELOPMENT.md](../app/DEVELOPMENT.md).

**Invariants.**

- Foreground selection and `cachedOnly` loads must not wait on rclone.
- Concurrent refreshes for the same folder key are coalesced through
  `folder_refreshes`.
- `SIGHUP` is Linux-only, best-effort, and targets one matching mount process
  for that remote source and mount path; ambiguous matches do nothing.
- Cross-platform private rclone RC `vfs/forget` remains a future option, not
  the current contract.

### Local desktop builds may embed OAuth clients from `.dev.vars`

**Decision.** `app/src-tauri/build.rs` embeds the twelve `MOUNTLET_*_CLIENT_ID`
/ `*_SECRET` names from the gitignored repo-root `.dev.vars` when those
variables are unset or empty in the process environment. A non-empty exported
variable always wins. CI release embeds continue to come from repository
secrets.

**Rationale.** Local `tauri dev` / `tauri build` need the same registration
names as Actions without requiring developers to export twelve variables for
every shell.

**Owners.** `app/src-tauri/build.rs`; documented operator steps in
`app/docs/oauth-clients.md`; example keys in `.dev.vars.example` and
`web/tools/create-local-env.mjs`.

**Invariants.** Only the known OAuth variable names are read from `.dev.vars`.
Values with newlines are rejected. Editing the file does not change a running
binary; rebuild to pick up changes.

### Google account settings keep service details under Advanced

**Decision.** The shared Google account form keeps name, account, sign-in
method, auto-mount, and client category at the top level. Drive and Photos
paths, flags, and per-service client overrides live under Advanced options.

**Rationale.** The ordinary account controls are shared; service-specific paths
and overrides are secondary and were crowding the primary form.

**Owners.** `app/src/google_account_dialog.ts`; smoke coverage in
`app/src/remote_dialog_smoke.ts`; release checklist in `app/docs/RELEASE.md`.

## Findings (not decisions)

Service-specific iCloud Drive/Photos icons are presentation only and do not
change remote identity or pairing rules.

## Verification

Cargo accepts one positional test-name filter per invocation, so run the Rust
checks separately.

```bash
(cd app && npm test)
cargo test --locked --manifest-path app/src-tauri/Cargo.toml \
  rclone_messages
cargo test --locked --manifest-path app/src-tauri/Cargo.toml \
  icloud_companion_keeps_its_service_and_settings_when_session_changes
```

Release sign-in and Google/iCloud card checks:
[app/docs/RELEASE.md](../app/docs/RELEASE.md). Operator recovery notes:
[app/docs/icloud-troubleshooting.md](../app/docs/icloud-troubleshooting.md).

## Deferred proposal: Google Drive push notifications

**Status.** Deferred. Not an accepted implementation decision.

Google Drive `changes.watch` to a public HTTPS relay remains a candidate for
later review. A relay would only carry invalidation hints; the desktop client
would keep Drive credentials locally, catch up with its page token, and
invalidate browser and mount caches. Notifications may be duplicated, delayed,
or missed, so reconnect catch-up and periodic reconciliation would still be
required.

**Architect disposition.** Keep the accepted local refresh model above. Do not
introduce a hosted Google push relay until channel registration/renewal,
channel-ID and secret validation, account isolation, reconnect catch-up, and
the privacy/cost trade-off versus polling are designed and accepted in a
follow-up review. Other providers need separate assessment. A private
authenticated rclone RC `vfs/forget` path may be considered later for
cross-platform targeted invalidation; Linux `SIGHUP` already covers on-demand
mount directory-cache clears without remounting.

## Deferred work preserved elsewhere

- Direct-download Authenticode/Developer ID signing and notarization remain
  future release work in [app/docs/RELEASE.md](../app/docs/RELEASE.md); not
  accepted as current publication requirements.
