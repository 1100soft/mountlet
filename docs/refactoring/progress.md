# Refactoring progress

Rules and module descriptions are in the [plan](README.md). Keep entries to 15 lines. Details belong in the commit.

**Next step:** start M01 with the IPC contract check, and add it to `app/scripts/gate.mjs`.

| Module | Status | Commit |
| --- | --- | --- |
| M00 | Verified | The commit that adds `app/scripts/gate.mjs` |
| M01–M20 | Not started | |

Status is one of: not started, in progress, verified, integrated.

## Decisions

- 30 December 2026: worktree, local commits, gate pushes and Cerberus handling agreed. See the
  [working agreement](README.md#2-working-agreement).

## M00, verified, 30 December 2026

Changed: added `app/scripts/gate.mjs`, `run-isolated.mjs` and `stand-in-compiler.sh`. No app code changed.
Checks: full gate passes: 44 Rust tests (5 ignored), Clippy for Linux, Windows and macOS, frontend build and tests,
isolated smoke with 16 checks. The smoke ran beside the live app; both real mounts and their processes were unchanged.
Inserted faults: Windows-only, macOS-only and frontend startup errors each failed only their own step. The runner
refused to start with a visible home, FUSE mount, FUSE device or network.
Not run: Windows and macOS builds, tests and launches (platform gate 1).
Bugs: open, minor: `png` is an unused dependency on macOS (`app/src-tauri/Cargo.toml:38`).
Note: a failed frontend smoke check gives no reason, only a timeout after 45 s. Improve this in M18.
Cost: about 30 seconds for a repeat run, 5 minutes for the first. The worktree `target` folder is about 17 GB.
Next: M01.

## Entry format

```text
## MNN, status, date
Changed: what moved, and to which file
Checks: commands and results, including failures and checks not run
Bugs: fixed (commit) or open (file, line, evidence)
Not yet observed: behavior you still need to try in the app
Next: exact next step
```

## Navigation baseline

Recorded in M00 at `ddf9ff8`, repeated in M20. *Relevant* counts the lines of the functions that answer the question.
*To search* counts the lines of the files that contain them.

| Task | Files | Relevant | To search | Where |
| --- | --- | --- | --- | --- |
| 1. Why does a remote ask for sign-in again? | 4 | 278 | 14,225 | `remote_auth.ts`, five functions in `main.ts`, `backend.ts`, `reauthenticate_remote` |
| 2. Where is the window placed after a tray click? | 2 | 454 | 10,524 | `linux_tray.rs`, `show_window_stack`, `cache_tray_anchor`, `anchored_popup_position`, `layout_windows` |
| 3. What decides whether an offline file is in conflict? | 1 | 224 | 10,095 | `sync_offline`, `resolve_offline_conflict`, `update_offline_baseline`, `cloud_snapshot_path` |
| 4. Where is a new provider field added and saved? | 4 | 845 | 14,788 | `openAddRemoteDialog`, `backend.ts`, `save_remote_config`, `create_remote`, and field lists in `main.ts` and `lib.rs` |
| 5. What happens when Mount all is chosen? | 3 | 285 | 14,127 | `setAllMounted`, `changeRemoteMount`, `backend.ts`, `toggle_mount` |
