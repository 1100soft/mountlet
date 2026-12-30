//! The tray icon and its menu on Windows and macOS.

use crate::app_state::{AppState, Remote};
use crate::remotes::configured_remotes;
use crate::tray::{clicked, quit, send_command, status_text};
use crate::window_placement::cache_tray_anchor;
use crate::windows::show_window_stack;
use tauri::menu::{IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, Wry};

/// Starts the ID of an entry that runs in the page. The handler also gets events of
/// other menus, such as the one that Tauri adds on macOS.
const COMMAND: &str = "command:";

pub(crate) fn install(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or("the application icon is unavailable")?;
    TrayIconBuilder::with_id("mountlet")
        .icon(icon)
        .tooltip(status_text(app))
        .menu(&build_menu(app)?)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_window_stack(app),
            "quit" => quit(app),
            id => {
                if let Some(command) = id.strip_prefix(COMMAND) {
                    send_command(app, command);
                }
            }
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
                if button == MouseButton::Left {
                    clicked(app, position.x, position.y);
                } else {
                    cache_tray_anchor(app, position.x, position.y);
                    let _ = app.emit("tray-anchor-changed", ());
                }
            }
        })
        .build(app)?;
    Ok(())
}

pub(crate) fn refresh(app: &AppHandle) -> Result<(), String> {
    let update = || {
        let menu = build_menu(app)?;
        if let Some(tray) = app.tray_by_id("mountlet") {
            tray.set_menu(Some(menu))?;
            tray.set_tooltip(Some(status_text(app)))?;
        }
        Ok(())
    };
    update().map_err(|error: tauri::Error| error.to_string())
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let remotes = configured_remotes(&app.state::<AppState>())
        .iter()
        .map(|remote| remote_menu(app, remote))
        .collect::<Result<Vec<_>, _>>()?;
    let remotes: Vec<_> = remotes
        .iter()
        .map(|menu| menu as &dyn IsMenuItem<Wry>)
        .collect();
    let app_menu = submenu(
        app,
        "App",
        &[
            entry(app, "license", "License")?,
            entry(app, "about", "About Mountlet")?,
            entry(app, "report-bug", "Report bug")?,
        ],
    )?;
    let config_menu = submenu(
        app,
        "Config",
        &[
            entry(app, "settings", "App settings")?,
            entry(app, "shortcuts", "Keyboard shortcuts")?,
            entry(app, "export-config", "Export config bundle")?,
            entry(app, "import-config", "Import config bundle")?,
        ],
    )?;
    Menu::with_items(
        app,
        &[
            &MenuItem::with_id(app, "show", "Show Mountlet", true, None::<&str>)?,
            &entry(app, "refresh", "Update status")?,
            &PredefinedMenuItem::separator(app)?,
            &entry(app, "mount-all", "Mount all")?,
            &entry(app, "unmount-all", "Unmount all")?,
            &Submenu::with_items(app, "Remotes", !remotes.is_empty(), &remotes)?,
            &entry(app, "add-remote", "Add remote")?,
            &PredefinedMenuItem::separator(app)?,
            &app_menu,
            &config_menu,
            &PredefinedMenuItem::separator(app)?,
            &MenuItem::with_id(app, "quit", "Quit Mountlet", true, None::<&str>)?,
        ],
    )
}

fn remote_menu(app: &AppHandle, remote: &Remote) -> tauri::Result<Submenu<Wry>> {
    let action =
        |name: &str, label: &str| entry(app, &format!("remote-action:{name}:{}", remote.id), label);
    let folder = action("folder", "Open mounted folder")?;
    folder.set_enabled(remote.mounted)?;
    submenu(
        app,
        &format!("{} ({})", remote.name, remote.provider_label),
        &[
            action("select", "Open in Mountlet")?,
            action("mount", if remote.mounted { "Unmount" } else { "Mount" })?,
            folder,
            action("web", "Open in web")?,
            action("sync", "Sync cached files now")?,
            action("remove-offline", "Remove offline files")?,
            action("clear-cache", "Clear resolved cache")?,
            action("config", "Config")?,
            action("reauth", "Reauthenticate")?,
        ],
    )
}

fn entry(app: &AppHandle, command: &str, label: &str) -> tauri::Result<MenuItem<Wry>> {
    MenuItem::with_id(
        app,
        format!("{COMMAND}{command}"),
        label,
        true,
        None::<&str>,
    )
}

fn submenu(app: &AppHandle, label: &str, items: &[MenuItem<Wry>]) -> tauri::Result<Submenu<Wry>> {
    let items: Vec<_> = items
        .iter()
        .map(|item| item as &dyn IsMenuItem<Wry>)
        .collect();
    Submenu::with_items(app, label, true, &items)
}
