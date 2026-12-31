# Result of the refactoring

Finished on 31 December 2026, on the branch `refactor/modules`. The [plan](README.md) says how it was done, and the
[ledger](progress.md) what each module changed, how it was checked and what is open.

## What changed

- `lib.rs` had 10,095 lines and has 202. `main.ts` had 3,341 lines and has 19. Their contents are in about 90 new
  files, each with one subject. The largest production file is `rclone_messages.rs` with 911 lines, half of them tests.
- [The code map](../architecture.md) names the owner of each subject. `AGENTS.md` has the rules that keep it so.
- One command, `node scripts/gate.mjs` in `app/`, runs all app checks, also Clippy for Windows and macOS.
- Rust tests grew from 44 to 129. The page had tests for a few functions, and now
  also has 45 scenarios in a real browser.
- The website and its API only got comments.

Five questions about the code, before and after. The numbers are lines in the files that hold the answer:

| Question | Before | After |
| --- | --- | --- |
| Why does a remote ask for sign-in again? | 14,225 | 2,546 |
| Where is the window placed after a tray click? | 10,524 | 1,302 |
| What decides whether an offline file is in conflict? | 10,095 | 1,016 |
| Where is a new provider field added and saved? | 14,788 | 1,769 |
| What happens when Mount all is chosen? | 14,127 | 1,324 |

## What behaves differently

Names of commands, stored data and file formats are the same. Bugs were fixed when they were found, each listed in
the ledger. The most important ones:

- A mount could stay at "Working" until the drive was released, and stopped the background sync meanwhile.
- If `rclone.conf` could not be read at the start, all mounted drives were released.
- Edits to offline files could be lost: when saving a folder offline again, clearing the cache, moving files, or saving
  a file while it was synced.
- After an import, `rclone.conf` with its credentials could be read by other users of the computer. A file that an
  earlier import left open keeps its permissions. `chmod 600` closes it.

## What is not checked

The packages for all platforms are built and started by GitHub. Nobody has yet used the new version with real accounts
and drives, or on Windows and macOS beyond the start. [Section 7 of the plan](README.md#7-what-you-check-yourself)
lists what to try. The final review was made by the same assistant that wrote the change, not by a second reader.

The open bugs are in the [ledger](progress.md#open-bugs). Numbers 12, 16, 18 and 22 need a decision, and 21 a plan for
the license server.
