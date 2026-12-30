//! Remotes and folders for tests.

use super::*;
use crate::app_state::{CacheState, FileEntry, Remote};
use std::collections::HashMap;
use std::sync::RwLock as StdRwLock;
use tokio::sync::RwLock;

pub(crate) fn entry(
    remote: &str,
    path: &str,
    is_dir: bool,
    size: u64,
    modified: &str,
) -> FileEntry {
    FileEntry {
        id: format!("{remote}:{path}"),
        remote_id: remote.into(),
        path: path.into(),
        name: path.rsplit('/').next().unwrap_or(path).into(),
        is_dir,
        size,
        modified: modified.into(),
        cache: CacheState::default(),
    }
}

pub(crate) fn sample_state() -> AppState {
    let remotes: Vec<Remote> = vec![
        (
            "drive-ehol",
            "EHol",
            "drive",
            "Drive",
            true,
            Some(5_400_000_000),
            Some(15_000_000_000),
        ),
        (
            "photos-ehol",
            "EHol",
            "gphotos",
            "Google Photos",
            false,
            None,
            None,
        ),
        (
            "drive-ehil",
            "EHil",
            "drive",
            "Drive",
            true,
            Some(2_900_000_000),
            Some(15_000_000_000),
        ),
        (
            "dropbox",
            "EHol",
            "dropbox",
            "Dropbox",
            true,
            Some(180_000_000),
            Some(2_000_000_000),
        ),
        (
            "onedrive",
            "EHil",
            "onedrive",
            "OneDrive",
            true,
            Some(60_000_000),
            Some(5_000_000_000),
        ),
        (
            "mega",
            "MEGA Personal",
            "mega",
            "MEGA",
            true,
            Some(250_000_000),
            Some(25_000_000_000),
        ),
        (
            "proton",
            "EH Proton",
            "protondrive",
            "Proton Drive",
            false,
            Some(0),
            Some(2_000_000_000),
        ),
        (
            "icloud-personal",
            "Personal",
            "iclouddrive",
            "iCloud",
            true,
            None,
            None,
        ),
        (
            "icloud-photos",
            "Photos",
            "iclouddrive",
            "iCloud",
            false,
            None,
            None,
        ),
    ]
    .into_iter()
    .map(
        |(id, name, provider, provider_label, mounted, used_bytes, total_bytes)| Remote {
            google_group: None,
            configured: true,
            id: id.into(),
            name: name.into(),
            provider: provider.into(),
            provider_label: provider_label.into(),
            mounted,
            used_bytes,
            total_bytes,
        },
    )
    .collect();

    let mut folders = HashMap::new();
    for remote in &remotes {
        let mut root = vec![
            entry(&remote.id, "Archive", true, 0, "2026-08-12 09:14"),
            entry(&remote.id, "Books", true, 0, "2026-08-10 18:21"),
            entry(&remote.id, "Medical records", true, 0, "2026-07-29 07:20"),
            entry(&remote.id, "Projects", true, 0, "2026-08-15 22:44"),
            entry(&remote.id, "Notes.docx", false, 5_325, "2026-08-15 09:05"),
            entry(
                &remote.id,
                "Release checklist.pdf",
                false,
                201_934,
                "2026-08-16 00:48",
            ),
        ];
        if let Some(file) = root.get_mut(4) {
            file.cache.cached = true;
        }
        if let Some(file) = root.get_mut(5) {
            file.cache.offline = true;
        }
        folders.insert((remote.id.clone(), String::new()), root);
        folders.insert(
            (remote.id.clone(), "Projects".into()),
            (0..2500)
                .map(|index| {
                    entry(
                        &remote.id,
                        &format!("Projects/Project {:04}.txt", index + 1),
                        false,
                        1200 + index * 37,
                        "2026-08-15 21:30",
                    )
                })
                .collect(),
        );
    }
    let registration_order = remotes.iter().map(|remote| remote.id.clone()).collect();
    AppState {
        remotes: StdRwLock::new(remotes),
        registration_order: StdRwLock::new(registration_order),
        folders: RwLock::new(folders),
        ..AppState::new(None, None)
    }
}
