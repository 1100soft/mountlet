# Handoff: iCloud mount reported only "daemon exited with error code 1"

Date: 2026-12-06. Branch: `wip`. Not committed.

## Incident

Mounting an iCloud remote showed this dialog and nothing else:

```
daemon exited with error code 1
```

The running app was `app/src-tauri/target/debug/mountlet`, started 2026-12-03.
It was still the process serving the UI during the investigation.

## What was checked

Both configured iCloud remotes are `iclouddrive` with a saved Apple session
(`cookies` and `trust_token` present, `service` `drive` or `photos`).
`rclone lsd` succeeded for `Personal__iCloud:` and `Photos__iCloud:`. Apple
was not rejecting the session.

`Photos__iCloud` was already mounted at
`~/Mountlet/mounted/Photos__iCloud` by an rclone daemon started 2026-11-25.
The folder listed `PrimarySync`. `Personal__iCloud` was not mounted, and its
mount directory was empty. A direct `rclone mount --daemon` of
`Personal__iCloud:` then succeeded. That mount was left running at
`~/Mountlet/mounted/Personal__iCloud`.

## Cause

The sentence is rclone's daemon parent, not an iCloud error. Mountlet starts
Linux and macOS mounts with `rclone mount --daemon`. When the child dies,
the parent stderr is only:

```
ERROR : Daemon timed out. Failed to terminate daemon pid …: os: process already finished
CRITICAL: Fatal error: daemon exited with error code 1
```

The child's reason is not on that stderr. Reproduced with a non-empty local
mount point: the parent still printed only the wrapper, while `--log-file`
contained `failed to mount FUSE fs: "…" is not empty`.

The iCloud attempt's child log was not kept, so the exact trigger was not
recovered. It was not a missing Apple session. The mount directory for Drive
was empty, and a later mount of the same remote succeeded, so this was a
startup failure whose explanation rclone then replaced with the exit code.

## Change

`toggle_mount` now passes a temporary `--log-file` at ERROR level and, on a
non-zero parent status, returns that log. `rclone_user_message` skips the
daemon-wrapper lines and shows the child line. If the log has only the
wrapper, the dialog says the mount process quit before the drive was
available. The log is unlinked after the parent returns so a healthy daemon
does not keep a growing file. `--daemon` stays; mounts must outlive the app.

Restart the dev app before expecting the new dialog. The December 3 process
does not include this change.

## Do not regress

- Do not drop `--daemon` on Linux or macOS.
- Do not show the wrapper when the child log has a real line.
- Do not leave the mount log linked after the parent returns.
- Keep mount errors on the central redactor before they reach the WebView.
