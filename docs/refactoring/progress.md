# Refactoring progress

Rules and module descriptions are in the [plan](README.md). Keep entries to 15 lines. Details belong in the commit.

**Next step:** all modules are done. The user tries [section 7](README.md#7-what-you-check-yourself), and then decides
when `wip` takes the branch.

| Module | Status | Commit |
| --- | --- | --- |
| M00 | Verified | The commit that adds `app/scripts/gate.mjs` |
| M01 | Verified | The commit that adds `app/scripts/test-preview.mjs` |
| M02 | Verified | The commit that adds `rclone_messages.rs`, and the six that follow it |
| M03 | Verified | The commit that adds `app_state.rs` |
| M04 | Verified | The commit that adds `app_settings.rs`, and the fixes after it |
| M05 | Verified | The commit that adds `sign_in.rs`, and the fix after it |
| M06 | Verified | The commit that adds `remotes.rs`, and the fixes after it |
| M07 | Verified | The commit that adds `notices.rs`, and the fixes after it |
| M08 | Verified | The commit that adds `folders.rs`, and the fixes after it |
| M09 | Verified | The commit that adds `offline_manifest.rs`, and the fixes after it |
| M10 | Verified | The commit that adds `mounts.rs`, and the fixes after it |
| M11 | Verified | The commit that adds `windows.rs` |
| M12 | Verified | The commit that adds `tray.rs`, and the fixes after it |
| M13 | Verified | The commit that adds `browser_state.ts` |
| M14 | Verified | The commit that adds `license_dialog.ts`, and the fix after it |
| M15 | Verified | The commit that adds `browser_pane.ts` |
| M16 | Verified | The commit that adds `remote_list.ts` |
| M17 | Verified | The commit that adds `focus.ts` |
| M18 | Verified | The commit that adds `startup.ts` |
| M19 | Verified | The commit that adds `provider_fields.ts` |
| M20 | Verified | The commit that adds `report.md`, and those before it since M19 |

Status is one of: not started, in progress, verified, integrated.

## Decisions

- 30 December 2026: worktree, local commits, gate pushes and Cerberus handling agreed. See the
  [working agreement](README.md#2-working-agreement).
- 30 December 2026, after a review of M02: obvious, uncomplicated bugs may be fixed when found. rclone errors get a
  typed failure, which changes some error values and texts. See [the plan](README.md#5-how-each-module-is-done).

## M00, verified, 30 December 2026

Changed: added `app/scripts/gate.mjs`, `run-isolated.mjs` and `stand-in-compiler.sh`. No app code changed.
Checks: full gate passes: 44 Rust tests (5 ignored), Clippy for Linux, Windows and macOS, frontend build and tests,
isolated smoke with 16 checks. The smoke ran beside the live app; both real mounts and their processes were unchanged.
Inserted faults: Windows-only, macOS-only and frontend startup errors each failed only their own step. The runner
refused to start with a visible home, FUSE mount, FUSE device or network.
Not run: Windows and macOS builds, tests and launches (platform gate 1).
Bugs: one open, minor: number 6 in [Open bugs](#open-bugs).
Note: a failed frontend smoke check gives no reason, only a timeout after 45 s. Improve this in M18.
Cost: about 30 seconds for a repeat run, 5 minutes for the first. The worktree `target` folder is about 17 GB.
Next: M01.

## M01, verified, 30 December 2026

Changed: added `test-ipc-contract.mjs` (part of `npm test`), `test-preview.mjs` (Chrome, 16 scenarios, both window
modes) and `characterization_tests.rs` (7 tests for file formats and placement). App code is unchanged.
Checks: full gate passes, 51 Rust tests (5 ignored). Preview checks passed 15 of 15 runs with all cores busy.
Inserted faults: 5 IPC, 7 Rust and 13 frontend faults were each caught; the unmodified control passed.
Limits: two early preview runs under heavy load found an empty page at startup. The cause was not confirmed. Fewer
pages now run at once, and such a failure lists the native calls made so far. `layout_windows` itself is untested (M11).
Bugs: open, all older than this work; see [Open bugs](#open-bugs).
Next: M02.

## M02, verified, 30 December 2026

Changed: 11 functions moved from `lib.rs` to `rclone_messages.rs`, then simplified and annotated. `lib.rs` is 326 lines
shorter. Added the code map and `docs/history/`. Corrected the Google wording in three documents.
Checks: full gate passes, same 51 Rust tests. Old and new code gave the same result for 3 million generated logs that
together produce every message; four inserted faults were detected.
Bugs: padded `ERROR :` was not recognized. Fixed after the review.
Kept in `lib.rs`: `unmount_user_message`, which reads the process state. It moves with the mounts in M10.
Next: the review.

## M02 review, verified, 30 December 2026

Changed: one named test per behavior, with labelled rclone output (captured, reported, observed or constructed). Four
parser faults fixed, each in its own commit. Folder refresh, mounting, sign-in and the wizard now send a `Failure` with
a kind; no caller of these reads the wording. Unknown rclone errors get a general message and stay in the log.
Checks: full gate passes. Each new parser case failed before its fix. New preview scenario: the kind decides about
signing in, not the wording.
Still open: 15 functions return rclone's text, so the text classifier in `remote_auth.ts` stays until they are converted.
Not run: real Google, Apple and Windows error output; those cases are reported or constructed.
Next: M03.

## M03, verified, 30 December 2026

Changed: 24 items moved from `lib.rs` to `app_state.rs`, `paths.rs`, `remote_paths.rs`, `redaction.rs` and
`build_info.rs`, and the sample data to `test_samples.rs`. The three copies of the initial `AppState` are now
`AppState::new`. `lib.rs` has 580 lines less.
Checks: full gate passes. A script compared every item before and after the move: only the visibility changed. The
simplifications after it were read line by line. Added two tests for remote paths and mount detection.
Still pointing up: `remote_paths.rs` uses `mount_settings` in `lib.rs`, until M04 moves it.
Bugs: open, numbers 7 and 8 in [Open bugs](#open-bugs).
Not run: Windows and macOS tests and launches (platform gate 1). Both compile.
Next: M04.

## M04, verified, 30 December 2026

Changed: 32 items moved from `lib.rs` to `app_settings.rs`, `mount_settings.rs`, `rclone_config.rs`, `toml_text.rs` and
`start_at_login.rs`. Parsing, writing and editing are now functions from text to text.
Checks: full gate passes. **Compare:** old and new code gave the same result for 238,000 generated files; four inserted
faults were detected.
Changed on purpose: `mounts.toml` keys must match exactly. A key such as `order_note` counted as `order` before. Equal
positions and new options in `rclone.conf` are now written by name, not in random order.
Bugs: fixed, each in its own commit after the move, with a test that failed before: numbers 1, 2, 3 and 8. Also
`rclone_section_value` looked for rclone on the `PATH` only. With the bundled rclone alone it found no options, so
iCloud Photos was not mounted read-only and rules for Google Photos did not apply. Open: numbers 4 and 9.
Not run: Windows and macOS tests and launches (platform gate 1). Both compile.
Next: M05.

## M05, verified, 30 December 2026

Changed: 26 items and 8 tests moved from `lib.rs` to `rclone_process.rs`, `sign_in.rs`, `oauth_clients.rs` and
`provider_fields.rs`. `AppState` got `rclone_command` and `require_remote`, which replace repeated checks. The wizard
command is now one background step with one place that logs. Its reply is read from standard output alone; before, a
notice on standard error after an empty reply was reported as a failure.
Checks: full gate passes. A script compared every moved item. One new test for the wizard reply. The rclone check that
is ignored by default passes with rclone v1.75.0.
Still pointing up: `sign_in.rs` uses `list_rclone_folder`, `refresh_remote_state` and `share_icloud_session` in `lib.rs`.
Bugs: fixed after the move: `obscure_secret` put the password on the command line, where other users of the computer can
read it, and a password that starts with `-` failed. Open: number 10.
Not run: a real sign-in with Google, Apple or another service. Windows and macOS (platform gate 1).
Next: M06.

## M06, verified, 30 December 2026

Changed: 30 items and 4 tests moved from `lib.rs` to `remotes.rs`, `remote_settings.rs`, `google_accounts.rs` and
`icloud_accounts.rs`. `rclone.conf` is read once per discovery, not three times. Large commands are divided into what
changes and how it is stored. Removed two request fields that the page never sent or Rust never read.
Checks: full gate passes. **Compare:** old and new commands ran on about 9,000 generated configurations, half with
built-in OAuth clients, and gave the same replies, files, database rows and lists. Of 12 inserted faults 10 were
detected, one of them only by cases made for it. One cannot change anything, because a disabled remote cannot be
edited. One was missed, in a function that was moved unchanged; a test covers that case now.
Still pointing up: `remote_settings.rs` uses `metadata_database` (M08) and `offline_manifest_path` (M09) in `lib.rs`.
Bugs: four fixed after the move, each with a test that failed before. `rclone.conf` could become readable for other
users when a remote was created or deleted. An option value could not start with a dash. A reused account without a
client was stored as `custom`. Setup was checked in the default file, not in the one that rclone uses. Open: 11 to 13.
Creating, editing and storage use now return a `Failure`. 12 functions still return rclone's text.
Not run: signing in, or pairing two real accounts. Windows and macOS (platform gate 1).
Next: platform gate 1, then M07.

## Platform gate 1, passed, 30 December 2026

First run, on `d992ffb`: Linux and macOS packages succeeded, both Windows ones failed. The Windows test program ended
with `0xc0000139` before the first test. Release 0.7.8 has the same failure, so no Windows package was built since
0.7.7. Pushes to `wip` skip the package jobs, which hid it. The cause was a missing application manifest in the test
program. Second run, on `4f97e86` with the fix: all eight packages succeed, for Windows, macOS and Linux. Runs
[52849314684](https://github.com/1100soft/mountlet/actions/runs/52849314684) and
[52853811212](https://github.com/1100soft/mountlet/actions/runs/52853811212).
Not run: signing in, and ordinary use on Windows and macOS.

## M07, verified, 30 December 2026

Changed: 60 items and 4 tests moved from `lib.rs` to `notices.rs`, `diagnostics.rs`, `browser_memory.rs`,
`config_sync.rs` and `desktop_shell.rs`, and the license commands to `license.rs`. `json_file.rs` replaces six copies of
the code that replaces a JSON file. Every change to the browser memory now holds its lock, also renaming and deleting a
remote.
Checks: full gate passes. A script compared every moved item. New tests for the notice history, crash detection and web
addresses. Not a Compare module: the rewritten functions were read against the old ones.
Changed on purpose: **Open in web** reads the known configuration file. It started rclone on the UI thread before.
Bugs: fixed after the move: downloading the synced settings blocked the windows. On Windows, `cmd` cut addresses and
file names at `&` and ran the rest. Sync now returns a `Failure`; 9 functions still return rclone's text.
Not run: a real report, notice or sync, because they reach servers. Windows and macOS after platform gate 1.
Next: M08.

## M08, verified, 30 December 2026

Changed: 29 items moved from `lib.rs` to `folders.rs`, `metadata_index.rs` and `file_changes.rs`. The index had its table
definitions and its insert twice, and now once. A listing takes the service of the remote from the known list. It
started `rclone config file` each time before. `rclone_process.rs` got `run_rclone` and `output_within`.
Checks: full gate passes. A temporary test compared the old and new code for listing, index and search on 3,200 generated
folders with a fake rclone, all equal. It first showed that equal names came in another order, because the new query
did not use the index of the database. New tests for search, stored folders, Google Photos rules and time limits.
Changed on purpose: failures of file changes and of the first indexing are in the rclone log. The commands return a
`Failure`. Five functions still return rclone's text, all in M09.
Still pointing up: `folders.rs` uses `offline_records` and `cache_state` (M09), and `signal_rclone_mount` (M10).
Bugs: three fixed after the move, each with a test that failed before. Folders on servers such as SFTP were looked up
from the root of the server. The search found files of deleted folders. Renaming replaced a file of the same name. Open: 14 to 17.
Not run: listing or changing a real remote.
Next: M09.

## M09, verified, 31 December 2026

Changed: 26 items moved from `lib.rs` to `offline_manifest.rs`, `offline_files.rs` and `offline_sync.rs`. All changes to
the manifest go through one function that holds a lock. Two changes at once could lose a record before.
Compare: old and new code ran the same random steps on equal copies of a home folder, with a fake rclone: save, drag,
edit on both sides, sync, resolve, remove, clear. Equal files, records, marks and results after 9,600 steps, and after
7,200 with other edits. All 13 inserted faults were detected, one only after the generator was improved.
Different on purpose: with a damaged manifest, the check for changes in the cloud reports an error, which the page
ignores. It returned nothing before.
Changed on purpose: the last five commands return a `Failure`. A failed sync names one file and the number of others.
Not compared, only read: `open_entry`, because it starts another program.
Bugs: four ways to lose edits or copies fixed after the move, each with a test that failed before. The Python version
did not have them. Dragging or saving an edited copy let the next sync overwrite the edit. Clearing the cache deleted
edits that were not uploaded. Copies did not follow a rename, move or deletion. A folder was dragged out incomplete. Also
fixed: a path from the page could open a file outside the offline folder. Open: 12, 18 and 19.
Not run: a sync with a real service.
Next: M10.

## M10, verified, 31 December 2026

Changed: mounting, releasing, flags, the cleanup at startup and `open_mounted_folder` to `mounts.rs`. `toggle_mount`
(233 lines) became one step per function, with a version per platform where they differ.
Checks: gate passed. Old and new `toggle_mount` and cleanup gave the same 168 lines of results, logs and rclone
arguments for eight services, with a stand-in for rclone and real `tmpfs` mounts in a private mount namespace.
Different on purpose: the flags are read from the configuration file in use, without starting rclone twice.
Bugs: 7 fixed. It was worse than recorded: the command did not return until the drive was released, because the daemon
kept the error output open. The card stayed "Working", clicks did nothing and the background sync paused. Also fixed: an
unreadable `rclone.conf` released every drive at startup, folders beside `mounted` counted as Mountlet's, and an absolute
path from the page could open a folder outside the drive. Open: 20.
Not run: a mount with the real rclone, and anything on Windows and macOS beyond Clippy.
Next: platform gate 2, then M11.

## M11, verified, 31 December 2026

Changed: `layout_windows` (286 lines) became `window_layout` in `window_geometry.rs`, which only computes, and
`layout_windows` in `window_placement.rs`, which asks the system and applies the result. Showing, hiding, focus and the
window events are in `windows.rs`. `WindowAnchor` holds one optional tray icon instead of six loose values.
Checks: gate passed. **Compare**: old and new code ran against a recording stand-in for the window system, with random
clicks, moves, monitors, frames and failures. 100,000 rounds with 6.8 million calls were equal, in the same order.
23 planted faults were all detected. The comparison is not in the repository.
Different on purpose: with GNOME on Wayland and an unknown icon, a window of full height ended 8 pixels below the screen.
It now fits. If the browser window is missing, the main window is remembered as the focused one.
Moved unchanged, not compared: the GTK activation, creating the browser window, pinning.
Not yet observed: tray click, reopening, keyboard focus and both window modes on a real desktop. The X11 focus test needs
a window manager and was not run.
Next: M12.

## M12, verified, 31 December 2026

Changed: tray to `tray.rs`, `linux_tray.rs` and `native_tray.rs`, the instance listener to `single_instance.rs`, the
startup check to `startup_smoke.rs`. `lib.rs` has about 200 lines: startup order and the list of commands.
Checks: gate passed. All menu entries of both trays send the same commands as before (compared by script). New: the
contract check fails if the page does not handle a tray command.
Different on purpose: on Windows and macOS a second click within 280 ms no longer places the windows again, as on Linux.
Bugs: 13 fixed. 9 fixed, tried with `gio launch` for spaces, quotes, `$`, `&` and backslashes. GLib does not start a
path with `%`, quoted or not. A program that connected to the port of the running instance and sent nothing blocked it.
Also: every command now sends a `Failure`, so the text classifier in `remote_auth.ts` is deleted (planned for M20).
Not yet observed: the tray menu on a real desktop, and anything on Windows and macOS beyond Clippy.
Next: platform gate 3, then M13.

## M13, verified, 31 December 2026

Changed: 34 loose variables of `main.ts` belong to five state files. The variables were renamed by symbol with the
TypeScript language service, not by text. `showFolder` and `showNoRemote` replace seven copies of the same assignments, and
one `scheduleSearch` serves both searches.
Checks: gate passed, with 19 preview scenarios and the startup smoke.
Different on purpose: opening a folder sets the path and its listing in one step. Before, a pause to save the path was in
between, so the page could hold the listing of the old folder under the new path.
Not yet observed: ordinary use.
Next: M14.

## Platform gate 2 (after M10), incomplete, 31 December 2026

Run 52861326943 (`6c2b1cc`): Linux and Windows passed. macOS failed in one test, because `cp -n` reports a skipped file as
an error there. Only the stand-in for rclone was wrong; fixed in `6b41147`.
Run 52863831888 (`6b41147`): Linux and Windows passed, macOS x64 lean and arm64 standard passed. macOS x64 standard passed
its tests and failed in `bundle_dmg.sh`, without a message. macOS arm64 lean never got a runner. Gate 3 covers both again.

## Platform gate 3 (after M12), passed, 31 December 2026

Run 52866164738 (`df23b1e`, so with M13): all eight packages passed. The two macOS arm64 jobs were first cancelled after
waiting 15 minutes for a runner, and passed when repeated. This also covers what gate 2 left open: macOS x64 standard made
its disk image, so the failure there did not come from the code.

## M14, verified, 31 December 2026

Changed: license, notices, configuration bundles, help dialogs, tutorial, menu and hover rule have their own files.
Six dialogs use one frame, `createDialog`.
Checks: gate passed. The old and the new page were driven through all these dialogs in Chrome: content, focus, fields and
commands were equal in 71 snapshots. The comparison is not in the repository.
Bugs fixed, each with a scenario in `test-preview.mjs` that failed before: a click beside a notice left it unread and
ended the check for new notices; a sign-in question that another dialog replaced blocked every later sign-in to that
remote; the License dialog went on reading the clipboard after it closed; a failed deactivation and failed saving of
settings or shortcuts showed nothing; a menu stayed open after a click on its separator. Also, a late license reply could
undo a deactivation; not covered by a scenario.
Not yet observed: a real license, bundle, report and notice.
Next: M15.

## M15, verified, 31 December 2026

Changed: the file browser moved from `main.ts` to eight files. Copy, delete and the other file actions existed three times
(button, menu, key) and now once. The list knows nothing about remotes; `browser_pane.ts` gives it its actions.
Checks: gate passed. The old and the new page were driven with the same random actions (keys, clicks, menus, drags,
searches, failures) in both windows: 130 sequences, 3,818 steps. Page, stored data and commands were equal, except for the
moment of a delayed search. The comparison is not in the repository.
Bugs fixed, with scenarios that failed before: files of a long paste went to the folder that the user opened meanwhile; a
failed move forgot the cut files; the list lost the focus after a rename, opening or saving a file (part of 17). Also, an
error of a file action could appear on, and lock, another remote that the user had chosen meanwhile; no scenario.
For now these files import from `main.ts`. That ends with M18.
Not yet observed: dragging to another program, real offline files.
Next: M16.

## M16, verified, 31 December 2026

Changed: cards, mounting, sign-in, settings and usage moved from `main.ts` to five files. Both settings forms use one rule
for "needs a new sign-in" and one way to save and to delete.
Checks: gate passed. The old and the new page were driven with the same random actions on Google, iCloud and other remotes,
with failures: 100 sequences, 3,543 steps, equal. The sign-in rule was equal in 400,000 rounds. Neither is in the repository.
Bugs fixed, with scenarios that failed before: 5 (a usage reply took the focus from the card); a drive stayed unmounted if
its new settings could not be saved; "Move up" and "Move down" showed only at the next redraw of the list. Also, whether a
drive must be released is now decided by its present state, not the state when the form was opened; no scenario.
Not yet observed: a real sign-in, mount and Google account.
Next: M17.

## M17, verified, 31 December 2026

Changed: search, focus and keyboard moved from `main.ts` to `search.ts`, `focus.ts` and `keyboard.ts`. The two searches
were near copies of each other and are now one, with a table for what differs.
Checks: gate passed. The old and the new page were driven with the same random keys, searches, clicks and focus changes, in
both window modes and the browser window: 60 sequences, 2,100 steps, equal, focus included. Not in the repository. Keys
that open a menu were left out, because the keys in an open menu changed on purpose.
Bugs fixed, with scenarios that failed before: the rest of 17 (focus lost after a dialog or menu); arrow keys in an open
menu moved through the remotes behind it, and now move in the menu; Enter during a new search opened a result of the
search before.
Not yet observed: real clicks after reopening from the tray, on each desktop.
Next: M18.

## M18, verified, 31 December 2026

Changed: `main.ts` (911 lines) is now the entry, 24 lines. `start()` became named steps in `startup.ts`; all events are
wired in `native_events.ts`, with the tray commands in two tables that the IPC contract check reads. No file imports
`main.ts`.
Checks: gate passed. 23 kinds of start (license states, slow or failing replies, Wayland, no rclone, auto-mount and more)
in three window setups, with the order of the native calls, and then random tray commands, events, drops and buttons: 69
sequences, 987 steps, equal except for timing and the points below. Not in the repository.
Bugs fixed, with scenarios that failed before: a failed start left an empty window without a message; a license reply
after 15 seconds could lock the app for good with "Checking license…"; the sort menu closed only after a choice, and is
now an ordinary menu. A failed smoke check now ends the app at once with its reason (tried with a deliberate failure).
Not yet observed: the start on each desktop with a real license.
Next: M19.

## M19, verified, 31 December 2026

Changed: the form for remotes (one function of 560 lines) became groups of fields for each provider, which show, load and
collect themselves. Simple providers are a table. The Google account form uses the same controls.
Checks: gate passed. **Compare**: the old and the new forms got the same random remotes, choices and edits, 1,500 runs each
for adding, changing and Google accounts, 31,467 steps. What they show and what they send was equal, after three of the
fixes below were also made in the old form. 14 inserted faults were all found. Not in the repository.
Bugs fixed, with scenarios that failed before: a remote could not be saved, or even renamed, after the remote whose OAuth
client it uses was deleted; a new Amazon remote kept the hidden address of the service chosen before; a remote that was
created while its form closed did not appear; two quick clicks opened two forms; a replaced form went on checking the OAuth
port. Without a scenario: the highlight of the tutorial came back after skipping it.
Not yet observed: adding a real remote.
Next: M20.

## M20, verified, 31 December 2026

Changed: the files without a module of their own were reviewed and simplified, in the page and in Rust. The website and
its API got comments. `AGENTS.md` has ownership rules. New: [report.md](report.md).
Checks: gate passed; the five website checks passed. **Compare**, not in the repository: settings and shortcut dialogs
(400 random sequences), license and trial states (4,000), bundles read both ways, provider completeness, file managers.
Equal except for the fixes. The final review read the code again that deletes, overwrites or releases things, and
sign-in, windows, browsing and startup. It was not done by a second reader.
Bugs fixed, each with a test where one is possible: edits saved during a sync were lost; linked settings files became
ordinary files; `rclone.conf`, bundles and backups were readable by other users after an import; text of a notification
could end a quoted part of an AppleScript or PowerShell command; the app froze during export, import and file dialogs;
folders with `#` or `%` opened wrongly; a deactivated device could activate itself again; ended helper programs stayed in
the process table; two quick clicks saved settings twice; `npm run docs:vars` stopped with an error.
Not yet observed: section 7 of the plan, and notifications, terminals and file dialogs on Windows and macOS.
Next: platform gate 4.

## Platform gate 4 (M20), passed, 31 December 2026

Run 52889767236 (`de4dc05`): all eight packages passed at the first attempt.

## Decisions on bugs 12, 16 and 18, 31 December 2026

Changed: deleting a remote also deletes its offline files, unless the person clears the checkbox. Pasting, dropping and
uploading ask about names that are taken: **Overwrite**, **Keep both** or **Cancel**, once for all items. The question is
in the new `same_names.ts`; Rust looks at the destination and chooses the names. Before copies are removed, also with a
remote, edits that are not in the cloud lead to a question: **Sync now**, **Discard changes** or **Cancel**.
Checks: gate passed, with three new Rust tests and four new scenarios. A real rclone confirmed that overwriting a folder
merges it.
Bugs fixed on the way: two uploads with the same name from different folders replaced each other; a folder could be pasted
into itself; one remote that could not be synced kept the background sync from reaching the next ones.
Not yet observed: the questions with a real remote.

## Bug 22, Focus file manager, 31 December 2026

Changed: the setting brings the Dolphin window to the front again, as in the Python version. The tab it depends on did not
open either: for **Current desktop**, the default, the app looked for text that Dolphin does not send, so every folder
got a new window. It also needed a `qdbus` that works. The new `dolphin.rs` asks Dolphin over D-Bus without `qdbus`,
finds all its windows, and compares desktops in X11. `open_mounted_folder` no longer runs on the main thread.
Checks: full gate. In the sandbox with Dolphin 25.12 and KWin on X11: the tab opens behind or in front as the setting says,
also for a name with `#`, a comma and spaces; a window on another desktop is used only for **Any existing file manager
window**.
Limits: on Wayland the desktop of a window is unknown, so **Current desktop** opens a new window, and KWin can refuse to
bring a window to the front. Not tried on Wayland, or with a mounted remote.

## Open bugs

Fix the uncomplicated ones with the module that owns them, each in its own commit with a test.

Numbers are not used again. 1, 2, 3, 5, 6, 7, 8, 9, 12, 13, 16, 17 and 18 are fixed.

4. `save_app_settings_file` drops unknown sections and comments from `config.toml`. `write_mount_settings` does the same
   to `mounts.toml`.
10. The wizard and `create_remote` pass passwords and client secrets to rclone as arguments, which other users of the
    computer can read while rclone runs. rclone offers no simple other way.

11. A remote can reuse the OAuth client of another Google remote, stored by name. After that remote is renamed or
    deleted, creating the missing service of the card fails at every start with "no matching service configuration".
14. A refresh that started before a file change can finish after it. The folder then shows the old state until the next
    check, 30 seconds by default, because a folder has one refresh at a time (`start_refresh` in `folders.rs`).
15. The search index has one row per path. Google Photos shows `media/all/x.jpg` in several date folders, so the folder
    listed last takes the row from the others. Those then open incomplete until rclone answers.
19. If one file cannot be synced, for example because it was deleted in the cloud by another device, the sync reports an
    error and not the conflicts of other files. The background sync tries that file again every two seconds.
20. The daemon of a drive writes its errors to a deleted log until the drive is released. The file has no size limit, and
    two had grown to 29 MB. `--log-file-max-size` might help. Not tried: older versions of rclone do not have it.
21. The license does not tell Macs apart: `machine.rs` reads the white space after the hardware ID, not the ID. Two Macs
    with the same home folder therefore have the same machine hint. With the real ID, every licensed Mac would count as a
    new device at its next renewal, so this needs a plan for the server. Found by reading, not seen on a Mac.

23. Website: the Stripe webhook stores a license and its payment in two steps. If the second fails, Stripe sends the event
    again and a second license is created, or devices are added twice. `DB.batch` would join them. Found by reading.
24. Saving a folder for offline use can replace a file that is edited while the download runs.
25. Website: the source link in `web/config.js` and `public-vars.js` names `eric-holt/mountlet`, but the repository is
    `1100soft/mountlet`. It works only as long as GitHub redirects.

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

Repeated in M20, with the files of the refactored code:

| Task | Files | Relevant | To search | Where |
| --- | --- | --- | --- | --- |
| 1 | 7 | 373 | 2,546 | `rclone_messages.rs`, `folders.rs`, `sign_in.rs`, `remote_auth.ts`, `remote_sign_in.ts`, `remote_mount.ts`, `backend.ts` |
| 2 | 4 | 365 | 1,302 | `tray.rs`, `windows.rs`, `window_placement.rs`, `window_geometry.rs` |
| 3 | 2 | 147 | 1,016 | `offline_sync.rs`, `offline_manifest.rs` |
| 4 | 5 | 542 | 1,769 | `provider_fields.rs`, `remote_settings.rs`, `provider_fields.ts`, `add_remote_dialog.ts`, `backend.ts` |
| 5 | 3 | 138 | 1,324 | `remote_mount.ts`, `backend.ts`, `mounts.rs` |
