//! Records how Mountlet's own files and window placement behave today.
//!
//! The refactoring moves this code. These tests state the exact file contents
//! and coordinates, so a move that changes user data or placement fails here.
//! A test that needs `HOME` runs again in a child process with a private one:
//! changing the environment of this process would affect other tests.

use super::*;
use crate::app_settings::{app_settings, save_app_settings_file};
use crate::app_state::FileEntry;
use crate::child_process::Command;
use crate::mount_settings::*;
use crate::offline_manifest::*;
use crate::paths::{app_config_path, mountlet_config_dir};
use crate::rclone_config::{read_rclone_section, write_rclone_section};
use std::collections::HashMap;
use std::path::Path;
use std::{env, fs};

const PRIVATE_HOME: &str = "MOUNTLET_PRIVATE_HOME_TEST";

fn in_private_home(test: &str, check: fn(&Path)) {
    if let Some(home) = env::var_os(PRIVATE_HOME) {
        return check(Path::new(&home));
    }
    let home = env::temp_dir().join(format!(
        "mountlet-home-{}-{}",
        std::process::id(),
        rand::random::<u64>()
    ));
    fs::create_dir_all(&home).unwrap();
    let output = Command::new(env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("characterization_tests::{test}"),
            "--nocapture",
        ])
        .env(PRIVATE_HOME, &home)
        .env("HOME", &home)
        .env("USERPROFILE", &home)
        .env("APPDATA", home.join("AppData/Roaming"))
        .env("LOCALAPPDATA", home.join("AppData/Local"))
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_STATE_HOME")
        .env_remove("RCLONE_CONFIG")
        .output()
        .unwrap();
    let _ = fs::remove_dir_all(&home);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && text.contains("1 passed"),
        "{text}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn no_temporary_files(folder: &Path) -> bool {
    fs::read_dir(folder)
        .unwrap()
        .all(|entry| !entry.unwrap().path().to_string_lossy().ends_with("tmp"))
}

const APP_SETTINGS: &str = r#"# Mountlet app settings.
# rclone account credentials stay in rclone.conf.

[app]
mount_base = "/data/My \"cloud\" \\ files"
auto_mount = true
auto_mount_delay = 3.5
start_at_login = true
integrated_file_edits = true

[tray]
file_manager = "nautilus"
open_folder_behavior = "new_window"
focus_file_manager = false

[ui]
window_mode = "single"
theme = "dark"
zoom_steps = -2
file_list_max_items = 40

[sync]
remote_check_interval = 45
config_remote = "Work Drive"
config_path = "Backup/config.mountlet"

[notices]
info = "off"
important = "tray"
check_interval = 7200

[shortcuts]
browser_copy = "Ctrl+C, Ctrl+Insert"
common_next = ""
common_search = "F"
"#;

#[test]
fn app_settings_keep_their_exact_file_format() {
    in_private_home("app_settings_keep_their_exact_file_format", |_| {
        let path = app_config_path().unwrap();
        let defaults = app_settings();
        assert_eq!(
            serde_json::to_value(&defaults).unwrap(),
            serde_json::json!({
                "mountBase": "", "autoMount": false, "autoMountDelay": 2.0,
                "startAtLogin": false, "integratedFileEdits": false, "fileManager": "",
                "openFolderBehavior": "current_desktop", "focusFileManager": true,
                "windowMode": platform::effective_window_mode("multiple"), "theme": "system",
                "zoomSteps": 0, "fileListMaxItems": 0, "remoteCheckInterval": 30.0,
                "noticeInfoDisplay": "tray", "noticeImportantDisplay": "dialog",
                "noticeCheckInterval": 14400.0, "configSyncRemote": "",
                "configSyncPath": "Mountlet/config.mountlet", "shortcuts": {}
            })
        );

        write(&path, APP_SETTINGS);
        let settings = app_settings();
        assert_eq!(settings.mount_base, r#"/data/My "cloud" \ files"#);
        assert_eq!(
            settings.shortcuts["browser_copy"],
            ["Ctrl+C", "Ctrl+Insert"]
        );
        assert!(settings.shortcuts["common_next"].is_empty());
        save_app_settings_file(&settings).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), APP_SETTINGS);
        assert!(no_temporary_files(path.parent().unwrap()));

        // Values that a person typed incorrectly fall back or are limited.
        write(
            &path,
            "[app]\nauto_mount = yes\nauto_mount_delay = -4\n[ui]\ntheme = \"pink\"\nzoom_steps = 90\n[sync]\nremote_check_interval = soon\nconfig_path = \"\"\n",
        );
        let settings = app_settings();
        assert!(settings.auto_mount);
        assert_eq!(settings.auto_mount_delay, 0.0);
        assert_eq!(settings.theme, "system");
        assert_eq!(settings.zoom_steps, 6);
        assert_eq!(settings.remote_check_interval, 30.0);
        assert_eq!(settings.config_sync_path, "Mountlet/config.mountlet");
    });
}

const MOUNT_SETTINGS: &str = r#"# Per-remote Mountlet settings.
# Remote names must match the names shown by rclone.

[remotes."Photos"]
enabled = false
order = 0
mount_path = ""
remote_path = "Albums/2026"
mount_flags = ""
auto_mount = false

[remotes."Work Drive"]
enabled = true
order = 1
mount_path = "/srv/work \"main\""
remote_path = ""
mount_flags = "--read-only --vfs-cache-mode full"
auto_mount = true

[remotes."Later"]
enabled = true
mount_path = ""
remote_path = ""
mount_flags = """#;

#[test]
fn mount_settings_keep_their_exact_file_format() {
    in_private_home("mount_settings_keep_their_exact_file_format", |_| {
        let path = mountlet_config_dir().unwrap().join("mounts.toml");
        assert!(mount_settings().is_empty());

        write(&path, MOUNT_SETTINGS);
        let settings = mount_settings();
        assert_eq!(settings.len(), 3);
        assert_eq!(
            settings["Work Drive"].mount_path.as_deref(),
            Some(r#"/srv/work "main""#)
        );
        assert_eq!(settings["Work Drive"].mount_flags.len(), 3);
        assert_eq!(settings["Photos"].mount_path, None);
        assert_eq!(settings["Photos"].auto_mount, Some(false));
        assert_eq!(settings["Later"].auto_mount, None);
        assert_eq!(settings["Later"].order, None);
        for (name, settings) in &settings {
            update_mount_section(name, name, settings).unwrap();
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), MOUNT_SETTINGS);
        assert!(no_temporary_files(path.parent().unwrap()));

        // A renamed remote keeps its place; the others do not change.
        let renamed = settings["Work Drive"].clone();
        update_mount_section("Work Drive", "Office", &renamed).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            MOUNT_SETTINGS.replace("Work Drive", "Office")
        );
        remove_mount_section("Later").unwrap();
        assert_eq!(mount_settings().len(), 2);
    });
}

#[test]
fn reordering_remotes_changes_only_the_order_lines() {
    in_private_home("reordering_remotes_changes_only_the_order_lines", |_| {
        let path = mountlet_config_dir().unwrap().join("mounts.toml");
        write(
            &path,
            "# My notes\n\n[remotes.\"A\"]\nenabled = true\norder = 0\nfuture_key = 7\n\n[remotes.\"B\"]\nenabled = false\nmount_flags = \"--read-only\"\n",
        );
        save_remote_order_file(&["B".into(), "A".into(), "C".into()]).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "# My notes\n\n[remotes.\"A\"]\nenabled = true\norder = 1\nfuture_key = 7\n\n[remotes.\"B\"]\nenabled = false\norder = 0\nmount_flags = \"--read-only\"\n\n[remotes.\"C\"]\nenabled = true\norder = 2\nmount_path = \"\"\nremote_path = \"\"\nmount_flags = \"\"\n"
        );
    });
}

#[test]
fn base_folder_with_a_backslash_is_found() {
    in_private_home("base_folder_with_a_backslash_is_found", |_| {
        let base = r"C:\Cloud \\ files";
        write(
            &app_config_path().unwrap(),
            &format!("[app]\nmount_base = {}\n", toml_text::toml_string(base)),
        );
        assert_eq!(app_settings().mount_base, base);
        assert_eq!(
            crate::paths::offline_root().unwrap(),
            Path::new(base).join("offline")
        );
    });
}

// The packages bring their own rclone, so none has to be on the PATH.
#[cfg(unix)]
#[test]
fn rclone_options_are_read_without_rclone_on_the_path() {
    in_private_home(
        "rclone_options_are_read_without_rclone_on_the_path",
        |home| {
            use std::os::unix::fs::PermissionsExt;
            let config = home.join("elsewhere.conf");
            write(&config, "[photos]\ntype = iclouddrive\nservice = photos\n");
            let rclone = home.join("bundled-rclone");
            write(
                &rclone,
                &format!("#!/bin/sh\necho '{}'\n", config.display()),
            );
            fs::set_permissions(&rclone, fs::Permissions::from_mode(0o700)).unwrap();
            // Only this test runs in this process.
            env::set_var("RCLONE_PATH", &rclone);
            env::set_var("PATH", home);
            let used =
                crate::rclone_config::rclone_config_path(&crate::rclone_process::find_rclone())
                    .unwrap();
            let options = read_rclone_section(&used, "photos").unwrap();
            assert_eq!(options["service"], "photos");
        },
    );
}

// rclone can use a file outside its default folder, such as `~/.rclone.conf`.
#[cfg(unix)]
#[test]
fn setup_is_checked_in_the_file_that_rclone_uses() {
    in_private_home("setup_is_checked_in_the_file_that_rclone_uses", |home| {
        use std::os::unix::fs::PermissionsExt;
        let config = home.join("elsewhere.conf");
        write(
            &config,
            "[ready]\ntype = drive\ntoken = {\"access_token\":\"x\"}\n[new]\ntype = drive\n",
        );
        write(&home.join(".config/rclone/rclone.conf"), "");
        let rclone = home.join("rclone");
        write(
            &rclone,
            &format!("#!/bin/sh\necho '{}'\n", config.display()),
        );
        fs::set_permissions(&rclone, fs::Permissions::from_mode(0o700)).unwrap();
        // Only this test runs in this process.
        env::set_var("RCLONE_PATH", &rclone);
        let state = crate::remotes::discover_state().unwrap();
        let configured: Vec<_> = state
            .remote_list()
            .unwrap()
            .into_iter()
            .map(|remote| (remote.id, remote.configured))
            .collect();
        assert_eq!(configured, [("ready".into(), true), ("new".into(), false)]);
        let shown = remotes::configured_remotes(&state);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].id, "ready");
    });
}

#[cfg(unix)]
#[test]
fn missing_icloud_service_is_added_to_the_file_that_rclone_uses() {
    in_private_home(
        "missing_icloud_service_is_added_to_the_file_that_rclone_uses",
        |home| {
            use std::os::unix::fs::PermissionsExt;
            let account =
                "[Cloud]\ntype = iclouddrive\napple_id = a@example.com\ntrust_token = x\n";
            let used = home.join("elsewhere.conf");
            let unused = home.join(".config/rclone/rclone.conf");
            write(&used, account);
            write(&unused, account);
            let rclone = home.join("rclone");
            write(&rclone, &format!("#!/bin/sh\necho '{}'\n", used.display()));
            fs::set_permissions(&rclone, fs::Permissions::from_mode(0o700)).unwrap();
            // Only this test runs in this process.
            env::set_var("RCLONE_PATH", &rclone);
            let state = crate::remotes::startup_state();
            assert_eq!(state.remote_list().unwrap().len(), 2);
            assert_eq!(fs::read_to_string(&unused).unwrap(), account);
        },
    );
}

#[cfg(unix)]
#[test]
fn password_is_not_an_argument_of_rclone() {
    in_private_home("password_is_not_an_argument_of_rclone", |home| {
        use std::os::unix::fs::PermissionsExt;
        let rclone = home.join("rclone");
        write(
            &rclone,
            "#!/bin/sh\nread -r line\nprintf '%s|%s\\n' \"$*\" \"$line\"\n",
        );
        fs::set_permissions(&rclone, fs::Permissions::from_mode(0o700)).unwrap();
        let rclone = rclone.to_str().unwrap();
        for password in ["-starts with a dash", r#"a\b "c" $d ü"#] {
            assert_eq!(
                rclone_process::obscure_secret(rclone, password).unwrap(),
                format!("obscure -|{password}")
            );
        }
        assert!(rclone_process::obscure_secret(rclone, "one\ntwo").is_err());
    });
}

const RCLONE_CONFIG: &str = "# Written by hand\n[first]\ntype = drive\nclient_id = one\nunknown_option = keep me\n; a note\ntoken = {\"access_token\":\"a=b\"}\n\n[second]\ntype = drive\ntoken = other\n";

#[test]
fn rclone_edits_leave_every_other_line_unchanged() {
    let path = env::temp_dir().join(format!(
        "mountlet-rclone-exact-{}-{}.conf",
        std::process::id(),
        rand::random::<u64>()
    ));
    write(&path, RCLONE_CONFIG);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert_eq!(
        read_rclone_section(&path, "first").unwrap()["token"],
        r#"{"access_token":"a=b"}"#
    );

    // No updates: an exact copy.
    write_rclone_section(&path, "first", "first", &HashMap::new()).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), RCLONE_CONFIG);

    // Rename, change, remove with an empty value, and add.
    write_rclone_section(
        &path,
        "first",
        "renamed",
        &HashMap::from([
            ("client_id".into(), "two".into()),
            ("unknown_option".into(), String::new()),
            ("scope".into(), "drive".into()),
        ]),
    )
    .unwrap();
    let edited = "# Written by hand\n[renamed]\ntype = drive\nclient_id = two\n; a note\ntoken = {\"access_token\":\"a=b\"}\n\nscope = drive\n[second]\ntype = drive\ntoken = other\n";
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);

    assert!(write_rclone_section(&path, "missing", "missing", &HashMap::new()).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), edited);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn offline_manifest_keeps_unrelated_records_and_protection() {
    in_private_home(
        "offline_manifest_keeps_unrelated_records_and_protection",
        |home| {
            let manifest = offline_manifest_path().unwrap();
            let read = || -> serde_json::Value {
                serde_json::from_str(&fs::read_to_string(&manifest).unwrap()).unwrap()
            };
            let other = serde_json::json!({"notes.txt": {"protected": true, "future": [1, 2]}});
            write(
                &manifest,
                &serde_json::json!({"version": 1, "future": "kept", "remotes": {"other": other}})
                    .to_string(),
            );
            let folder = home.join("files/docs");
            write(&folder.join("sub/a.txt"), "hello");

            record_download("drive", "docs", &folder, true, Downloaded::default()).unwrap();
            let saved = read();
            assert_eq!(saved["version"], 1);
            assert_eq!(saved["future"], "kept");
            assert_eq!(saved["remotes"]["other"], other);
            let records = saved["remotes"]["drive"].as_object().unwrap();
            assert_eq!(
                records.keys().collect::<Vec<_>>(),
                ["docs", "docs/sub", "docs/sub/a.txt"]
            );
            let mut file = records["docs/sub/a.txt"].clone();
            assert!(file["local_mtime_ns"].as_u64().unwrap() > 0);
            file["local_mtime_ns"] = 0.into();
            assert_eq!(
                file,
                serde_json::json!({
                    "is_dir": false, "size": 5, "modified": "", "cached_at": "",
                    "protected": true, "complete": true, "local_size": 5, "local_mtime_ns": 0,
                    "local_sha256": "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
                })
            );

            // Opening a protected file again must not make it temporary.
            record_download(
                "drive",
                "docs/sub/a.txt",
                &folder.join("sub/a.txt"),
                false,
                Downloaded::default(),
            )
            .unwrap();
            assert_eq!(
                offline_records("drive")["docs/sub/a.txt"]["protected"],
                true
            );

            // A new baseline changes the content fields only.
            fs::write(folder.join("sub/a.txt"), "hello again").unwrap();
            let state = LocalFile::read(&folder.join("sub/a.txt")).unwrap();
            update_baseline("drive", "docs/sub/a.txt", &state).unwrap();
            let record = &read()["remotes"]["drive"]["docs/sub/a.txt"];
            assert_eq!(record["size"], 11);
            assert_eq!(record["local_size"], 11);
            assert_eq!(record["protected"], true);
            assert_eq!(read()["remotes"]["other"], other);
            assert!(update_baseline("drive", "unknown", &state).is_err());
            assert!(no_temporary_files(manifest.parent().unwrap()));
        },
    );
}

// Many people keep such files in another folder and link to them.
#[cfg(unix)]
#[test]
fn linked_configuration_files_stay_links() {
    in_private_home("linked_configuration_files_stay_links", |home| {
        for name in ["rclone.conf", "config.toml"] {
            let (link, file) = (home.join(name), home.join("dotfiles").join(name));
            write(&file, "old");
            std::os::unix::fs::symlink(&file, &link).unwrap();
        }
        let (rclone, app) = (home.join("rclone.conf"), home.join("config.toml"));
        rclone_config::replace_private_file(&rclone, b"new").unwrap();
        toml_text::replace_settings_file(&app, "new").unwrap();
        for link in [rclone, app] {
            assert!(link.is_symlink());
            assert_eq!(fs::read_to_string(link).unwrap(), "new");
        }
    });
}

fn listed(path: &str, is_dir: bool, size: u64) -> FileEntry {
    test_samples::entry("a", path, is_dir, size, "2026-01-02 03:04")
}

#[test]
fn search_index_finds_and_orders_names() {
    use metadata_index::*;
    in_private_home("search_index_finds_and_orders_names", |_| {
        let search = |query: &str, remote: Option<&str>, limit| -> Vec<String> {
            let request = SearchRequest {
                query: query.into(),
                remote_id: remote.map(Into::into),
                limit,
            };
            search(&request)
                .unwrap()
                .into_iter()
                .map(|found| format!("{}:{} {}", found.remote_id, found.path, found.quality))
                .collect()
        };
        assert!(search("report", None, 10).is_empty());
        let mut remote = test_samples::sample_state()
            .remote_list()
            .unwrap()
            .remove(0);
        for id in ["a", "b"] {
            remote.id = id.into();
            let entries = [
                listed("Work/Report", true, 0),
                listed("Work/report", false, 1),
                listed("Work/It's a report 100%", false, 2),
                listed("Work/report of a", false, 3),
            ];
            store_indexed_folder(&remote, "Work", &entries).unwrap();
        }
        assert_eq!(
            search("REPORT", Some("a"), 10),
            [
                "a:Work/Report exact",
                "a:Work/report exact",
                "a:Work/It's a report 100% phrase",
                "a:Work/report of a phrase",
            ]
        );
        assert_eq!(search("report", None, 10).len(), 8);
        assert_eq!(search("report", None, 2).len(), 3);
        assert_eq!(
            search("report it's", Some("b"), 10),
            ["b:Work/It's a report 100% filename"]
        );
        assert_eq!(search("100%", Some("b"), 10).len(), 1);
        assert!(search("\"report it's\"", None, 10).is_empty());

        rename_remote("a", "c", "New name").unwrap();
        assert!(search("report", Some("a"), 10).is_empty());
        assert_eq!(search("report", Some("c"), 10).len(), 4);
        forget_remote("c").unwrap();
        assert!(search("report", Some("c"), 10).is_empty());
        assert_eq!(search("report", Some("b"), 10).len(), 4);
    });
}

#[test]
fn listing_replaces_only_its_own_folder_in_the_index() {
    use metadata_index::{indexed_folder, store_indexed_folder};
    in_private_home("listing_replaces_only_its_own_folder_in_the_index", |_| {
        let names = |path: &str| -> Vec<String> {
            let entries = indexed_folder("a", path).unwrap();
            entries.into_iter().map(|entry| entry.path).collect()
        };
        let mut remote = test_samples::sample_state()
            .remote_list()
            .unwrap()
            .remove(0);
        remote.id = "a".into();
        let store = |path: &str, entries: &[FileEntry]| {
            store_indexed_folder(&remote, path, entries).unwrap();
        };
        store(
            "",
            &[
                listed("b", false, 1),
                listed("a", false, 1),
                listed("z", true, 0),
            ],
        );
        store("z", &[listed("z/inside", false, 5)]);
        assert_eq!(names(""), ["z", "a", "b"]);
        store("", &[listed("z", true, 0), listed("c", false, 1)]);
        assert_eq!(names(""), ["z", "c"]);
        // "z" is gone, and with it what was in it. "zz" only starts like it.
        store("z/deep", &[listed("z/deep/file", false, 1)]);
        store("zz", &[listed("zz/file", false, 1)]);
        store("", &[listed("zz", true, 0), listed("c", false, 1)]);
        assert!(names("z").is_empty() && names("z/deep").is_empty());
        assert_eq!(names("zz"), ["zz/file"]);
    });
}

#[test]
fn index_keeps_size_and_time() {
    use metadata_index::{indexed_folder, store_indexed_folder};
    in_private_home("index_keeps_size_and_time", |_| {
        let mut remote = test_samples::sample_state()
            .remote_list()
            .unwrap()
            .remove(0);
        remote.id = "a".into();
        store_indexed_folder(&remote, "z", &[listed("z/inside", false, 5)]).unwrap();
        let inside = indexed_folder("a", "z").unwrap().remove(0);
        assert_eq!((inside.size, inside.is_dir), (5, false));
        assert_eq!(inside.modified, "2026-01-02 03:04");
    });
}

#[test]
fn a_photo_stays_in_every_folder_that_shows_it() {
    use metadata_index::{indexed_folder, search, store_indexed_folder, SearchRequest};
    in_private_home("a_photo_stays_in_every_folder_that_shows_it", |_| {
        let mut remote = test_samples::sample_state()
            .remote_list()
            .unwrap()
            .remove(0);
        remote.id = "a".into();
        let photo = [listed("media/all/x.jpg", false, 1)];
        let (year, month) = ("media/by-year/2026", "media/by-month/2026/2026-01");
        for folder in [year, month] {
            store_indexed_folder(&remote, folder, &photo).unwrap();
        }
        let count = |folder: &str| indexed_folder("a", folder).unwrap().len();
        assert_eq!((count(year), count(month)), (1, 1));
        let found = search(&SearchRequest {
            query: "x.jpg".into(),
            remote_id: None,
            limit: 10,
        });
        assert_eq!(found.unwrap().len(), 1);
        // A folder that is gone no longer shows it.
        let years = "media/by-year";
        store_indexed_folder(&remote, years, &[listed(year, true, 0)]).unwrap();
        store_indexed_folder(&remote, years, &[]).unwrap();
        assert_eq!((count(year), count(month)), (0, 1));
    });
}

/// A stand-in for rclone that treats `cloud/<remote>` in the home folder as the remote.
#[cfg(unix)]
fn folder_rclone(home: &Path) -> String {
    use std::os::unix::fs::PermissionsExt;
    let rclone = home.join("rclone");
    write(
        &rclone,
        r#"#!/bin/sh
operation=$3; shift 3; keep=
[ "$1" = --ignore-existing ] && { keep=-n; shift; }
folder() { case "$1" in drive:*) echo "$HOME/cloud/${1#*:}";; *) echo "$1";; esac; }
source=$(folder "$1"); target=$(folder "$2")
[ -e "$source" ] || { echo "ERROR : object not found" >&2; exit 3; }
case $operation in
    lsjson) for item in "$source"/*; do
            [ -e "$item" ] || continue
            [ -d "$item" ] && dir=true || dir=false
            list="$list${list:+,}{\"Name\":\"${item##*/}\",\"Path\":\"${item##*/}\",\"IsDir\":$dir}"
        done; echo "[$list]";;
    # With -n, cp fails on macOS if it skips a file. rclone does not.
    copy) mkdir -p "$target"; cp -rp $keep "$source/." "$target/" || [ "$keep" ];;
    copyto) mkdir -p "$(dirname "$target")"; cp -rp "$source" "$target";;
    moveto) mkdir -p "$(dirname "$target")"; mv "$source" "$target";;
    purge | deletefile) rm -r "$source";;
esac
# What a test lets happen while rclone works.
[ -f "$HOME/meanwhile" ] && mv "$HOME/meanwhile" "$HOME/ran" && . "$HOME/ran"
exit 0
"#,
    );
    fs::set_permissions(&rclone, fs::Permissions::from_mode(0o700)).unwrap();
    rclone.to_str().unwrap().into()
}

/// Edits a file so that its size changes too.
fn append(path: &Path, text: &str) {
    let before = fs::read_to_string(path).unwrap();
    fs::write(path, before + text).unwrap();
}

#[cfg(unix)]
#[test]
fn edits_survive_dragging_and_saving_offline() {
    use offline_files::{prepare_drag, save_offline, ExportRequest};
    in_private_home("edits_survive_dragging_and_saving_offline", |home| {
        let rclone = folder_rclone(home);
        let config = home.join("rclone.conf");
        for name in ["a.txt", "b.txt", "sub/c.txt"] {
            write(&home.join("cloud/docs").join(name), "cloud");
        }
        let docs = home.join("Mountlet/offline/drive/docs");
        let read = |name: &str| fs::read_to_string(docs.join(name)).unwrap();
        let drag = |path: &str, is_dir| {
            let request = ExportRequest {
                remote_id: "drive".into(),
                path: path.into(),
                is_dir,
            };
            prepare_drag(&rclone, &config, &request).unwrap()
        };
        let edited = || offline_sync::edited_remotes().unwrap();

        // Dragging an edited file must not make its edit look synced.
        drag("docs/a.txt", false);
        append(&docs.join("a.txt"), " and an edit");
        drag("docs/a.txt", false);
        assert_eq!(edited(), ["drive"]);

        // One file of the folder is here. The others have to be fetched.
        drag("docs", true);
        assert_eq!(read("a.txt"), "cloud and an edit");
        assert_eq!(read("sub/c.txt"), "cloud");
        assert_eq!(edited(), ["drive"]);

        for (path, is_dir) in [("docs/a.txt", false), ("docs", true)] {
            save_offline(&rclone, &config, "drive", path, is_dir).unwrap();
            assert_eq!(read("a.txt"), "cloud and an edit");
            assert_eq!(edited(), ["drive"]);
        }
        assert!(offline_records("drive").values().all(is_protected));

        // The edit still reaches the cloud, and nothing is a conflict.
        let synced = offline_sync::sync_remote(&rclone, &config, "drive").unwrap();
        assert!(synced.conflicts.is_empty() && synced.failures.is_empty());
        let cloud = fs::read_to_string(home.join("cloud/docs/a.txt")).unwrap();
        assert_eq!(cloud, "cloud and an edit");
        assert!(edited().is_empty());

        // Without edits, saving again fetches the present version.
        write(&home.join("cloud/docs/b.txt"), "newer in the cloud");
        save_offline(&rclone, &config, "drive", "docs", true).unwrap();
        assert_eq!(read("b.txt"), "newer in the cloud");

        // With an edit in one file, the others still get the present version.
        append(&docs.join("a.txt"), " 2");
        write(&home.join("cloud/docs/b.txt"), "newest");
        save_offline(&rclone, &config, "drive", "docs", true).unwrap();
        assert_eq!(read("a.txt"), "cloud and an edit 2");
        assert_eq!(read("b.txt"), "newest");

        // Files that are edited, or opened for the first time, during the download.
        write(&home.join("cloud/docs/new.txt"), "new");
        write(
            &home.join("meanwhile"),
            "cd \"$HOME/Mountlet/offline/drive/docs\"; printf ' 1' >> b.txt; printf mine > new.txt",
        );
        save_offline(&rclone, &config, "drive", "docs", true).unwrap();
        assert_eq!([read("b.txt"), read("new.txt")], ["newest 1", "mine"]);
        let synced = offline_sync::sync_remote(&rclone, &config, "drive").unwrap();
        assert!(synced.conflicts.is_empty() && synced.failures.is_empty());
        for (name, text) in [
            ("a", "cloud and an edit 2"),
            ("b", "newest 1"),
            ("new", "mine"),
        ] {
            let cloud = home.join(format!("cloud/docs/{name}.txt"));
            assert_eq!(fs::read_to_string(cloud).unwrap(), text);
        }

        // An old version that Mountlet has no record of is not taken for an edit.
        write(&home.join("cloud/old/a.txt"), "present");
        write(&home.join("cloud/old/b\\c.txt"), "other");
        let old = home.join("Mountlet/offline/drive/old/a.txt");
        write(&old, "old");
        drag("old", true);
        assert!(offline_records("drive").contains_key("old/b\\c.txt"));
        offline_sync::sync_remote(&rclone, &config, "drive").unwrap();
        assert_eq!(fs::read_to_string(old).unwrap(), "present");

        // What an interrupted download left is removed, and nothing else stays.
        let incoming = home.join("Mountlet/offline/.incoming");
        write(&incoming.join("1-old/docs/a.txt"), "old");
        save_offline(&rclone, &config, "drive", "docs", true).unwrap();
        assert_eq!(fs::read_dir(incoming).unwrap().count(), 0);
    });
}

#[cfg(unix)]
#[test]
fn edits_during_a_sync_are_not_lost() {
    in_private_home("edits_during_a_sync_are_not_lost", |home| {
        let rclone = folder_rclone(home);
        let config = home.join("rclone.conf");
        let cloud = home.join("cloud/a.txt");
        let local = home.join("Mountlet/offline/drive/a.txt");
        let read = |path: &Path| fs::read_to_string(path).unwrap();
        let edit_meanwhile = |text: &str| {
            write(
                &home.join("meanwhile"),
                &format!("printf '{text}' >> '{}'", local.display()),
            )
        };
        let sync = || offline_sync::sync_remote(&rclone, &config, "drive").unwrap();
        for file in [&cloud, &local] {
            write(file, "text");
        }
        record_download("drive", "a.txt", &local, true, Downloaded::default()).unwrap();

        // During the comparison with an unchanged cloud.
        edit_meanwhile(" 1");
        sync();
        assert_eq!(
            (read(&cloud), read(&local)),
            ("text 1".into(), "text 1".into())
        );

        // During the upload, which is the second start of rclone.
        append(&local, " 2");
        write(
            &home.join("meanwhile"),
            &format!(
                "echo \"printf ' 3' >> '{}'\" > \"$HOME/meanwhile\"",
                local.display()
            ),
        );
        sync();
        assert_eq!(read(&cloud), "text 1 2");
        assert_eq!(offline_sync::edited_remotes().unwrap(), ["drive"]);
        sync();
        assert_eq!(
            (read(&cloud), read(&local)),
            ("text 1 2 3".into(), "text 1 2 3".into())
        );

        // While a newer version arrives from the cloud.
        append(&cloud, " cloud");
        edit_meanwhile(" 4");
        assert_eq!(sync().conflicts.len(), 1);
        assert_eq!(read(&local), "text 1 2 3 4");

        // While a conflict is resolved in favor of both versions.
        let conflict = sync().conflicts.remove(0);
        edit_meanwhile(" 5");
        let resolve = |choice| offline_sync::resolve(&rclone, &config, &conflict, choice);
        assert!(resolve("keep_both").is_err());
        assert_eq!(read(&local), "text 1 2 3 4 5");
        resolve("keep_both").unwrap();
        assert_eq!(read(&local), "text 1 2 3 cloud");
        assert!(sync().conflicts.is_empty());
    });
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_synced_hides_nothing_and_waits() {
    in_private_home(
        "a_file_that_cannot_be_synced_hides_nothing_and_waits",
        |home| {
            let rclone = folder_rclone(home);
            let config = home.join("rclone.conf");
            let offline = home.join("Mountlet/offline/drive");
            for name in ["gone.txt", "both.txt"] {
                write(&home.join("cloud").join(name), "text");
                write(&offline.join(name), "text");
                let copy = offline.join(name);
                record_download("drive", name, &copy, true, Downloaded::default()).unwrap();
                append(&copy, " here");
            }
            fs::remove_file(home.join("cloud/gone.txt")).unwrap();
            append(&home.join("cloud/both.txt"), " there");
            let edited = || offline_sync::edited_remotes().unwrap();
            assert_eq!(edited(), ["drive"]);
            let synced = offline_sync::sync_remote(&rclone, &config, "drive").unwrap();
            assert_eq!(synced.conflicts.len(), 1);
            assert_eq!(synced.failures.len(), 1);

            offline_sync::resolve(&rclone, &config, &synced.conflicts[0], "newer").unwrap();
            assert!(edited().is_empty());
            // The edit is not forgotten, and a new one is tried at once.
            assert_eq!(recorded_files("drive", "", has_edits).unwrap().len(), 1);
            append(&offline.join("gone.txt"), " again");
            assert_eq!(edited(), ["drive"]);
        },
    );
}

#[test]
fn clearing_the_cache_keeps_what_is_not_in_the_cloud() {
    in_private_home(
        "clearing_the_cache_keeps_what_is_not_in_the_cloud",
        |home| {
            let docs = home.join("Mountlet/offline/drive/docs");
            let names = ["edited.txt", "touched.txt", "same.txt", "sub/same.txt"];
            for name in names {
                write(&docs.join(name), "cloud");
            }
            record_download("drive", "docs", &docs, false, Downloaded::default()).unwrap();
            append(&docs.join("edited.txt"), " and an edit");
            // The same content with a new time is not an edit.
            write(&docs.join("touched.txt"), "cloud");
            // An editor can leave files that Mountlet knows nothing about.
            write(&docs.join("sub/unknown.txt"), "new");

            clear_cached(None, None).unwrap();
            let left = names.map(|name| docs.join(name).exists());
            assert_eq!(left, [true, false, false, false]);
            assert!(docs.join("sub/unknown.txt").exists());
            let records = offline_records("drive");
            assert_eq!(
                records.keys().collect::<Vec<_>>(),
                ["docs", "docs/edited.txt"]
            );
            assert_eq!(offline_sync::edited_remotes().unwrap(), ["drive"]);
        },
    );
}

#[cfg(unix)]
#[test]
fn local_copies_follow_changes_in_the_cloud() {
    use file_changes::{delete_item, move_item};
    in_private_home("local_copies_follow_changes_in_the_cloud", |home| {
        let state = crate::app_state::AppState::new(
            Some(folder_rclone(home)),
            Some(home.join("rclone.conf")),
        );
        let offline = home.join("Mountlet/offline/drive");
        for name in ["docs/a.txt", "docs/sub/b.txt", "docsx/c.txt"] {
            write(&home.join("cloud").join(name), "cloud");
            write(&offline.join(name), "cloud");
        }
        for folder in ["docs", "docsx"] {
            let copy = offline.join(folder);
            record_download("drive", folder, &copy, true, Downloaded::default()).unwrap();
        }
        let files = || -> Vec<String> {
            let mut files: Vec<_> = recorded_files("drive", "", |_, _| true)
                .unwrap()
                .into_iter()
                .collect();
            files.sort();
            files
        };
        let edited = || recorded_files("drive", "", has_edits).unwrap();
        let rename = |from: &str, to: &str| {
            let place = |path: &str| ("drive".to_string(), path.to_string());
            tauri::async_runtime::block_on(move_item(&state, place(from), place(to)))
        };
        append(&offline.join("docs/sub/b.txt"), " and an edit");

        rename("docs", "new/docs").unwrap();
        assert_eq!(
            files(),
            ["docsx/c.txt", "new/docs/a.txt", "new/docs/sub/b.txt"]
        );
        assert!(!offline.join("docs").exists());
        assert!(offline_records("drive").values().all(is_protected));
        assert!(edited().contains("new/docs/sub/b.txt"));

        // The edit would be lost under the file that takes its place.
        assert!(rename("docsx/c.txt", "new/docs/sub/b.txt").is_err());
        assert!(home.join("cloud/docsx/c.txt").exists());
        rename("docsx/c.txt", "new/docs/a.txt").unwrap();
        assert_eq!(files(), ["new/docs/a.txt", "new/docs/sub/b.txt"]);

        let config = home.join("rclone.conf");
        let rclone = state.rclone.as_deref().unwrap();
        let synced = offline_sync::sync_remote(rclone, &config, "drive").unwrap();
        assert!(synced.failures.is_empty() && edited().is_empty());

        let delete = delete_item(&state, "drive".into(), "new/docs/sub".into(), true);
        tauri::async_runtime::block_on(delete).unwrap();
        assert_eq!(files(), ["new/docs/a.txt"]);
        assert!(!offline.join("new/docs/sub").exists());
        let synced = offline_sync::sync_remote(rclone, &config, "drive").unwrap();
        assert!(synced.failures.is_empty());
    });
}

#[cfg(unix)]
#[test]
fn arriving_files_replace_others_only_on_request() {
    use file_changes::{transfer, upload, SameName, TransferRequest, UploadRequest};
    use offline_files::ExportRequest;
    in_private_home("arriving_files_replace_others_only_on_request", |home| {
        let state = crate::app_state::AppState::new(
            Some(folder_rclone(home)),
            Some(home.join("rclone.conf")),
        );
        let cloud = home.join("cloud");
        let read = |name: &str| fs::read_to_string(cloud.join(name)).unwrap();
        write(&cloud.join("in/a.txt"), "new a");
        write(&cloud.join("in/b.txt"), "new b");
        write(&cloud.join("out/a.txt"), "old a");
        let entry = |path: &str, is_dir| ExportRequest {
            remote_id: "drive".into(),
            path: path.into(),
            is_dir,
        };
        let send = |folder: &str, entries: &[ExportRequest], move_entries, same_name| {
            let request = TransferRequest {
                remote_id: "drive".into(),
                path: folder.into(),
                entries: entries.to_vec(),
                move_entries,
                same_name,
            };
            tauri::async_runtime::block_on(transfer(&state, request))
        };
        let both = [entry("in/b.txt", false), entry("in/a.txt", false)];

        // Also the file whose name is free has to wait for the answer.
        assert_eq!(send("out", &both, true, SameName::Ask).unwrap(), ["a.txt"]);
        assert!(!cloud.join("out/b.txt").exists() && cloud.join("in/b.txt").exists());
        assert_eq!(read("out/a.txt"), "old a");

        assert!(send("out", &both, false, SameName::KeepBoth)
            .unwrap()
            .is_empty());
        assert_eq!(
            [read("out/a.txt"), read("out/a (2).txt"), read("out/b.txt")],
            ["old a", "new a", "new b"]
        );
        send("out", &both, true, SameName::Overwrite).unwrap();
        assert_eq!(read("out/a.txt"), "new a");
        assert!(!cloud.join("in/a.txt").exists());

        // Into its own folder: a copy gets another name, and a move does nothing.
        let own = [entry("out/b.txt", false)];
        send("out", &own, false, SameName::Ask).unwrap();
        assert_eq!(read("out/b (2).txt"), "new b");
        send("out", &own, true, SameName::Ask).unwrap();
        assert_eq!(read("out/b.txt"), "new b");
        assert!(send("out/sub", &[entry("out", true)], false, SameName::Ask).is_err());

        let send = |folder: &str, same_name| {
            let request = UploadRequest {
                remote_id: "drive".into(),
                path: folder.into(),
                local_paths: ["one/a.txt", "two/a.txt"]
                    .map(|name| home.join(name).to_str().unwrap().into())
                    .into(),
                same_name,
            };
            tauri::async_runtime::block_on(upload(&state, request))
        };
        write(&home.join("one/a.txt"), "one");
        write(&home.join("two/a.txt"), "two");
        // The folder does not exist yet, and both files have the same name.
        assert!(send("fresh", SameName::Ask).unwrap().is_empty());
        assert_eq!(
            [read("fresh/a.txt"), read("fresh/a (2).txt")],
            ["one", "two"]
        );
        assert_eq!(send("out", SameName::Ask).unwrap(), ["a.txt", "a.txt"]);
        assert_eq!(read("out/a.txt"), "new a");
    });
}

#[test]
fn edits_are_found_before_copies_are_removed() {
    use offline_files::{edited_copies, remove_all_copies};
    in_private_home("edits_are_found_before_copies_are_removed", |home| {
        let offline = home.join("Mountlet/offline");
        for (remote, folder, protect) in [
            ("drive", "docs", true),
            ("drive", "cache", false),
            ("other", "docs", true),
        ] {
            let copy = offline.join(remote).join(folder);
            for name in ["same.txt", "edited.txt"] {
                write(&copy.join(name), "cloud");
            }
            record_download(remote, folder, &copy, protect, Downloaded::default()).unwrap();
            append(&copy.join("edited.txt"), " and an edit");
        }
        let found = |remote, paths: Option<&[&str]>, with_cache| -> Vec<String> {
            let paths: Option<Vec<String>> =
                paths.map(|paths| paths.iter().map(|path| path.to_string()).collect());
            let edits = edited_copies(remote, paths.as_deref(), with_cache).unwrap();
            edits
                .into_iter()
                .map(|edit| format!("{}:{}", edit.remote_id, edit.path))
                .collect()
        };
        assert_eq!(
            found(None, None, false),
            ["drive:docs/edited.txt", "other:docs/edited.txt"]
        );
        assert_eq!(
            found(Some("drive"), None, true),
            ["drive:cache/edited.txt", "drive:docs/edited.txt"]
        );
        // Nothing is removed twice, and nothing outside the selection counts.
        let selected: &[&str] = &["docs", "docs/edited.txt"];
        assert_eq!(
            found(Some("drive"), Some(selected), false),
            ["drive:docs/edited.txt"]
        );
        assert!(found(Some("drive"), Some(&["docs/same.txt"]), false).is_empty());
        assert!(found(Some("drive"), Some(&[]), false).is_empty());

        // Deleting a remote leaves nothing for a new one with the same name, except
        // files that Mountlet never recorded.
        write(&offline.join(".current/drive/docs/edited.txt"), "cloud");
        write(&offline.join("drive/cache/unknown.txt"), "new");
        remove_all_copies("drive").unwrap();
        assert!(offline_records("drive").is_empty());
        assert!(!offline.join("drive/docs").exists());
        assert!(!offline.join("drive/cache/edited.txt").exists());
        assert!(offline.join("drive/cache/unknown.txt").exists());
        assert!(!offline.join(".current/drive").exists());
        remove_all_copies("other").unwrap();
        assert!(!offline.join("other").exists());
        // A remote without copies.
        remove_all_copies("empty").unwrap();
    });
}
