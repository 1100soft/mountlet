//! Starts Mountlet: connects the modules, the page and the system. The code itself is in
//! the modules. `docs/architecture.md` says which one owns what.
//!
//! A new command also needs its line in `generate_handler!` below.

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
#[cfg(not(target_os = "linux"))]
mod native_tray;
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
mod single_instance;
mod start_at_login;
mod startup_smoke;
#[cfg(test)]
mod test_samples;
mod toml_text;
mod tray;
mod window_geometry;
mod window_placement;
mod windows;
mod work_area;

use app_state::AppState;
use single_instance::{acquire_instance_listener, serve_show_requests};
use std::path::Path;
use tauri::Manager;

/// For `--license-diagnostics` in `main.rs`.
pub fn write_license_diagnostics(path: &Path) -> Result<(), String> {
    license::write_diagnostics(path)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let Some(listener) = acquire_instance_listener() else {
        return;
    };
    // Only the process that owns the single-instance listener starts a log
    // session. A second launch must not split the running process's report log.
    diagnostics::begin_runtime_log_session();
    diagnostics::install_panic_log();
    // The page starts only after this, so the first list is complete.
    if let Some(config) = rclone_config::default_rclone_config_path() {
        icloud_accounts::prepare_companions(&config);
    }
    let mut state = remotes::startup_state();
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
            tray::install(app)?;
            if let Some(main) = app.get_webview_window("main") {
                main.set_skip_taskbar(true)?;
            }
            serve_show_requests(listener, app.handle().clone());
            Ok(())
        })
        .on_window_event(windows::handle_window_event)
        .invoke_handler(tauri::generate_handler![
            startup_smoke::startup_smoke_enabled,
            startup_smoke::complete_startup_smoke,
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
            tray::refresh_tray_menu,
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
            tray::quit_app,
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
