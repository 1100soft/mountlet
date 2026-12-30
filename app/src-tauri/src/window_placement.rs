//! Puts the windows beside the tray icon: finds the icon, asks the system about the
//! screen, and applies what `window_geometry` computes.
//!
//! Everything here runs on the UI thread. The page sends its measurements with
//! `apply_window_layout`. They are kept, so that the windows can be placed again
//! when the icon turns out to be elsewhere.

use crate::app_state::{run_on_main_async, AppState, TrayIcon, WindowAnchor, WindowLayoutRequest};
use crate::platform;
use crate::window_geometry::{
    tray_edge, window_layout, Area, Placement, Surroundings, Tray, WindowLayout,
};
use crate::work_area;
use serde::Serialize;
use std::time::{Duration, Instant};
use tauri::{Emitter, LogicalPosition, LogicalSize, Manager};

/// Used when the system does not tell the size of the icon.
const DEFAULT_ICON_SIZE: (f64, f64) = (24.0, 24.0);
/// Moves that the system reports this soon after a layout are Mountlet's own.
const OWN_MOVE_TIME: Duration = Duration::from_millis(400);
/// In physical pixels. Window managers do not always put a window exactly where
/// Mountlet asked.
const OWN_MOVE_DISTANCE: i32 = 24;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct NativeLayoutEvent {
    browser_side: String,
    browser_inner_height: f64,
}

/// Measurements from the browser window update only the parts that it knows.
#[tauri::command]
pub(crate) async fn apply_window_layout(
    request: WindowLayoutRequest,
    window: tauri::WebviewWindow,
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    if let Ok(mut last) = state.last_layout.lock() {
        if window.label() != "browser" {
            *last = Some(request);
        } else if let Some(last) = last.as_mut() {
            last.browser_items = request.browser_items;
            last.browser_search_height = request.browser_search_height;
        }
    }
    let ui = app.clone();
    run_on_main_async(app, move || relayout_from_cache(&ui)).await?
}

/// Does nothing before the first measurements of the page.
pub(crate) fn relayout_from_cache(app: &tauri::AppHandle) -> Result<(), String> {
    let state = app.state::<AppState>();
    let request = state.last_layout.lock().ok().and_then(|last| last.clone());
    match request {
        Some(request) => layout_windows(app, &state, &request),
        None => Ok(()),
    }
}

fn layout_windows(
    app: &tauri::AppHandle,
    state: &AppState,
    request: &WindowLayoutRequest,
) -> Result<(), String> {
    let main = app
        .get_webview_window("main")
        .ok_or("main window is unavailable")?;
    let browser = app.get_webview_window("browser");
    let area = usable_area(app, state, &main, request);
    let moved_by_person = main.is_visible().unwrap_or(false)
        && state
            .window_anchor
            .lock()
            .is_ok_and(|anchor| anchor.user_placed);
    let surroundings = Surroundings {
        area,
        tray: known_tray(state, area),
        kept_position: moved_by_person.then(|| logical_position(&main).unwrap_or((area.x, area.y))),
        tray_is_at_top: platform::is_wayland() && platform::is_gnome(),
        main_frame: frame_size(&main),
        browser_frame: browser.as_ref().map(frame_size),
    };
    let layout = window_layout(request, &surroundings);
    if let Ok(mut anchor) = state.window_anchor.lock() {
        anchor.ignore_moved_until = Some(Instant::now() + OWN_MOVE_TIME);
    }
    place(&main, &layout.main)?;
    remember_position(&main, state, layout.main.position);
    if let (Some(browser), Some(placement)) = (&browser, &layout.browser) {
        place(browser, placement)?;
    }
    emit_native_layout(app, &layout);
    Ok(())
}

/// The screen with the tray icon, without panels as far as the system reports them.
fn usable_area(
    app: &tauri::AppHandle,
    state: &AppState,
    main: &tauri::WebviewWindow,
    request: &WindowLayoutRequest,
) -> Area {
    let reported = Area::new(
        request.available_x,
        request.available_y,
        request.available_width.max(1.0),
        request.available_height.max(1.0),
    );
    // TrayIcon::rect() talks to the shell. Querying it from a command handler
    // can stall WebView IPC on Windows. Startup retries seed the cache from
    // the native event loop instead.
    let icon = state
        .window_anchor
        .lock()
        .ok()
        .and_then(|anchor| anchor.icon);
    let monitor = icon
        .and_then(|icon| monitor_at(app, icon.center))
        .or_else(|| main.current_monitor().ok().flatten());
    let area = monitor.map_or(reported, |monitor| {
        let scale = monitor.scale_factor();
        let position = monitor.position();
        let size = monitor.size();
        let screen = Area::new(
            f64::from(position.x) / scale,
            f64::from(position.y) / scale,
            f64::from(size.width) / scale,
            f64::from(size.height) / scale,
        );
        // The page reports the screen that holds the window, which can be another one.
        screen.intersect(reported).unwrap_or(screen)
    });
    work_area::resolve(area)
}

/// `None` while the place of the icon is unknown. Remembers the edge.
fn known_tray(state: &AppState, area: Area) -> Option<Tray> {
    let mut anchor = state.window_anchor.lock().ok()?;
    let icon = anchor.icon?;
    let logical = |(x, y): (f64, f64)| (x / icon.scale, y / icon.scale);
    let center = logical(icon.center);
    let screen = [area.x, area.y, area.width, area.height].map(|value| value.round() as i64);
    let edge = match anchor.edge {
        Some(edge) if anchor.edge_screen == screen => edge,
        remembered => tray_edge(center, area, remembered),
    };
    anchor.edge = Some(edge);
    anchor.edge_screen = screen;
    Some(Tray {
        center,
        size: logical(icon.size),
        edge,
    })
}

fn place(window: &tauri::WebviewWindow, placement: &Placement) -> Result<(), String> {
    let size = |(width, height): (f64, f64)| LogicalSize::new(width, height);
    let (x, y) = placement.position;
    let _ = window.set_min_size(Some(size(placement.smallest)));
    let _ = window.set_max_size(Some(size(placement.largest)));
    window
        .set_size(size(placement.size))
        .and_then(|()| window.set_position(LogicalPosition::new(x, y)))
        .map_err(|error| error.to_string())
}

/// The page shows the browser on the side where it really is.
fn emit_native_layout(app: &tauri::AppHandle, layout: &WindowLayout) {
    let browser = layout.browser.as_ref().unwrap_or(&layout.main);
    let _ = app.emit(
        "native-layout",
        NativeLayoutEvent {
            browser_side: layout.browser_side.into(),
            browser_inner_height: browser.size.1,
        },
    );
}

fn frame_size(window: &tauri::WebviewWindow) -> (f64, f64) {
    let scale = window.scale_factor().unwrap_or(1.0);
    match (window.outer_size(), window.inner_size()) {
        (Ok(outer), Ok(inner)) => (
            f64::from(outer.width.saturating_sub(inner.width)) / scale,
            f64::from(outer.height.saturating_sub(inner.height)) / scale,
        ),
        _ => (0.0, 0.0),
    }
}

fn logical_position(window: &tauri::WebviewWindow) -> Option<(f64, f64)> {
    let scale = window.scale_factor().ok()?;
    let position = window.outer_position().ok()?;
    Some((f64::from(position.x) / scale, f64::from(position.y) / scale))
}

fn remember_position(window: &tauri::WebviewWindow, state: &AppState, (x, y): (f64, f64)) {
    let scale = window.scale_factor().unwrap_or(1.0);
    let expected = LogicalPosition::new(x, y).to_physical::<i32>(scale);
    if let Ok(mut anchor) = state.window_anchor.lock() {
        // set_position is asynchronous on several window managers. Reading
        // outer_position immediately afterwards can therefore return the old
        // coordinate and make the eventual Moved event look like a user drag.
        anchor.last_set_physical = Some((expected.x, expected.y));
    }
}

/// The system reports that the main window moved. Finds out whether the person did it.
pub(crate) fn main_window_moved(window: &tauri::Window, position: (i32, i32)) {
    if !window.is_visible().unwrap_or(false) {
        return;
    }
    if let Ok(mut anchor) = window.state::<AppState>().window_anchor.lock() {
        if moved_by_person(&anchor, position) {
            anchor.user_placed = true;
        }
    };
}

fn moved_by_person(anchor: &WindowAnchor, position: (i32, i32)) -> bool {
    let is_near = |point: (i32, i32), distance: i32| {
        (position.0 - point.0).abs() <= distance && (position.1 - point.1).abs() <= distance
    };
    let during_layout = anchor
        .ignore_moved_until
        .is_some_and(|until| Instant::now() < until);
    // Without an earlier layout there is nothing that the person could have changed.
    anchor
        .last_set_physical
        .is_some_and(|expected| !is_near(expected, OWN_MOVE_DISTANCE))
        && !during_layout
        && !is_near((0, 0), 8)
}

/// Remembers where the tray icon is, from a click on it or from the system.
pub(crate) fn cache_tray_anchor(app: &tauri::AppHandle, x: f64, y: f64) {
    let known = icon_from_system(app);
    let scale = monitor_at(app, (x, y))
        .or_else(|| app.primary_monitor().ok().flatten())
        .map_or(1.0, |monitor| monitor.scale_factor());
    let state = app.state::<AppState>();
    if let Ok(mut anchor) = state.window_anchor.lock() {
        // Some systems report a click without a position as 0, 0.
        let without_position = x.abs() <= 1.0 && y.abs() <= 1.0;
        let center = match known {
            Some((center, _)) if without_position && anchor.icon.is_none() => center,
            _ if without_position => return,
            _ => (x, y),
        };
        // A new tray activation is a new anchor. Reclassify its edge instead
        // of retaining an edge inferred from an older click on the same screen.
        anchor.edge = None;
        anchor.icon = Some(TrayIcon {
            center,
            size: known.map_or(DEFAULT_ICON_SIZE, |(_, size)| size),
            scale,
        });
    };
}

/// Asks the system for the tray icon, if its place is not known yet.
pub(crate) fn seed_tray_anchor_from_os(app: &tauri::AppHandle) {
    let known = app
        .state::<AppState>()
        .window_anchor
        .lock()
        .is_ok_and(|anchor| anchor.icon.is_some());
    if known {
        return;
    }
    let icon = icon_from_system(app);
    if let Some(((x, y), _)) = icon {
        cache_tray_anchor(app, x, y);
    }
    // Windows and macOS expose the actual notification/status item rectangle.
    // During process startup the shell can need another event-loop turn before
    // it returns that rectangle. Do not permanently replace it with the cursor:
    // leaving the anchor invalid lets the final layout pass retry the native API.
    #[cfg(target_os = "linux")]
    if let (None, Ok(position)) = (icon, app.cursor_position()) {
        if position.x.abs() > 1.0 || position.y.abs() > 1.0 {
            cache_tray_anchor(app, position.x, position.y);
        }
    }
}

/// Places the windows again when the system tells where the tray icon is.
#[cfg(any(target_os = "windows", target_os = "macos"))]
pub(crate) fn follow_tray_at_startup(app: &tauri::AppHandle) {
    let handle = app.clone();
    std::thread::spawn(move || {
        // Shell_NotifyIcon and NSStatusItem registration become observable
        // asynchronously. Retry from the native event loop and reapply the
        // cached frontend layout as soon as the real tray rectangle is present.
        for delay in [50, 150, 300, 600] {
            std::thread::sleep(Duration::from_millis(delay));
            let dispatch = handle.clone();
            let _ = handle.run_on_main_thread(move || {
                seed_tray_anchor_from_os(&dispatch);
                let _ = relayout_from_cache(&dispatch);
            });
        }
    });
}

/// Center and size in physical pixels. Linux does not tell them.
fn icon_from_system(app: &tauri::AppHandle) -> Option<((f64, f64), (f64, f64))> {
    let rect = app.tray_by_id("mountlet")?.rect().ok().flatten()?;
    let (left, top) = match rect.position {
        tauri::Position::Physical(position) => (f64::from(position.x), f64::from(position.y)),
        tauri::Position::Logical(position) => (position.x, position.y),
    };
    let (width, height) = match rect.size {
        tauri::Size::Physical(size) => (f64::from(size.width), f64::from(size.height)),
        tauri::Size::Logical(size) => (size.width, size.height),
    };
    let (width, height) = (width.max(1.0), height.max(1.0));
    Some(((left + width / 2.0, top + height / 2.0), (width, height)))
}

/// `point` is in physical pixels.
fn monitor_at(app: &tauri::AppHandle, point: (f64, f64)) -> Option<tauri::Monitor> {
    app.available_monitors().ok()?.into_iter().find(|monitor| {
        let position = monitor.position();
        let size = monitor.size();
        Area::new(
            f64::from(position.x),
            f64::from(position.y),
            f64::from(size.width),
            f64::from(size.height),
        )
        .contains(point)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_moves_of_the_person_count() {
        let mut anchor = WindowAnchor::default();
        assert!(!moved_by_person(&anchor, (500, 500)));
        anchor.last_set_physical = Some((5040, 2800));
        // Window managers round and shift the requested position.
        for position in [(5040, 2800), (5058, 2824), (0, 0), (8, -8)] {
            assert!(!moved_by_person(&anchor, position), "{position:?}");
        }
        assert!(moved_by_person(&anchor, (4980, 2800)));
        anchor.ignore_moved_until = Some(Instant::now() + OWN_MOVE_TIME);
        assert!(!moved_by_person(&anchor, (4980, 2800)));
        anchor.ignore_moved_until = Some(Instant::now());
        assert!(moved_by_person(&anchor, (4980, 2800)));
    }
}
