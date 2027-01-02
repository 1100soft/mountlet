# Code map

Where to find things. Rules that a change must respect are in [DEVELOPMENT.md](../app/DEVELOPMENT.md) and
[desktop-remotes.md](desktop-remotes.md). Each file starts with a comment about what it owns, once the
[refactoring](refactoring/README.md) has reached it. Those files are marked with ✓.

## How the parts connect

```text
app/src (TypeScript, one page in two windows)
   │  commands and events, all in backend.ts
app/src-tauri/src (Rust)
   │  processes, files, network
rclone · Mountlet's own files · mounts · website API (functions/)
```

- Rust owns credentials, rclone processes, files and native windows. Secrets do not cross into the page.
- The main window and the detached browser load the same page. `?browser` selects the browser. They synchronize
  through events, not shared memory.
- A new command needs three edits: the `#[tauri::command]` function, its line in `generate_handler!`, and a wrapper in
  `backend.ts`. `npm test` fails if they disagree.

## Rust: `app/src-tauri/src`

| File | Owns |
| --- | --- |
| `lib.rs` ✓ | Startup order, and the registration of commands. Nothing else |
| `app_state.rs` ✓ | `AppState`, the types it holds, the rclone log, and running work on the UI thread |
| `paths.rs` ✓ | Mountlet's own folders |
| `remote_paths.rs` ✓ | A remote's rclone address, its mount folder, and whether that is mounted |
| `app_settings.rs` ✓ | `config.toml`: defaults, reading and writing |
| `mount_settings.rs` ✓ | `mounts.toml`: position, folders, flags and automatic mounting per remote |
| `rclone_config.rs` ✓ | Finding, reading and editing `rclone.conf` |
| `toml_text.rs` ✓ | The part of TOML that both settings files use, and saving without losing comments or unknown keys |
| `start_at_login.rs` ✓ | The entry that starts Mountlet when the person signs in |
| `rclone_process.rs` ✓ | Finding the rclone program, running it, reading its listings, obscuring passwords |
| `remotes.rs` ✓ | The list of remotes, with order, storage use and mount status |
| `remote_settings.rs` ✓ | Creating, editing, renaming and deleting a remote |
| `google_accounts.rs` ✓ | Which Google Drive and Photos remotes share a card, and creating the missing one |
| `icloud_accounts.rs` ✓ | The same for iCloud, and sharing the Apple session |
| `sign_in.rs` ✓ | Signing in again, and rclone's setup wizard |
| `oauth_clients.rs` ✓ | Which OAuth client a remote uses, and changing it |
| `provider_fields.rs` ✓ | Options of each provider: shown in the form, secret, or needed to connect |
| `folders.rs` ✓ | Listing a folder, and refreshing it in the background |
| `file_changes.rs` ✓ | Creating, renaming, copying, moving, uploading and deleting files of a remote |
| `metadata_index.rs` ✓ | The search index in SQLite: search, and what a folder held last |
| `mounts.rs` ✓ | Mounting a remote as a drive, releasing it, and cleaning up old mounts |
| `windows.rs` ✓ | Showing, hiding, focusing and pinning the two windows |
| `window_placement.rs` ✓ | Where the tray icon is, and putting the windows beside it |
| `window_geometry.rs` ✓ | The arithmetic for that, without asking the system |
| `offline_files.rs` ✓ | Local copies of files: opening, dragging out, saving for offline use, removing |
| `offline_manifest.rs` ✓ | Which copies exist, their baseline for the sync, and the marks in the browser |
| `offline_sync.rs` ✓ | Comparing local copies with the cloud, copying the newer side, conflicts |
| `config_sync.rs` ✓ | Copying settings and `rclone.conf` to a remote or a file, and back |
| `notices.rs` ✓ | Notices from the Mountlet server, and which were seen or deleted |
| `diagnostics.rs` ✓ | The runtime log, crash detection and problem reports |
| `browser_memory.rs` ✓ | The last folder of each remote and the selected rows |
| `desktop_shell.rs` ✓ | Opening files and web pages, and the clipboard |
| `json_file.rs` ✓ | Reading and replacing Mountlet's own JSON files |
| `redaction.rs` ✓ | Removing secrets from logs and reports |
| `build_info.rs` ✓ | Version, channel and commit of this build |
| `main.rs` ✓ | Command line options before the app starts |
| `rclone_messages.rs` ✓ | Why rclone failed (`Failure`), and what a person reads about it |
| `child_process.rs` ✓ | Finding and starting other programs, on Windows without a console window |
| `config_bundle.rs` ✓ | Encrypted `.mountlet` export and import |
| `file_icons.rs` ✓ | Icons for file types from the icon themes |
| `file_managers.rs` ✓ | Finding file managers and opening folders in them |
| `dolphin.rs` ✓ | Opening a folder as a tab in a Dolphin window, and bringing it to the front |
| `license.rs` ✓ | License key and token: checking, activation, renewal, devices |
| `license_files.rs` ✓ | Where the license is stored |
| `machine.rs` ✓ | Which computer this is, for license and trial |
| `trial.rs` ✓ | The clock of the free trial, and its copies |
| `tray.rs` ✓ | What a click on the tray icon and its menu entries do |
| `linux_tray.rs` ✓ | The icon and its menu on Linux |
| `native_tray.rs` ✓ | The same on Windows and macOS |
| `single_instance.rs` ✓ | A second start shows the window of the first |
| `startup_smoke.rs` ✓ | The startup check of the packages |
| `platform.rs` ✓ | What differs between systems: prerequisites, Wayland, sign-in port, terminals, file dialogs, notifications |
| `work_area.rs` ✓ | Usable screen area without panels |
| `characterization_tests.rs` ✓ | Exact file formats and popup placement, as tests |
| `test_samples.rs` ✓ | Remotes and folders for tests |

## Frontend: `app/src`

| File | Owns |
| --- | --- |
| `main.ts` ✓ | The entry of both windows. Chooses between the start and the smoke. No file imports it |
| `startup.ts` ✓ | The steps of the start, in order |
| `native_events.ts` ✓ | Events from the native side, the tray and the other window, and what each one does |
| `license_gate.ts` ✓ | Locking the app, renewing the license, and going on afterwards |
| `prerequisites.ts` ✓ | The dialog that waits for rclone |
| `page.ts` ✓ | Draws the page: list of remotes with its bars, file browser beside it |
| `toolbar.ts` ✓ | Menu bar and buttons at the top |
| `window_size.ts` ✓ | Measures the page for the native side, which sets the size of the windows |
| `appearance.ts` ✓ | Changing, applying and saving theme and zoom |
| `app_settings.ts` ✓ | Opens settings and shortcuts, and applies what was saved |
| `backend.ts` ✓ | Every command and event |
| `sample_data.ts` ✓ | What `backend.ts` returns in a plain browser |
| `remote_state.ts` ✓ | The list of remotes, which one is chosen, and what is wrong with each |
| `browser_state.ts` ✓ | What the file browser shows, and the last listing of each folder |
| `search_state.ts` ✓ | Text and results of the two searches |
| `settings_state.ts` ✓ | The settings that apply now, and which window this page is |
| `license_state.ts` ✓ | The license, and whether the app is locked |
| `model.ts` ✓ | Shared types and small formatters |
| `add_remote_dialog.ts` ✓ | The form for adding and changing a remote: choosing the provider, saving |
| `provider_fields.ts` ✓ | What the form asks for each provider. A new provider or field goes here |
| `oauth_fields.ts` ✓ | The same for providers with a sign-in in the browser |
| `form_fields.ts` ✓ | Controls and rows for the forms of remotes and the app settings |
| `add_remote_tutorial.ts` ✓ | The tutorial inside the form |
| `google_account_dialog.ts` ✓ | The settings of a Google account with Drive and Photos |
| `google_remotes.ts` ✓ | Which remotes share one card (Google and iCloud) |
| `remote_auth.ts` ✓ | OAuth client choices, and what to show for an error |
| `remote_list.ts` ✓ | The cards of the remotes, their order, and moving through them |
| `remote_mount.ts` ✓ | Mounting and releasing, and the service that a card shows |
| `remote_sign_in.ts` ✓ | Signing in, rclone's questions, and showing that a remote needs a sign-in |
| `remote_settings.ts` ✓ | Adding, changing and deleting remotes: what happens around the forms |
| `remote_usage.ts` ✓ | Loads the storage usage in the background |
| `search.ts` ✓ | Both searches: field, results, and showing a result in the file browser |
| `focus.ts` ✓ | Which part has the keyboard focus, and giving it back |
| `keyboard.ts` ✓ | Keys and mouse wheel for the whole page |
| `browser_pane.ts` ✓ | Draws the file browser, and handles its keys |
| `browser_navigation.ts` ✓ | Chooses the remote and folder that are shown, and loads them |
| `browser_memory.ts` ✓ | Folder and file that were chosen last in each remote |
| `file_list.ts` ✓ | The list of files, with only the visible rows on the page |
| `file_actions.ts` ✓ | Copy, delete, rename, new files, offline copies; their buttons and menu |
| `same_names.ts` ✓ | The question when names are taken in a folder where files arrive |
| `file_drag.ts` ✓ | Dragging files out to another program, and in from one |
| `offline_files.ts` ✓ | Sync of files kept on this device, and conflicts |
| `sign_in_panel.ts` ✓ | The panel over the files until the user has signed in |
| `dom.ts` ✓ | Making elements, a time limit for a reply, the short message at the bottom |
| `dialogs.ts` ✓ | Dialog frame, focus trap, confirm and prompt |
| `scaled_select.ts` ✓ | The drop-down list of a select field |
| `settings_dialog.ts`, `shortcuts_dialog.ts` ✓ | Their dialogs |
| `license_dialog.ts` ✓ | The key, activation and the devices of a license |
| `notices.ts` ✓ | Notices from the server: list, single notice, mark on the button, regular check |
| `config_bundle.ts` ✓ | Export, import and sync of the configuration |
| `help_dialogs.ts` ✓ | Output of rclone, About, and the bug or crash report |
| `tutorial.ts` ✓ | The hint to add the first remote |
| `context_menu.ts` ✓ | The menu at the pointer, and its keys |
| `remote_hover.ts` ✓ | Whether the pointer may choose a remote by being over it |
| `shortcuts.ts` ✓ | The one list of keyboard shortcuts, and matching |
| `geometry.ts` ✓ | Sizes at each zoom step |
| `icons.ts` ✓ | Provider, action and file icons |
| `license_startup.ts`, `license_key_paste.ts` ✓ | Renewal at launch; pasting a key |
| `startup_smoke.ts` ✓ | The page's part of the startup smoke |
| `remote_dialog_smoke.ts` ✓ | Checks of the forms, used by the startup smoke |

## Website and its API

The website is plain files in `web/`, without a build step. Cloudflare Pages runs the files in `functions/`: the path of
a file is its address, and `_lib/` holds what they share.

| Files | Owns |
| --- | --- |
| `web/script.js` ✓ | All behavior of the page |
| `web/tools/` ✓ | Publishing installers, notices, checks and tests |
| `functions/api/license/`, `functions/api/checkout.js` ✓ | Purchases, devices and tokens |
| `functions/api/report.js`, `functions/_lib/reports.js` ✓ | Reports from the app and the website |
| `functions/api/notices.js`, `functions/_lib/notices.js` ✓ | Notices |
| `functions/api/releases.js`, `functions/api/download/` ✓ | Release list and downloads |
| `functions/api/health.js` ✓ | What is configured |

Prices are in both `web/script.js` and `functions/api/checkout.js`. The license tables are in both `web/schema.sql` and
`functions/_lib/license-schema.js`.

## Checks

`app/scripts/gate.mjs` runs all app checks. See
[Local checks on Linux](../app/DEVELOPMENT.md#local-checks-on-linux). Website checks are separate:
[web/README.md](../web/README.md).

`app/scripts/google-demo/record.py` records the videos that Google asks for before it verifies the Google Photos and
Google Drive permissions. The scenes are in `photos.py` and `drive.py`, what they share is in `recording.py`, and
`browser.py` controls the browser. See
[OAuth clients](../app/docs/oauth-clients.md#verification-videos-for-google).

`app/scripts/homepage-demo/record.py` records the homepage product demo with disposable sample
remotes, using the isolated desktop from `google-demo/`. See [Website demo video](../web/README.md#demo-video).
