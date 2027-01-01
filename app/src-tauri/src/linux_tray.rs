//! The tray icon and its menu on Linux, as a StatusNotifierItem over D-Bus.
//!
//! `ksni` calls the methods of [`LinuxTray`] in its own thread. Everything that touches
//! a window goes through `on_ui`.

use crate::app_state::{AppState, Remote};
use crate::remotes::configured_remotes;
use crate::tray::{clicked, quit, send_command, status_text};
use crate::window_placement::cache_tray_anchor;
use crate::windows::{hide_window_stack, show_window_stack};
use ksni::menu::{StandardItem, SubMenu};
use ksni::{Handle, Icon, MenuItem, ToolTip, Tray, TrayService};
use std::sync::OnceLock;
use tauri::{AppHandle, Manager};

static HANDLE: OnceLock<Handle<LinuxTray>> = OnceLock::new();

pub(crate) fn install(app: &AppHandle) -> Result<(), Box<dyn std::error::Error>> {
    let app = app.clone();
    let tray = LinuxTray {
        tooltip: status_text(&app),
        app: app.clone(),
    };
    let service = TrayService::new(tray);
    let handle = service.handle();
    let _ = HANDLE.set(handle);
    std::thread::spawn(move || {
        // Register the connection's unique DBus name directly. Some hosts
        // accept the connection but never grant ksni's generated well-known
        // name, leaving a stale-looking icon whose actions cannot reach us.
        if let Err(error) = service.run_without_dbus_name() {
            eprintln!("[mountlet] Linux tray failed: {error}");
            on_ui(app, show_window_stack);
        }
    });
    Ok(())
}

fn on_ui(app: AppHandle, f: impl FnOnce(&AppHandle) + Send + 'static) {
    let _ = app.clone().run_on_main_thread(move || f(&app));
}

pub(crate) fn refresh(app: &AppHandle) -> Result<(), String> {
    if let Some(handle) = HANDLE.get() {
        let tooltip = status_text(app);
        handle.update(move |tray| tray.tooltip = tooltip);
    }
    Ok(())
}

fn pad_cascade_labels() -> bool {
    std::env::var_os("DISPLAY").is_some() && std::env::var_os("WAYLAND_DISPLAY").is_none()
}

fn cascade_label(label: &str) -> String {
    if pad_cascade_labels() {
        format!("{label}  ")
    } else {
        label.into()
    }
}

static TRAY_PIXMAP: OnceLock<Vec<Icon>> = OnceLock::new();

fn tray_icon() -> Vec<Icon> {
    TRAY_PIXMAP
        .get_or_init(|| {
            let Some((width, height, rgba)) = load_source_rgba() else {
                return Vec::new();
            };
            [22_u32, 24, 32, 48]
                .into_iter()
                .map(|size| Icon {
                    width: size as i32,
                    height: size as i32,
                    data: rgba_to_argb(&box_downscale_rgba(width, height, &rgba, size)),
                })
                .collect()
        })
        .clone()
}

fn load_source_rgba() -> Option<(u32, u32, Vec<u8>)> {
    let bytes = include_bytes!("../icons/icon.png");
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes.as_slice()));
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).ok()?;
    let mut rgba = Vec::with_capacity((info.width * info.height * 4) as usize);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(&buffer[..info.buffer_size()]),
        png::ColorType::Rgb => {
            for pixel in buffer.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
            }
        }
        _ => return None,
    }
    Some((info.width, info.height, rgba))
}

fn box_downscale_rgba(width: u32, height: u32, rgba: &[u8], target: u32) -> Vec<u8> {
    let mut out = vec![0u8; (target * target * 4) as usize];
    if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
        return out;
    }
    for y in 0..target {
        let y0 = y * height / target;
        let y1 = ((y + 1) * height / target).max(y0 + 1).min(height);
        for x in 0..target {
            let x0 = x * width / target;
            let x1 = ((x + 1) * width / target).max(x0 + 1).min(width);
            let mut r = 0u64;
            let mut g = 0u64;
            let mut b = 0u64;
            let mut a = 0u64;
            let mut count = 0u64;
            for sy in y0..y1 {
                for sx in x0..x1 {
                    let index = ((sy * width + sx) * 4) as usize;
                    r += u64::from(rgba[index]);
                    g += u64::from(rgba[index + 1]);
                    b += u64::from(rgba[index + 2]);
                    a += u64::from(rgba[index + 3]);
                    count += 1;
                }
            }
            let dest = ((y * target + x) * 4) as usize;
            if let (Some(r), Some(g), Some(b), Some(a)) = (
                r.checked_div(count),
                g.checked_div(count),
                b.checked_div(count),
                a.checked_div(count),
            ) {
                out[dest] = r as u8;
                out[dest + 1] = g as u8;
                out[dest + 2] = b as u8;
                out[dest + 3] = a as u8;
            }
        }
    }
    out
}

fn rgba_to_argb(rgba: &[u8]) -> Vec<u8> {
    let mut argb = Vec::with_capacity(rgba.len());
    for pixel in rgba.as_chunks::<4>().0 {
        argb.extend_from_slice(&[pixel[3], pixel[0], pixel[1], pixel[2]]);
    }
    argb
}

fn item(
    label: &str,
    enabled: bool,
    activate: impl Fn(&AppHandle) + Send + Sync + Clone + 'static,
) -> MenuItem<LinuxTray> {
    StandardItem {
        label: label.into(),
        enabled,
        activate: Box::new(move |tray: &mut LinuxTray| {
            on_ui(tray.app.clone(), activate.clone());
        }),
        ..Default::default()
    }
    .into()
}

/// An entry that runs in the page.
fn command(command: &str, label: &str) -> MenuItem<LinuxTray> {
    let command = command.to_string();
    item(label, true, move |app| send_command(app, &command))
}

fn inert(label: &str) -> MenuItem<LinuxTray> {
    item(label, false, |_| {})
}

fn submenu(label: &str, items: Vec<MenuItem<LinuxTray>>) -> MenuItem<LinuxTray> {
    SubMenu {
        label: cascade_label(label),
        submenu: items,
        ..Default::default()
    }
    .into()
}

fn remote_menu(remote: &Remote) -> MenuItem<LinuxTray> {
    let action =
        |name: &str, label: &str| command(&format!("remote-action:{name}:{}", remote.id), label);
    submenu(
        &format!("{} ({})", remote.name, remote.provider_label),
        vec![
            action("select", "Open in Mountlet"),
            action("mount", if remote.mounted { "Unmount" } else { "Mount" }),
            action("folder", "Open mounted folder"),
            action("web", "Open in web"),
            MenuItem::Separator,
            action("sync", "Sync cached files now"),
            action("remove-offline", "Remove offline files"),
            action("clear-cache", "Clear resolved cache"),
            MenuItem::Separator,
            action("config", "Config"),
            action("reauth", "Reauthenticate"),
        ],
    )
}

fn menu(status: &str, remotes: &[Remote]) -> Vec<MenuItem<LinuxTray>> {
    let remote_menus = if remotes.is_empty() {
        vec![inert("No rclone remotes found")]
    } else {
        remotes.iter().map(remote_menu).collect()
    };
    let app_menu = vec![
        inert(status),
        MenuItem::Separator,
        command("refresh", "Update status"),
        command("sync-all", "Sync cached files now"),
        command("remove-all-offline", "Remove all offline files"),
        command("clear-all-cache", "Clear all resolved cache"),
        command("report-bug", "Report bug"),
        MenuItem::Separator,
        command("license", "License"),
        command("about", "About Mountlet"),
    ];
    let mount_menu = vec![
        command("mount-all", "Mount all"),
        command("unmount-all", "Unmount all"),
        command("add-remote", "Add remote"),
        MenuItem::Separator,
        submenu("Remotes", remote_menus),
    ];
    let config_menu = vec![
        command("settings", "App settings"),
        command("shortcuts", "Keyboard shortcuts"),
        MenuItem::Separator,
        command("export-config", "Export config bundle"),
        command("import-config", "Import config bundle"),
        command("open-config-backup", "Open config backup folder"),
    ];
    vec![
        item("Open Mountlet", true, show_window_stack),
        submenu(
            "More",
            vec![
                submenu("App", app_menu),
                submenu("Mount", mount_menu),
                submenu("Config", config_menu),
            ],
        ),
        MenuItem::Separator,
        item("Quit", true, |app| {
            hide_window_stack(app);
            quit(app);
        }),
    ]
}

struct LinuxTray {
    app: AppHandle,
    tooltip: String,
}

impl Tray for LinuxTray {
    fn id(&self) -> String {
        "mountlet".into()
    }

    fn title(&self) -> String {
        "Mountlet".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        tray_icon()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.tooltip.clone(),
            description: String::new(),
            icon_name: String::new(),
            icon_pixmap: tray_icon(),
        }
    }

    fn watcher_offine(&self) -> bool {
        eprintln!("[mountlet] StatusNotifierWatcher is offline; showing the window.");
        on_ui(self.app.clone(), show_window_stack);
        true
    }

    fn activate(&mut self, x: i32, y: i32) {
        on_ui(self.app.clone(), move |app| {
            clicked(app, f64::from(x), f64::from(y));
        });
    }

    fn secondary_activate(&mut self, x: i32, y: i32) {
        on_ui(self.app.clone(), move |app| {
            cache_tray_anchor(app, f64::from(x), f64::from(y));
        });
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let remotes = configured_remotes(&self.app.state::<AppState>());
        let status = self.tooltip.strip_prefix("Mountlet - ");
        menu(status.unwrap_or(&self.tooltip), &remotes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tray_icon_uses_panel_sized_pixmaps() {
        let icons = tray_icon();
        assert!(!icons.is_empty());
        for icon in icons {
            assert!(icon.width >= 22 && icon.width <= 48);
            assert_eq!(icon.width, icon.height);
            assert_eq!(icon.data.len(), (icon.width * icon.height * 4) as usize);
            assert!(icon.data.iter().any(|value| *value > 0));
        }
    }
}
