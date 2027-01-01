//! The part of a screen that panels, docks and task bars leave free.

#[cfg(not(target_os = "windows"))]
use crate::child_process::Command;
use crate::window_geometry::Area;

#[cfg(target_os = "linux")]
fn x11_work_area() -> Option<Area> {
    // Wayland sessions normally expose DISPLAY for XWayland clients too. Its
    // root-window work area is not authoritative for native Wayland windows.
    if !x11_is_authoritative(
        crate::platform::is_wayland(),
        std::env::var_os("DISPLAY").is_some(),
    ) {
        return None;
    }
    let output = Command::new("xprop")
        .args(["-root", "_NET_CURRENT_DESKTOP", "_NET_WORKAREA"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    parse_x11_work_area(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(any(target_os = "linux", test))]
fn x11_is_authoritative(wayland: bool, display_available: bool) -> bool {
    display_available && !wayland
}

#[cfg(target_os = "linux")]
fn gdk_work_area(fallback: Area) -> Option<Area> {
    use gdk::prelude::MonitorExt;

    let display = gdk::Display::default()?;
    let center_x = (fallback.x + fallback.width / 2.0).round() as i32;
    let center_y = (fallback.y + fallback.height / 2.0).round() as i32;
    let monitor = display.monitor_at_point(center_x, center_y)?;
    let area = monitor.workarea();
    (area.width() > 0 && area.height() > 0).then_some(Area {
        x: f64::from(area.x()),
        y: f64::from(area.y()),
        width: f64::from(area.width()),
        height: f64::from(area.height()),
    })
}

/// `fallback` is the whole screen, and the result if the system does not say more.
pub(crate) fn resolve(fallback: Area) -> Area {
    platform_work_area(fallback).map_or(fallback, |area| fallback.intersect(area).unwrap_or(area))
}

#[cfg(target_os = "linux")]
fn platform_work_area(fallback: Area) -> Option<Area> {
    if crate::platform::is_wayland() {
        gdk_work_area(fallback)
    } else {
        x11_work_area().or_else(|| gdk_work_area(fallback))
    }
}

#[cfg(target_os = "windows")]
fn platform_work_area(fallback: Area) -> Option<Area> {
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }
    #[repr(C)]
    struct MonitorInfo {
        size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }
    #[link(name = "user32")]
    extern "system" {
        fn MonitorFromPoint(point: Point, flags: u32) -> isize;
        fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
    }
    const DEFAULT_TO_NEAREST: u32 = 2;
    let center = Point {
        x: (fallback.x + fallback.width / 2.0).round() as i32,
        y: (fallback.y + fallback.height / 2.0).round() as i32,
    };
    let monitor = unsafe { MonitorFromPoint(center, DEFAULT_TO_NEAREST) };
    let mut info = MonitorInfo {
        size: std::mem::size_of::<MonitorInfo>() as u32,
        monitor: Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        work: Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        flags: 0,
    };
    if monitor == 0 || unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return None;
    }
    // Windows counts physical pixels here, and the app those of its zoom factor.
    let native_width = (info.monitor.right - info.monitor.left).max(1) as f64;
    let scale = native_width / fallback.width.max(1.0);
    Some(Area {
        x: fallback.x + f64::from(info.work.left - info.monitor.left) / scale,
        y: fallback.y + f64::from(info.work.top - info.monitor.top) / scale,
        width: f64::from(info.work.right - info.work.left) / scale,
        height: f64::from(info.work.bottom - info.work.top) / scale,
    })
}

#[cfg(target_os = "macos")]
fn platform_work_area(_fallback: Area) -> Option<Area> {
    // Finder reports the visible desktop bounds after the menu bar and Dock,
    // in the same logical coordinate system used by AppKit/Tauri.
    let output = Command::new("osascript")
        .args([
            "-e",
            "tell application \"Finder\" to get bounds of window of desktop",
        ])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let values = String::from_utf8_lossy(&output.stdout)
        .split(|character: char| !(character == '-' || character.is_ascii_digit()))
        .filter(|value| !value.is_empty())
        .filter_map(|value| value.parse::<f64>().ok())
        .collect::<Vec<_>>();
    let [left, top, right, bottom, ..] = values.as_slice() else {
        return None;
    };
    Some(Area {
        x: *left,
        y: *top,
        width: right - left,
        height: bottom - top,
    })
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn platform_work_area(_fallback: Area) -> Option<Area> {
    None
}

#[cfg(any(target_os = "linux", test))]
fn numbers_after(text: &str, marker: &str) -> Option<Vec<i64>> {
    let line = text.lines().find(|line| line.contains(marker))?;
    let values = line.split_once('=')?.1;
    Some(
        values
            .split(|character: char| !(character == '-' || character.is_ascii_digit()))
            .filter(|value| !value.is_empty())
            .filter_map(|value| value.parse().ok())
            .collect(),
    )
}

#[cfg(any(target_os = "linux", test))]
fn parse_x11_work_area(text: &str) -> Option<Area> {
    let desktop = *numbers_after(text, "_NET_CURRENT_DESKTOP")?.first()? as usize;
    let values = numbers_after(text, "_NET_WORKAREA")?;
    let start = desktop.checked_mul(4)?;
    let slice = values.get(start..start + 4)?;
    if slice[2] <= 0 || slice[3] <= 0 {
        return None;
    }
    Some(Area {
        x: slice[0] as f64,
        y: slice[1] as f64,
        width: slice[2] as f64,
        height: slice[3] as f64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_current_x11_desktop() {
        let source = "_NET_CURRENT_DESKTOP(CARDINAL) = 1\n_NET_WORKAREA(CARDINAL) = 0, 30, 1920, 1050, 1920, 0, 1880, 1080";
        assert_eq!(
            parse_x11_work_area(source),
            Some(Area {
                x: 1920.0,
                y: 0.0,
                width: 1880.0,
                height: 1080.0
            })
        );
    }

    #[test]
    fn xwayland_display_never_overrides_native_work_area() {
        assert!(!x11_is_authoritative(true, true));
        assert!(x11_is_authoritative(false, true));
        assert!(!x11_is_authoritative(false, false));
    }
}
