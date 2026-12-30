use std::env;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
#[cfg(not(target_os = "linux"))]
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
#[cfg(not(target_os = "linux"))]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
#[cfg(not(target_os = "linux"))]
use tauri::Emitter;
use tauri::Manager;

mod app_settings;
mod app_state;
mod browser_memory;
mod build_info;
mod child_process;
mod config_bundle;
mod config_sync;
mod desktop_shell;
mod diagnostics;
mod file_changes;
mod file_managers;
mod folders;
mod google_accounts;
mod icloud_accounts;
mod json_file;
mod license;
#[cfg(target_os = "linux")]
mod linux_tray;
mod metadata_index;
mod mount_settings;
mod mounts;
mod notices;
mod oauth_clients;
mod offline_files;
mod offline_manifest;
mod offline_sync;
mod paths;
mod platform;
mod provider_fields;
mod rclone_config;
mod rclone_messages;
mod rclone_process;
mod redaction;
mod remote_paths;
mod remote_settings;
mod remotes;
mod sign_in;
mod start_at_login;
#[cfg(test)]
mod test_samples;
mod toml_text;
mod window_geometry;
mod window_placement;
mod windows;
mod work_area;
use app_settings::app_settings;
use app_state::{run_on_main_async, AppState};
use build_info::build_id;
use diagnostics::{begin_runtime_log_session, install_panic_log, mark_clean_shutdown};
use icloud_accounts::share_icloud_session;
use paths::{mountlet_config_dir, mountlet_state_dir, offline_root};
use rclone_config::{default_rclone_config_path, parse_rclone_config};
use rclone_process::find_rclone;
use remote_paths::{path_is_mounted, remote_mount_path};
use remotes::{configured_remotes, discover_state};
#[cfg(not(target_os = "linux"))]
use window_placement::cache_tray_anchor;
use windows::show_window_stack;
#[cfg(not(target_os = "linux"))]
use windows::toggle_window_stack;

const TRAY_ACTIVATE_DEBOUNCE: Duration = Duration::from_millis(280);

#[tauri::command]
fn startup_smoke_enabled() -> bool {
    env::var_os("MOUNTLET_STARTUP_SMOKE").is_some()
}

#[tauri::command]
fn complete_startup_smoke(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    checks: Vec<String>,
) -> Result<bool, String> {
    let Some(marker) = env::var_os("MOUNTLET_STARTUP_SMOKE") else {
        return Ok(false);
    };
    let main_window_ready = app.get_webview_window("main").is_some();
    let main_window_visible = app
        .get_webview_window("main")
        .and_then(|window| window.is_visible().ok())
        .unwrap_or(false);
    let remote_count = state
        .remotes
        .read()
        .map_err(|_| "Remote state is unavailable")?
        .len();
    #[cfg(target_os = "macos")]
    let expected_checks = [
        "app-version",
        "remote-state",
        "preferences",
        "settings",
        "settings-compatibility",
        "shortcuts",
        "license",
        "report-preview",
        "tray-menu",
        "remote-settings-fields",
        "remote-hover-selection",
        "add-remote-fields",
        "frontend-render",
        "startup-window-visible",
    ];
    #[cfg(not(target_os = "macos"))]
    let expected_checks = [
        "app-version",
        "remote-state",
        "preferences",
        "settings",
        "settings-compatibility",
        "shortcuts",
        "license",
        "report-preview",
        "tray-menu",
        "remote-settings-fields",
        "remote-hover-selection",
        "add-remote-fields",
        "frontend-render",
        "startup-window-visible",
        "desktop-hints",
        "prerequisites",
    ];
    if !expected_checks
        .iter()
        .all(|expected| checks.iter().any(|check| check == expected))
    {
        return Err(format!("Startup smoke checks are incomplete: {checks:?}"));
    }
    let settings = app_settings();
    let result = serde_json::json!({
        "version": env!("CARGO_PKG_VERSION"),
        "buildId": build_id(),
        "frontendReady": true,
        "mainWindowReady": main_window_ready,
        "mainWindowVisible": main_window_visible,
        "remoteStateReady": true,
        "remoteCount": remote_count,
        "windowMode": settings.window_mode,
        "theme": settings.theme,
        "offlineRootReady": offline_root().is_some(),
        "behaviorChecks": checks,
        "behaviorComplete": true,
    });
    let marker = PathBuf::from(marker);
    if let Some(parent) = marker.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    fs::write(
        marker,
        serde_json::to_vec_pretty(&result).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    let handle = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        handle.exit(0);
    });
    Ok(true)
}

#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    mark_clean_shutdown();
    app.exit(0);
}

pub(crate) fn tray_activate_is_duplicate(app: &tauri::AppHandle) -> bool {
    let now = Instant::now();
    let state = app.state::<AppState>();
    let Ok(mut last) = state.last_tray_activate.lock() else {
        return false;
    };
    if last.is_some_and(|previous| now.saturating_duration_since(previous) < TRAY_ACTIVATE_DEBOUNCE)
    {
        return true;
    }
    *last = Some(now);
    false
}

pub(crate) fn tray_status_tooltip(app: &tauri::AppHandle) -> String {
    let configured = configured_remotes(&app.state::<AppState>());
    let mounted = configured
        .iter()
        .filter(|remote| {
            remote_mount_path(&remote.id)
                .map(|path| path_is_mounted(&path))
                .unwrap_or(false)
        })
        .map(|remote| remote.name.as_str())
        .collect::<Vec<_>>();
    if configured.is_empty() {
        "Mountlet".into()
    } else if mounted.is_empty() {
        format!("Mountlet - {} remotes", configured.len())
    } else {
        format!(
            "Mountlet - {} mounted: {}",
            mounted.len(),
            mounted.join(", ")
        )
    }
}

#[cfg(not(target_os = "linux"))]
fn build_tray_menu<M: Manager<tauri::Wry>>(app: &M) -> tauri::Result<Menu<tauri::Wry>> {
    let show = MenuItem::with_id(app, "show", "Show Mountlet", true, None::<&str>)?;
    let refresh = MenuItem::with_id(app, "refresh", "Update status", true, None::<&str>)?;
    let mount_all = MenuItem::with_id(app, "mount-all", "Mount all", true, None::<&str>)?;
    let unmount_all = MenuItem::with_id(app, "unmount-all", "Unmount all", true, None::<&str>)?;
    let add_remote = MenuItem::with_id(app, "add-remote", "Add remote", true, None::<&str>)?;
    let license = MenuItem::with_id(app, "license", "License", true, None::<&str>)?;
    let about = MenuItem::with_id(app, "about", "About Mountlet", true, None::<&str>)?;
    let report_bug = MenuItem::with_id(app, "report-bug", "Report bug", true, None::<&str>)?;
    let settings = MenuItem::with_id(app, "settings", "App settings", true, None::<&str>)?;
    let shortcuts = MenuItem::with_id(app, "shortcuts", "Keyboard shortcuts", true, None::<&str>)?;
    let export_config = MenuItem::with_id(
        app,
        "export-config",
        "Export config bundle",
        true,
        None::<&str>,
    )?;
    let import_config = MenuItem::with_id(
        app,
        "import-config",
        "Import config bundle",
        true,
        None::<&str>,
    )?;
    let app_menu = Submenu::with_items(app, "App", true, &[&license, &about, &report_bug])?;
    let config_menu = Submenu::with_items(
        app,
        "Config",
        true,
        &[&settings, &shortcuts, &export_config, &import_config],
    )?;
    let remote_items = configured_remotes(&app.state::<AppState>())
        .iter()
        .map(|remote| {
            let select = MenuItem::with_id(
                app,
                format!("remote-action:select:{}", remote.id),
                "Open in Mountlet",
                true,
                None::<&str>,
            )?;
            let mount = MenuItem::with_id(
                app,
                format!("remote-action:mount:{}", remote.id),
                if remote.mounted { "Unmount" } else { "Mount" },
                true,
                None::<&str>,
            )?;
            let folder = MenuItem::with_id(
                app,
                format!("remote-action:folder:{}", remote.id),
                "Open mounted folder",
                remote.mounted,
                None::<&str>,
            )?;
            let web = MenuItem::with_id(
                app,
                format!("remote-action:web:{}", remote.id),
                "Open in web",
                true,
                None::<&str>,
            )?;
            let config = MenuItem::with_id(
                app,
                format!("remote-action:config:{}", remote.id),
                "Config",
                true,
                None::<&str>,
            )?;
            let reauth = MenuItem::with_id(
                app,
                format!("remote-action:reauth:{}", remote.id),
                "Reauthenticate",
                true,
                None::<&str>,
            )?;
            let sync = MenuItem::with_id(
                app,
                format!("remote-action:sync:{}", remote.id),
                "Sync cached files now",
                true,
                None::<&str>,
            )?;
            let remove_offline = MenuItem::with_id(
                app,
                format!("remote-action:remove-offline:{}", remote.id),
                "Remove offline files",
                true,
                None::<&str>,
            )?;
            let clear_cache = MenuItem::with_id(
                app,
                format!("remote-action:clear-cache:{}", remote.id),
                "Clear resolved cache",
                true,
                None::<&str>,
            )?;
            Submenu::with_items(
                app,
                format!("{} ({})", remote.name, remote.provider_label),
                true,
                &[
                    &select,
                    &mount,
                    &folder,
                    &web,
                    &sync,
                    &remove_offline,
                    &clear_cache,
                    &config,
                    &reauth,
                ],
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    let remote_refs = remote_items
        .iter()
        .map(|item| item as &dyn IsMenuItem<_>)
        .collect::<Vec<_>>();
    let remotes_menu = Submenu::with_items(app, "Remotes", !remote_refs.is_empty(), &remote_refs)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Mountlet", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let separator_two = PredefinedMenuItem::separator(app)?;
    let separator_three = PredefinedMenuItem::separator(app)?;
    Menu::with_items(
        app,
        &[
            &show,
            &refresh,
            &separator,
            &mount_all,
            &unmount_all,
            &remotes_menu,
            &add_remote,
            &separator_two,
            &app_menu,
            &config_menu,
            &separator_three,
            &quit,
        ],
    )
}

#[tauri::command]
async fn refresh_tray_menu(app: tauri::AppHandle) -> Result<(), String> {
    let ui = app.clone();
    run_on_main_async(app, move || refresh_tray_menu_on_main(&ui)).await?
}

fn refresh_tray_menu_on_main(app: &tauri::AppHandle) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        linux_tray::refresh(app);
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let menu = build_tray_menu(app).map_err(|error| error.to_string())?;
        if let Some(tray) = app.tray_by_id("mountlet") {
            tray.set_menu(Some(menu))
                .map_err(|error| error.to_string())?;
            tray.set_tooltip(Some(tray_status_tooltip(app)))
                .map_err(|error| error.to_string())?;
        }
        Ok(())
    }
}

fn install_native_tray(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "linux")]
    {
        linux_tray::install(app.handle().clone());
        Ok(())
    }
    #[cfg(not(target_os = "linux"))]
    {
        let menu = build_tray_menu(app)?;
        let icon = app
            .default_window_icon()
            .cloned()
            .ok_or("the application icon is unavailable")?;
        TrayIconBuilder::with_id("mountlet")
            .icon(icon)
            .tooltip(tray_status_tooltip(app.handle()))
            .menu(&menu)
            .show_menu_on_left_click(false)
            .on_menu_event(|app, event| match event.id().as_ref() {
                "show" => show_window_stack(app),
                "refresh" | "mount-all" | "unmount-all" | "add-remote" | "settings" | "license"
                | "about" | "report-bug" | "shortcuts" | "export-config" | "import-config" => {
                    show_window_stack(app);
                    let _ = app.emit("tray-command", event.id().as_ref());
                }
                "quit" => {
                    mark_clean_shutdown();
                    app.exit(0)
                }
                id if id.starts_with("select-remote:") || id.starts_with("remote-action:") => {
                    show_window_stack(app);
                    let _ = app.emit("tray-command", id);
                }
                _ => {}
            })
            .on_tray_icon_event(|tray, event| {
                if let TrayIconEvent::Click {
                    position,
                    button,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    let app = tray.app_handle();
                    cache_tray_anchor(app, position.x, position.y);
                    let _ = app.emit("tray-anchor-changed", ());
                    if button == MouseButton::Left {
                        if tray_activate_is_duplicate(app) {
                            return;
                        }
                        toggle_window_stack(app);
                    }
                }
            })
            .build(app)?;
        Ok(())
    }
}

pub fn write_license_diagnostics(path: &Path) -> Result<(), String> {
    license::write_diagnostics(path)
}

const INSTANCE_ADDRESS: &str = "127.0.0.1:47653";
const INSTANCE_SHOW_REQUEST: &[u8] = b"mountlet-v1 show\n";
const INSTANCE_SHOW_RESPONSE: &[u8] = b"mountlet-v1 ok\n";

fn acquire_instance_listener() -> Option<TcpListener> {
    match TcpListener::bind(INSTANCE_ADDRESS) {
        Ok(listener) => Some(listener),
        Err(error) if error.kind() == ErrorKind::AddrInUse => {
            let existing = TcpStream::connect_timeout(
                &INSTANCE_ADDRESS.parse().expect("valid instance address"),
                Duration::from_millis(500),
            )
            .and_then(|mut stream| {
                stream.set_read_timeout(Some(Duration::from_millis(500)))?;
                stream.write_all(INSTANCE_SHOW_REQUEST)?;
                let mut response = [0u8; 15];
                stream.read_exact(&mut response)?;
                Ok(response == INSTANCE_SHOW_RESPONSE)
            })
            .unwrap_or(false);
            if existing {
                eprintln!("[mountlet] The running Mountlet instance was asked to show.");
                None
            } else {
                // A stale/foreign listener must not make a desktop application
                // silently disappear. This process still runs, but does not
                // claim the fixed single-instance endpoint.
                eprintln!("[mountlet] {INSTANCE_ADDRESS} belongs to another process; continuing without the fixed listener.");
                TcpListener::bind("127.0.0.1:0").ok()
            }
        }
        Err(error) => {
            eprintln!("[mountlet] Could not create the instance listener: {error}");
            TcpListener::bind("127.0.0.1:0").ok()
        }
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let Some(listener) = acquire_instance_listener() else {
        return;
    };
    // Only the process that owns the single-instance listener starts a log
    // session. A second launch must not split the running process's report log.
    begin_runtime_log_session();
    install_panic_log();
    // Sample remotes belong exclusively to the browser preview and tests. A
    // native launch with no rclone configuration must never display invented
    // accounts or let the user act on them.
    if let Some(config) = default_rclone_config_path() {
        if let Ok(sections) = parse_rclone_config(&config) {
            for (id, fields) in sections {
                if fields
                    .get("type")
                    .is_some_and(|value| value == "iclouddrive")
                {
                    if let Err(error) = share_icloud_session(&config, &id, false) {
                        eprintln!("[mountlet] Could not prepare iCloud services: {error}");
                    }
                }
            }
        }
    }
    let mut state = discover_state()
        .unwrap_or_else(|| AppState::new(Some(find_rclone()), default_rclone_config_path()));
    state.instance_listener = listener.try_clone().ok();
    tauri::Builder::default()
        .plugin(tauri_plugin_drag::init())
        .manage(state)
        .setup(move |app| {
            // Disconnected FUSE/WinFsp mounts can block directory enumeration.
            // Keep housekeeping away from Tauri's command registration and event
            // loop so a stale mount cannot leave a visible but inert webview.
            let cleanup_handle = app.handle().clone();
            std::thread::spawn(move || {
                mounts::cleanup_stale_mounts(&cleanup_handle.state::<AppState>());
            });
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            install_native_tray(app)?;
            if let Some(main) = app.get_webview_window("main") {
                main.set_skip_taskbar(true)?;
            }
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                for connection in listener.incoming() {
                    let Ok(mut connection) = connection else {
                        break;
                    };
                    let mut request = [0u8; 17];
                    if connection.read_exact(&mut request).is_err()
                        || request != INSTANCE_SHOW_REQUEST
                    {
                        continue;
                    }
                    let _ = connection.write_all(INSTANCE_SHOW_RESPONSE);
                    eprintln!("[mountlet] Existing instance received a show request.");
                    let app = handle.clone();
                    if let Err(error) = handle.run_on_main_thread(move || show_window_stack(&app)) {
                        eprintln!("[mountlet] Could not dispatch show request: {error}");
                    }
                }
            });
            Ok(())
        })
        .on_window_event(windows::handle_window_event)
        .invoke_handler(tauri::generate_handler![
            startup_smoke_enabled,
            complete_startup_smoke,
            remotes::list_remotes,
            remotes::refresh_remote_usage,
            remotes::remote_registration_order,
            remotes::auto_mount_remote_ids,
            remotes::reorder_remotes,
            remote_settings::load_remote_config,
            remote_settings::save_remote_config,
            remote_settings::create_remote,
            google_accounts::ensure_google_pair,
            google_accounts::reconcile_google_remotes,
            oauth_clients::oauth_client_availability,
            remote_settings::delete_remote,
            diagnostics::rclone_output,
            diagnostics::app_version,
            windows::show_startup_windows,
            desktop_shell::clipboard_text,
            license::license_default_device_label,
            diagnostics::bug_report_preview,
            diagnostics::submit_bug_report,
            diagnostics::unreported_crash,
            diagnostics::mark_crash_reported,
            refresh_tray_menu,
            license::license_status,
            license::refresh_license,
            license::activate_license,
            license::license_devices,
            license::deactivate_license_device,
            notices::notification_history,
            notices::poll_notifications,
            notices::mark_notification_seen,
            notices::mark_notifications_seen,
            notices::delete_notification,
            app_settings::load_preferences,
            app_settings::load_app_settings,
            app_settings::save_app_settings,
            app_settings::load_shortcuts,
            desktop_shell::open_config_file,
            desktop_shell::open_config_backup_folder,
            config_sync::export_config_bundle,
            config_sync::import_config_bundle,
            config_sync::push_config_sync,
            config_sync::pull_config_sync,
            config_sync::config_sync_status,
            desktop_shell::open_external,
            quit_app,
            browser_memory::load_browser_memory,
            browser_memory::persist_browser_memory,
            folders::list_folder,
            metadata_index::search_index,
            metadata_index::start_initial_metadata_index,
            browser_memory::remember_selection,
            mounts::toggle_mount,
            desktop_shell::open_remote_web,
            sign_in::config_wizard_step,
            sign_in::reauthenticate_remote,
            windows::set_browser_window,
            windows::set_browser_state,
            windows::get_browser_state,
            windows::focus_window,
            windows::set_window_pinned,
            windows::browser_window_side,
            window_placement::apply_window_layout,
            folders::invalidate_folder,
            file_changes::rename_entry,
            file_changes::create_folder,
            file_changes::create_file,
            file_changes::delete_entry,
            file_changes::transfer_entry,
            file_changes::upload_local_paths,
            offline_files::make_offline,
            offline_files::materialize_entries_for_drag,
            desktop_shell::drag_preview_icon,
            offline_files::remove_offline,
            offline_files::remove_all_offline,
            offline_files::clear_cache,
            offline_sync::sync_offline,
            offline_sync::changed_offline_remotes,
            offline_sync::detect_remote_cache_changes,
            offline_sync::resolve_offline_conflict,
            offline_files::open_entry,
            mounts::open_mounted_folder,
            desktop_shell::check_prerequisites,
            desktop_shell::desktop_hints,
            sign_in::oauth_port_status,
            sign_in::terminate_oauth_rclone,
            oauth_clients::drive_oauth_sources,
            desktop_shell::list_file_managers,
            sign_in::open_rclone_config_terminal,
            desktop_shell::pick_config_bundle_path,
            desktop_shell::show_desktop_notification,
            desktop_shell::file_icon_data_url,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Mountlet");
}

#[cfg(test)]
mod characterization_tests;

#[cfg(test)]
mod tests {
    use crate::test_samples::sample_state;

    #[test]
    fn large_folder_is_an_immutable_backend_snapshot() {
        let state = sample_state();
        let folders = state.folders.blocking_read();
        let entries = folders
            .get(&("drive-ehol".into(), "Projects".into()))
            .unwrap();
        assert_eq!(entries.len(), 2500);
        assert_eq!(entries.first().unwrap().name, "Project 0001.txt");
        assert_eq!(entries.last().unwrap().name, "Project 2500.txt");
    }

    #[tokio::test]
    async fn selections_are_constant_size_state_not_folder_rewrites() {
        let state = sample_state();
        let key = ("drive-ehol".to_string(), "Projects".to_string());
        state.selections.write().await.insert(key.clone(), 2499);
        assert_eq!(state.selections.read().await.get(&key), Some(&2499));
        assert_eq!(state.folders.read().await.get(&key).unwrap().len(), 2500);
    }
}
