//! Opening a folder as a tab in a window of Dolphin, KDE's file manager, that is already open.
//!
//! Each Dolphin process has its own name on the session bus, and each of its windows an object
//! below `/dolphin`. A window tells its number in X11, but not the desktop it is on.

use crate::child_process::Command;
use crate::platform::is_wayland;
use gtk::gio::{self, prelude::*};
use gtk::glib::{self, Variant};

/// Dolphin's names on the bus are this and the process number.
const SERVICE_PREFIX: &str = "org.kde.dolphin-";
const WINDOWS: &str = "/dolphin";
const WINDOW_INTERFACE: &str = "org.kde.dolphin.MainWindow";
const QUESTION_TIMEOUT_MS: i32 = 1_000;
/// Dolphin looks at the folder first, which can take a while on a mounted remote.
const OPEN_TIMEOUT_MS: i32 = 5_000;
/// The number that X11 gives a window that is on all desktops.
const ALL_DESKTOPS: u32 = u32::MAX;

struct DolphinWindow {
    service: String,
    object: String,
}

/// False if no window could take the folder. With `current_desktop`, that includes windows whose
/// desktop is unknown, as on Wayland.
///
/// `focus` brings the window to the front. On Wayland, the desktop can refuse that.
pub(crate) fn open_tab(address: &str, current_desktop: bool, focus: bool) -> bool {
    let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
        return false;
    };
    let mut windows = open_windows(&bus);
    if current_desktop {
        let Some(desktop) = x11_current_desktop() else {
            return false;
        };
        windows.retain(|window| {
            window
                .x11_desktop(&bus)
                .is_some_and(|its_desktop| [desktop, ALL_DESKTOPS].contains(&its_desktop))
        });
    }
    let Some(window) = windows
        .iter()
        .find(|window| window.open_folder(&bus, address))
    else {
        return false;
    };
    if focus {
        // The folder is open either way.
        let _ = window.activate(&bus);
    }
    true
}

/// The newest process first.
fn open_windows(bus: &gio::DBusConnection) -> Vec<DolphinWindow> {
    let names = call(
        bus,
        ("org.freedesktop.DBus", "/org/freedesktop/DBus"),
        ("org.freedesktop.DBus", "ListNames"),
        None,
        QUESTION_TIMEOUT_MS,
    )
    .ok()
    .and_then(|reply| reply.get::<(Vec<String>,)>());
    let mut processes: Vec<u32> = names
        .iter()
        .flat_map(|(names,)| names)
        .filter_map(|name| name.strip_prefix(SERVICE_PREFIX)?.parse().ok())
        .collect();
    processes.sort_unstable_by(|left, right| right.cmp(left));
    processes
        .iter()
        .flat_map(|process| {
            let service = format!("{SERVICE_PREFIX}{process}");
            let description = call(
                bus,
                (&service, WINDOWS),
                ("org.freedesktop.DBus.Introspectable", "Introspect"),
                None,
                QUESTION_TIMEOUT_MS,
            )
            .ok()
            .and_then(|reply| reply.get::<(String,)>())
            .map(|(description,)| description)
            .unwrap_or_default();
            window_names(&description)
                .into_iter()
                .map(|name| DolphinWindow {
                    service: service.clone(),
                    object: format!("{WINDOWS}/{name}"),
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

impl DolphinWindow {
    fn open_folder(&self, bus: &gio::DBusConnection, address: &str) -> bool {
        let split_view = false;
        let arguments = (vec![address], split_view).to_variant();
        match self.call(bus, "openDirectories", arguments, OPEN_TIMEOUT_MS) {
            Ok(_) => true,
            // Dolphin has the request and is still busy. Another window would open it twice.
            Err(error) => error.matches(gio::IOErrorEnum::TimedOut),
        }
    }

    fn activate(&self, bus: &gio::DBusConnection) -> Result<Variant, glib::Error> {
        let activation_token = "";
        let arguments = (activation_token,).to_variant();
        self.call(bus, "activateWindow", arguments, QUESTION_TIMEOUT_MS)
    }

    fn x11_desktop(&self, bus: &gio::DBusConnection) -> Option<u32> {
        let reply = call(
            bus,
            (&self.service, &self.object),
            ("org.kde.KMainWindow", "winId"),
            None,
            QUESTION_TIMEOUT_MS,
        );
        let (window_id,) = reply.ok()?.get::<(i64,)>()?;
        x11_number(&["-id", &window_id.to_string()], "_NET_WM_DESKTOP")
    }

    fn call(
        &self,
        bus: &gio::DBusConnection,
        method: &str,
        arguments: Variant,
        timeout_ms: i32,
    ) -> Result<Variant, glib::Error> {
        call(
            bus,
            (&self.service, &self.object),
            (WINDOW_INTERFACE, method),
            Some(&arguments),
            timeout_ms,
        )
    }
}

/// `target` is a service and an object, `method` an interface and a name.
fn call(
    bus: &gio::DBusConnection,
    target: (&str, &str),
    method: (&str, &str),
    arguments: Option<&Variant>,
    timeout_ms: i32,
) -> Result<Variant, glib::Error> {
    bus.call_sync(
        Some(target.0),
        target.1,
        method.0,
        method.1,
        arguments,
        None,
        gio::DBusCallFlags::NO_AUTO_START,
        timeout_ms,
        gio::Cancellable::NONE,
    )
}

/// The windows in the bus's description of `/dolphin`.
fn window_names(description: &str) -> Vec<&str> {
    description
        .split("<node name=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .filter(|name| name.starts_with("Dolphin_"))
        .collect()
}

/// Nothing on Wayland, where X11 knows only some of the windows.
fn x11_current_desktop() -> Option<u32> {
    if is_wayland() {
        return None;
    }
    x11_number(&["-root"], "_NET_CURRENT_DESKTOP")
}

fn x11_number(window: &[&str], property: &str) -> Option<u32> {
    let output = Command::new("xprop")
        .args(window)
        .arg(property)
        .output()
        .ok()?;
    parse_x11_number(&String::from_utf8_lossy(&output.stdout))
}

/// `xprop` prints `_NET_CURRENT_DESKTOP(CARDINAL) = 1`.
fn parse_x11_number(text: &str) -> Option<u32> {
    text.split_once('=')?.1.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_all_windows_of_a_process() {
        let description = r#"<node>
  <interface name="org.freedesktop.DBus.Peer"/>
  <node name="Dolphin_1"/>
  <node name="Dolphin_3"/>
  <node name="other"/>
</node>"#;
        assert_eq!(window_names(description), ["Dolphin_1", "Dolphin_3"]);
        assert!(window_names("").is_empty());
    }

    #[test]
    fn reads_desktop_numbers() {
        let number = parse_x11_number;
        assert_eq!(number("_NET_CURRENT_DESKTOP(CARDINAL) = 1\n"), Some(1));
        assert_eq!(
            number("_NET_WM_DESKTOP(CARDINAL) = 4294967295\n"),
            Some(ALL_DESKTOPS)
        );
        assert_eq!(number("_NET_WM_DESKTOP:  not found.\n"), None);
    }

    /// Prints what happened, for a script that looks at the windows.
    #[test]
    #[ignore = "requires an isolated X11 display with a window manager and Dolphin"]
    fn opens_a_tab_in_a_real_dolphin() {
        let setting = |name: &str| std::env::var(name).unwrap_or_default();
        let opened = open_tab(
            &setting("MOUNTLET_TEST_ADDRESS"),
            setting("MOUNTLET_TEST_DESKTOP") == "current",
            setting("MOUNTLET_TEST_FOCUS") == "yes",
        );
        println!("opened={opened}");
    }
}
