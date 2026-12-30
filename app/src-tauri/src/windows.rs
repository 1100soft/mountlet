//! The two windows, `main` and `browser`: creating, showing, hiding, focus and pinning.
//!
//! Everything here runs on the UI thread. The windows are hidden, never closed. The
//! browser window exists only after the person chose two windows.

use crate::app_settings::app_settings;
use crate::app_state::{run_on_main_async, AppState};
use crate::platform;
use crate::window_placement::{main_window_moved, relayout_from_cache, seed_tray_anchor_from_os};
use tauri::{Emitter, Manager};

/// The page calls this when it is ready to be seen.
#[tauri::command]
pub(crate) async fn show_startup_windows(app: tauri::AppHandle) -> Result<(), String> {
    let ui = app.clone();
    run_on_main_async(app, move || {
        if ui.get_webview_window("main").is_none() {
            return Err("main window is unavailable".into());
        }
        show_window_stack(&ui);
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        crate::window_placement::follow_tray_at_startup(&ui);
        Ok(())
    })
    .await?
}

pub(crate) fn handle_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    match event {
        tauri::WindowEvent::Focused(true) => {
            remember_focus(&window.state::<AppState>(), window.label());
        }
        tauri::WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            if window.label() == "main" {
                hide_window_stack(window.app_handle());
            } else {
                let _ = window.hide();
            }
        }
        tauri::WindowEvent::Moved(position) if window.label() == "main" => {
            main_window_moved(window, (position.x, position.y));
        }
        _ => {}
    }
}

fn remember_focus(state: &AppState, label: &str) {
    if let Ok(mut focused) = state.last_focused_window.lock() {
        *focused = label.to_string();
    }
}

pub(crate) fn toggle_window_stack(app: &tauri::AppHandle) {
    let visible = app
        .get_webview_window("main")
        .is_some_and(|window| window.is_visible().unwrap_or(false));
    if visible {
        hide_window_stack(app);
    } else {
        show_window_stack(app);
    }
}

pub(crate) fn hide_window_stack(app: &tauri::AppHandle) {
    // Capture the native truth immediately before hiding. Focus events emitted
    // while two windows are being shown/hidden are not a reliable indication
    // of the window the user last interacted with.
    let windows = ["browser", "main"].map(|label| app.get_webview_window(label));
    let focused = windows
        .iter()
        .flatten()
        .find(|window| window.is_focused().unwrap_or(false));
    if let Some(window) = focused {
        remember_focus(&app.state::<AppState>(), window.label());
    }
    for window in windows.iter().flatten() {
        let _ = window.hide();
    }
}

/// Shows the windows beside the tray icon and gives the keyboard to the one that had it
/// last. Also brings windows to the front that are visible already.
pub(crate) fn show_window_stack(app: &tauri::AppHandle) {
    let Some(main) = app.get_webview_window("main") else {
        eprintln!("[mountlet] Main window is unavailable.");
        return;
    };
    let state = app.state::<AppState>();
    let was_visible = main.is_visible().unwrap_or(false);
    let first_show = state
        .window_stack_shown
        .lock()
        .map_or(true, |mut shown| !std::mem::replace(&mut *shown, true));
    let browser = (app_settings().window_mode == "multiple")
        .then(|| app.get_webview_window("browser"))
        .flatten();
    if !was_visible {
        if let Ok(mut anchor) = state.window_anchor.lock() {
            anchor.user_placed = false;
        }
        seed_tray_anchor_from_os(app);
    }
    if let Err(error) = main.show() {
        eprintln!("[mountlet] Could not show main window: {error}");
    }
    if let Err(error) = main.unminimize() {
        eprintln!("[mountlet] Could not unminimize main window: {error}");
    }
    if !was_visible {
        let _ = relayout_from_cache(app);
    }
    if let Some(browser) = &browser {
        let _ = browser.show();
        let _ = browser.unminimize();
    }
    // Present the whole stack, not only the pane that should receive keys.
    // In two-window mode the parent can otherwise stay behind another app.
    #[cfg(target_os = "linux")]
    for window in [Some(&main), browser.as_ref()].into_iter().flatten() {
        if let Ok(native) = window.gtk_window() {
            present_linux_window(&native);
        }
    }
    let browser_had_focus = !first_show
        && state
            .last_focused_window
            .lock()
            .is_ok_and(|focused| *focused == "browser");
    let focused = browser.filter(|_| browser_had_focus).unwrap_or(main);
    activate_window_keyboard(&focused);
    remember_focus(&state, focused.label());
    let _ = focused.emit("restore-keyboard-focus", first_show);
    if !was_visible {
        let _ = app.emit("tray-anchor-changed", ());
    }
}

#[tauri::command]
pub(crate) async fn focus_window(label: String, app: tauri::AppHandle) -> Result<(), String> {
    let ui = app.clone();
    run_on_main_async(app, move || {
        let window = ui
            .get_webview_window(&label)
            .ok_or_else(|| format!("{label} window is unavailable"))?;
        remember_focus(&ui.state::<AppState>(), &label);
        window.show().map_err(|error| error.to_string())?;
        activate_window_keyboard(&window);
        Ok(())
    })
    .await?
}

fn activate_window_keyboard(window: &tauri::WebviewWindow) {
    let _ = window.set_focus();
    #[cfg(target_os = "linux")]
    activate_linux_keyboard(window);
}

#[cfg(target_os = "linux")]
fn activate_linux_keyboard(window: &tauri::WebviewWindow) {
    use gtk::prelude::{Cast, WidgetExt};
    let Ok(gtk_window) = window.gtk_window() else {
        return;
    };
    // Tao's set_focus is a no-op while get_visible() is still false, which is
    // the first-show case: show() is queued and the window has never been mapped.
    // Present and grab WebKit focus synchronously on the GTK thread instead.
    gtk_window.show_all();
    present_linux_window(&gtk_window);
    grab_webkit_focus(gtk_window.upcast_ref());
    // `show_all` only queues the initial map. Activate again from GTK's next
    // idle turn, after the compositor has received the mapped surface. This is
    // lifecycle-driven rather than an arbitrary timeout and fixes the first
    // tray opening, where WebKit otherwise has DOM focus but no key events.
    let mapped_window = gtk_window.clone();
    gtk::glib::idle_add_local_once(move || {
        present_linux_window(&mapped_window);
        grab_webkit_focus(mapped_window.upcast_ref());
    });
}

#[cfg(target_os = "linux")]
fn present_linux_window(window: &gtk::ApplicationWindow) {
    use gtk::prelude::{Cast, GtkWindowExt, WidgetExt};
    // StatusNotifierItem activation arrives over D-Bus, not as a GDK input
    // event. `present()` may reuse an old user time, so focus-stealing
    // prevention can reject every subsequent tray opening. Fetch the current
    // X server time on the GTK thread, including when retrying after mapping.
    if let Some(native) = window.window() {
        if let Some(x11) = native.downcast_ref::<gdkx11::X11Window>() {
            native.set_events(native.events() | gdk::EventMask::PROPERTY_CHANGE_MASK);
            let timestamp = gdkx11::functions::x11_get_server_time(x11);
            x11.set_user_time(timestamp);
            window.present_with_time(timestamp);
            return;
        }
    }
    // Native Wayland activation remains subject to compositor policy.
    window.present();
}

#[cfg(target_os = "linux")]
fn grab_webkit_focus(widget: &gtk::Widget) {
    use gtk::glib::ObjectExt;
    use gtk::prelude::{Cast, ContainerExt, WidgetExt};
    if widget.type_().name() == "WebKitWebView" {
        widget.set_can_focus(true);
        widget.grab_focus();
        return;
    }
    let Some(container) = widget.downcast_ref::<gtk::Container>() else {
        return;
    };
    for child in container.children() {
        grab_webkit_focus(&child);
    }
}

#[tauri::command]
pub(crate) async fn set_browser_window(enabled: bool, app: tauri::AppHandle) -> Result<(), String> {
    let ui = app.clone();
    run_on_main_async(app, move || set_browser_window_on_main(&ui, enabled)).await?
}

fn set_browser_window_on_main(app: &tauri::AppHandle, enabled: bool) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("browser") {
        if enabled {
            let main_visible = app
                .get_webview_window("main")
                .and_then(|main| main.is_visible().ok())
                .unwrap_or(false);
            if main_visible {
                window.show().map_err(|error| error.to_string())?;
            }
        } else {
            window.hide().map_err(|error| error.to_string())?;
        }
        return Ok(());
    }
    if enabled {
        let main = app
            .get_webview_window("main")
            .ok_or("main window is unavailable")?;
        tauri::WebviewWindowBuilder::new(
            app,
            "browser",
            tauri::WebviewUrl::App("index.html?browser=1".into()),
        )
        .parent(&main)
        .map_err(|error| error.to_string())?
        .title("Mountlet Files")
        .inner_size(620.0, 540.0)
        .min_inner_size(200.0, 120.0)
        .decorations(false)
        .skip_taskbar(true)
        .visible(false)
        .focused(false)
        .build()
        .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub(crate) async fn set_browser_state(
    remote_id: String,
    path: String,
    state: tauri::State<'_, AppState>,
    app: tauri::AppHandle,
) -> Result<(), String> {
    let remote = state.remotes.read().ok().and_then(|remotes| {
        remotes
            .iter()
            .find(|remote| remote.id == remote_id)
            .cloned()
    });
    if let (Some(remote), Some(browser)) = (remote, app.get_webview_window("browser")) {
        browser
            .set_title(&format!(
                "{} ({}) — Mountlet Files",
                remote.name, remote.provider_label
            ))
            .map_err(|error| error.to_string())?;
    }
    *state.browser_state.write().await = (remote_id, path);
    Ok(())
}

#[tauri::command]
pub(crate) async fn get_browser_state(
    state: tauri::State<'_, AppState>,
) -> Result<(String, String), String> {
    Ok(state.browser_state.read().await.clone())
}

#[tauri::command]
pub(crate) async fn set_window_pinned(pinned: bool, app: tauri::AppHandle) -> Result<(), String> {
    if pinned && !platform::desktop_hints().pin_supported {
        return Err("GNOME on Wayland does not allow apps to pin their own windows.".into());
    }
    let ui = app.clone();
    run_on_main_async(app, move || {
        for label in ["main", "browser"] {
            if let Some(window) = ui.get_webview_window(label) {
                window
                    .set_always_on_top(pinned)
                    .map_err(|error| error.to_string())?;
            }
        }
        Ok(())
    })
    .await?
}

#[tauri::command]
pub(crate) fn browser_window_side(app: tauri::AppHandle) -> String {
    let Some(main) = app.get_webview_window("main") else {
        return "right".into();
    };
    let Some(browser) = app.get_webview_window("browser") else {
        return "right".into();
    };
    match (main.outer_position(), browser.outer_position()) {
        (Ok(main), Ok(browser)) if browser.x < main.x => "left".into(),
        _ => "right".into(),
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    #[ignore = "requires an isolated X11 display with a window manager"]
    fn linux_tray_activation_refreshes_stale_user_time() {
        use gtk::prelude::*;
        gtk::init().expect("GTK needs an X11 display");
        let app = gtk::Application::new(None::<&str>, Default::default());
        app.register(None::<&gtk::gio::Cancellable>).unwrap();
        let target = gtk::ApplicationWindow::new(&app);
        let other = gtk::ApplicationWindow::new(&app);
        target.set_title("Mountlet activation regression");
        other.set_title("Competing window");
        let wait_active = |window: &gtk::ApplicationWindow| {
            let deadline = std::time::Instant::now() + Duration::from_secs(3);
            while std::time::Instant::now() < deadline {
                while gtk::events_pending() {
                    gtk::main_iteration_do(false);
                }
                if window.is_active() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            panic!(
                "{} did not become active",
                window.title().unwrap_or_default()
            );
        };
        for _ in 0..3 {
            other.show_all();
            present_linux_window(&other);
            wait_active(&other);
            target.show_all();
            let native = target.window().unwrap();
            let x11 = native
                .downcast_ref::<gdkx11::X11Window>()
                .expect("X11 required");
            x11.set_user_time(1);
            present_linux_window(&target);
            wait_active(&target);
            assert!(!native.state().contains(gdk::WindowState::ABOVE));
            target.hide();
        }
        target.close();
        other.close();
    }
}
