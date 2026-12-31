# Mountlet refactoring and annotation plan

**Status: finished 31 December 2026, not yet in `wip`.** See the [result](report.md). Starts from `ddf9ff8`. Progress goes in [progress.md](progress.md).

## 1. Goal and scope

Make a correct change to Mountlet possible after reading one small module and its notes, instead of searching two very
large files. Behavior stays the same, except for confirmed bugs fixed separately.

| Area | Today | Aim |
| --- | --- | --- |
| `app/src-tauri/src/lib.rs` | 10,095 lines, 288 functions, 93 IPC commands, 33 tests | Startup wiring only, under about 300 lines |
| `app/src/main.ts` | 3,341 lines, 64 module-level `let` variables, 276-line `start()` | Startup wiring only, under about 300 lines |
| `app/src/add_remote_dialog.ts` | One 551-line function | Form, provider rules and serialization separated |
| Other Rust and TypeScript files | Mostly one job each | Annotate; split only with a reason |
| `web/script.js`, `functions/` | No function in `script.js` over 80 lines | Annotate only. Its tests match source text, and splitting it changes deployment |
| `legacy/` | Archived Python baseline | Not touched |

Size is a hint about where to look, not a target. Aim for about 600 lines per file and 80 per function where the code
divides naturally.

## 2. Working agreement

Agreed with the user on 30 December 2026. This is the exception to the branch and commit rules in `AGENTS.md`.

- **Place:** worktree `../mountlet-refactor`, branch `refactor/modules`. `tauri dev` runs from the main checkout.
- **Commits:** one local commit for each verified module.
- **Pushes:** `refactor/modules` only, and only at the four platform gates in [section 6](#6-modules).
- **`wip`:** bring it up to date by fast-forward after a platform gate has passed, at a time that suits the running app.
  If `wip` has moved, merge it into `refactor/modules` first and run the gate again.

### Cerberus automation

It stays on. From its live configuration on 30 December:

- Review reacts to new local commits on every branch except `main` and `autosave/*`, in any worktree. Expect one run for
  each module commit.
- It can publish only to an existing remote branch. `refactor/modules` has no upstream, so until the first gate the run
  should end as blocked. After that push, approved commits may be published to `origin/refactor/modules`, not to `wip`.
- Do not set an upstream for `refactor/modules`. A wrong one would redirect publication.
- A fast-forward of `wip` does not trigger Review. The next ordinary commit on `wip` does, and publishing it also
  publishes every module below it. This is why `wip` waits for a platform gate.
- If a Revise run proposes a correction, treat it as review input. Only one writer changes `refactor/modules`.

## 3. Lessons from the other two projects

**Floatdesk** finished 31 modules on 28–29 December, after a failed first attempt.
**Cerberus** started on 27 December and is still in its automation stage.

| What happened | Rule for Mountlet |
| --- | --- |
| Floatdesk first ran six agents in parallel on separate copies. They hit a usage limit, and no copy could be merged: one did not compile, one had unwired files, one was unchanged. | One module at a time, one writer. Every step compiles before the next begins. |
| Its second attempt used a numbered queue, a completion gate and a ledger with the exact next step. All modules landed. | Use the same three things. |
| From M05 on, Floatdesk made one commit per module. Its first commit held four modules and all earlier work: 333 files. | Commit per module from the start. |
| Cerberus has accepted 11 code checkpoints with none committed. Each one is rebuilt from a base commit, stacked patches, checksums and copied files, spread over 48 sibling folders and files. | Git holds the state. No patch files or sibling copies. |
| After those checkpoints, Cerberus's main file went from 2,014 to 1,885 lines. The slices were safe but small, and each needed its own handoff (over 1,000 lines so far). | Slice by responsibility, not by function. A ledger entry has at most 15 lines. |
| Cerberus measured how many files and lines it takes to find an owner, before starting. | Do the same with five tasks, and repeat at the end. |
| Cerberus piloted its conventions on one small file first. | Pilot on a small, tested module (M02). |
| Floatdesk compared old and new code on random input for risky splits, and inserted faults to prove the comparison worked. | Required for modules marked **Compare**. |
| Floatdesk's checks named source files, so splits broke the checks. A moved lint exception failed only in the full build. | Checks import modules instead of reading source text. The full gate runs before every commit. |
| Floatdesk's review after the "final" report still found three bugs. | The closing review is done by a fresh session that did not write the code. |
| Floatdesk wrote its structure into `AGENTS.md`. The coordinators have barely grown since, despite new features. | M20 adds binding ownership rules to `AGENTS.md`. |

## 4. Hazards specific to Mountlet

1. **The checkout is live.** `tauri dev` rebuilds and restarts the app when source files change. Edit in the worktree,
   with its own `target` directory.
2. **A test launch can release real mounts.** `cleanup_stale_mounts` releases anything under `~/Mountlet/mounted` that
   the current configuration does not list. A launch with an empty configuration but the real `HOME` lists nothing.
   Never launch the app for a check without `app/scripts/run-isolated.mjs`.
3. **A second instance exits silently.** Port 47653 is fixed. If the app is open, a new launch raises its window and
   quits, so a smoke check may never run.
4. **Windows and macOS code never runs locally.** `lib.rs` has 47 platform conditions for them, and App CI runs
   only on Ubuntu. Since M00 the gate lints this code for both systems, which finds broken paths, imports and types.
   It does not link, test or run it, so the platform gates still matter.
5. **Much of `main.ts` has no tests.** Since M01, `test-preview.mjs` covers selection, late replies, search, focus and
   keyboard in Chrome. The app uses WebKit. Mounting, sign-in, dragging and most dialogs still need checks before they
   move.
6. **Two windows share one frontend.** Main and detached browser run the same script and synchronize through events.
   Every frontend check runs in both modes.
7. **User data formats are fixed.** rclone config, `config.toml`, offline manifest, metadata index, license, shortcuts
   and bundles stay byte-compatible, including unknown keys and unrelated sections.

## 5. How each module is done

1. Start from the latest `refactor/modules`. Read `AGENTS.md`, [DEVELOPMENT.md](../../app/DEVELOPMENT.md), this plan and
   the last ledger entry.
2. List callers, state, locks, platform conditions and the files the code writes.
3. If the behavior has no check, add one and see it pass on the old code.
4. Move the code. Then simplify and annotate it. Keep these reviewable as separate steps.
5. Run the gate, review the whole diff, update the code map, write the ledger entry, commit.

If a session must stop, return to the last compiling step and write down the next one. Do not leave unwired files.

**Bugs** found on the way: if one is obvious and uncomplicated, fix it when you meet it, in its own commit with a
regression check. Put others in the ledger with file, line and evidence. Never hide a fix inside a move.

**Do not change:** IPC command and event names, serialized fields, storage keys, file formats, user-visible text, lock
order, what runs off the main thread, timing constants, or the invariants in `DEVELOPMENT.md` and
[desktop-remotes.md](../desktop-remotes.md). Add no dependency or framework.

**Agreed exception: rclone errors.** A command that returns rclone's error text is changed to return a `Failure` from
`rclone_messages.rs` when its module is moved (M05 to M10). This changes its error value and the visible text.
Log the raw output, so that **Show rclone output** has the details. With the last command, delete the text classifier in
`remote_auth.ts`.

### Gate

Run `node scripts/gate.mjs` in `app/`. It covers the first two rows. The IPC check is part of `npm run build`.

| When | Check |
| --- | --- |
| Every module | `npm run build`; Rust format and tests; Clippy with warnings as errors for Linux, Windows and macOS; IPC contract check; `git diff --check` |
| Frontend or window modules | Preview checks in main and detached mode, and the isolated startup smoke |
| Modules marked **Compare** | Old and new code give identical results on generated input, and an inserted fault is detected |
| Platform gates | Native package workflow for Windows, macOS and Linux, started by hand on `refactor/modules`. A push to this branch starts nothing |
| Website changes | The five commands in `.github/workflows/web.yml`, kept separate from the app checks |

Baseline on 30 December, on the current checkout: type check, Node tests, Rust format, Clippy and Rust tests (44 passed,
5 ignored) all pass, and so do the five website commands from CI.
`test-license-flow.mjs` needs a local server on port 8788 and is not part of CI.

### Annotation

- Each file starts with a short comment: what it owns, who calls it, and what it must not do.
- Shared types and non-obvious functions state what the signature cannot: units (logical or physical pixels), thread,
  locks held, files written, meaning of `None` or `null`, and whether an error reaches the user.
- Comments beside a branch or lock explain **why**. Move the reasons now in `DEVELOPMENT.md` next to the code they
  protect, and keep the rule itself in the document.
- No comments that repeat a name, no change history, and none on small obvious helpers.
- Each module is annotated when it is split. M20 only fills gaps.

## 6. Modules

Take them in order. **Level** is for choosing a model: *Standard* is a general coding model, *Strong* a strong
reasoning model, *Top* the most capable one available.

### Foundation

| Module | Work | Done when | Level |
| --- | --- | --- | --- |
| M00 Baseline and safe running | Worktree and ledger. One command that runs the gate. An isolated runner with temporary `HOME`, XDG and rclone paths and its own network namespace. Try a local Windows compile check. Record five navigation tasks. | The runner passes the startup smoke while the live app is open, and the list of real mounts is unchanged. | Strong |
| M01 Missing checks | IPC contract: the 93 registered commands match the calls in `backend.ts`. Rust: round trips for mount settings, app settings and offline manifest; window placement table. Frontend: preview checks for selection, stale results, search, focus and keyboard. | The checks pass on unchanged code, and each fails for an inserted fault. | Strong |
| M02 Pilot and code map | Move rclone message translation (about 240 lines, tested) to its own file and annotate it. Create `docs/architecture.md`. Correct the outdated Google wording noted in `desktop-remotes.md`. Move finished handoffs to `docs/history/`. | You have accepted the style. | Standard |

### Rust

In the current call graph, 19 of 24 candidate modules form one cycle. Moving a few shared helpers first (M03) reduces
that to three small knots, each caused by one or two misplaced functions. This is why the order matters.

| Module | Work | Watch for | Level |
| --- | --- | --- | --- |
| M03 Shared base | Paths, build identity, `run_on_main_async`, redaction, mount detection, remote path checks, `AppState`. Move sample data to the tests. | Dependencies only point down from here on. | Strong |
| M04 Configuration files | rclone sections, `config.toml`, mount settings, shortcuts, start at login. **Compare** | Unknown keys, order, comments, atomic writes. | Strong |
| M05 rclone and sign-in | Finding and running rclone, output capture, wizard, OAuth clients. | Secrets never reach the WebView. Port 53682. | Strong |
| M06 Accounts and remotes | Google pairs, iCloud companions, discovery, create, edit, rename, delete. **Compare** | Pairing by account, never by name. Tokens are not copied. | Top |
| **Platform gate 1** | | | |
| M07 Independent services | Notices, diagnostics and crash reports, browser memory, shell and clipboard, configuration sync. | One commit per service is fine. | Standard |
| M08 Index and folders | Metadata search, listing, refresh, file changes, transfers. | Cached reads never wait. One refresh per folder. | Strong |
| M09 Offline files | Manifest, cache state, sync, conflicts, removal. **Compare** | Possible data loss: protected and temporary files. | Top |
| M10 Mounts | Divide the 233-line `toggle_mount` by platform and step. Stale-mount cleanup. Use a fake rclone in checks. | Daemon outlives the app. Error log preferred over wrapper text. | Top |
| **Platform gate 2** | | | |
| M11 Windows | Tray anchor, the 286-line `layout_windows` as pure geometry plus effects, show, hide and focus. **Compare** | GTK thread and idle turn, no timed focus suppression. | Top |
| M12 Tray, smoke and startup | Tray menu, startup smoke, instance listener, `run()`. | Startup order. `lib.rs` keeps wiring and command registration only. | Strong |
| **Platform gate 3** | | | |

### Frontend

`remotes` is assigned in 13 functions and `snapshot` in 9. State therefore gets an owner before any view moves.

| Module | Work | Watch for | Level |
| --- | --- | --- | --- |
| M13 State | Typed owners for remotes and selection, browser, search, settings and license. Named operations replace scattered assignments. | Same order of assignment and render. No framework. | Top |
| M14 Independent dialogs | License, notices, bundles, reports, About, tutorial, context menu, toast. | A late reply must not replace a newer license. | Standard |
| M15 File browser | Virtual list, browser pane, navigation, file actions, clipboard, drag, offline. | Selection swaps the cached snapshot at once. Rows stay virtualized. | Top |
| M16 Remote list | Cards, order, usage, mount, sign-in, Google and iCloud services. | Errors stay with their remote. | Strong |
| M17 Search, focus and keyboard | Both searches, focus owner, shortcuts, hover. | Real clicks after reopening. Stale search results. | Top |
| M18 Startup | Divide `start()` into named steps. Move the smoke out of it. Keep the event wiring in one place. | Window shows before license, rclone or network. | Strong |
| M19 Add Remote form | Provider rules, form and serialization of `openAddRemoteDialog`. **Compare** | Unrelated edits keep credentials and flags unchanged. | Strong |

### Closing

| Module | Work | Done when | Level |
| --- | --- | --- | --- |
| M20 Review and handover | Fresh-session review of the whole change. Fill annotation gaps, including `web/` and `functions/`. Repeat the navigation tasks. Add ownership rules to `AGENTS.md`. Short final report. **Platform gate 4** | No text classifier is left in `remote_auth.ts`. All checks pass, you have used the app normally, and open issues are listed. | Top |

M12 is a sound place to stop: the Rust side is then complete, and the frontend still works as before.

## 7. What you check yourself

Automated checks cannot confirm these. Try them in ordinary use after M06, M12, M18 and M20:

- Tray click, reopening, keyboard focus, both window modes, zoom
- Mount, unmount, Mount all and auto-mount
- Sign-in for one Google and one iCloud account
- Browsing, search, dragging files, one offline file with a conflict

The ledger lists these as *not yet observed* until you confirm them.

## 8. Prompt for each session

```text
Work in the worktree mountlet-refactor. Implement module MNN of docs/refactoring/README.md, and only that module. Read AGENTS.md, the plan and
docs/refactoring/progress.md first, and check the actual state of the worktree. Follow section 5, run the gate,
update the ledger and the code map, and commit locally. Do not push. Stop when the module
is verified, or record the exact next step.
```
