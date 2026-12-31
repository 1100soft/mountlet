# Branch policy

- Always perform development and edits on `wip`.
- `main` is reserved for stable releases. Do not work directly on `main`.
- Keep app CI and website integration checks in independent workflows. App
  packaging must not depend on website integration tests.

# Architecture

- Code map: [docs/architecture.md](docs/architecture.md)
- Release/CI pipeline: [docs/ci.md](docs/ci.md)
- Desktop remote pairing, sign-in, and refresh: [docs/desktop-remotes.md](docs/desktop-remotes.md)
- Desktop regression invariants: [app/DEVELOPMENT.md](app/DEVELOPMENT.md)
- OAuth client setup: [app/docs/oauth-clients.md](app/docs/oauth-clients.md)
- iCloud recovery: [app/docs/icloud-troubleshooting.md](app/docs/icloud-troubleshooting.md)
- Website support and report routing: [web/README.md](web/README.md)

# Code ownership

- Find the file that owns a subject in the code map, and change it there. A new
  subject gets its own file and a line in the code map.
- `app/src-tauri/src/lib.rs` holds only the startup order and the list of
  commands. `app/src/main.ts` holds only the entry. Do not add logic to either.
- All calls and events between Rust and the page are in `app/src/backend.ts`.
- React to the kind of an rclone failure, never to its text. Only
  `rclone_messages.rs` reads rclone's messages.
- Start other programs through `child_process.rs`. Write files with
  credentials through `replace_private_file` in `rclone_config.rs`.
- Start the app or rclone for a check only with
  `app/scripts/run-isolated.mjs`. Another start can release the drives that the
  user has mounted.
- Each file starts with a comment about what it owns. Other comments say why,
  not what, and do not tell the history of the code.
- Run `node scripts/gate.mjs` in `app/` before a commit that changes the app.

# Wip checkpoints

- Review the complete working tree and account for every modified, deleted,
  and untracked file. Investigate unfamiliar changes and check for unfinished
  edits, secrets, generated artifacts, and accidental changes.
- Complete the current scope and update affected documentation before staging.
- Run relevant formatting, lint, type, test, and build checks. Fix failures
  caused by the work and report checks that could not be run.
- Review final status and diff. Create a checkpoint commit on `wip` only when
  explicitly requested by the user; never commit automatically. Do not push
  unless explicitly requested.
- When committing, report the commit hash and message, validation results, and
  any deliberately uncommitted files with their reasons.
