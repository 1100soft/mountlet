//! Icons for file types from the icon themes in `/usr/share/icons`. Other systems have no such
//! folder, so there the page uses its own icons.

use base64::{engine::general_purpose::STANDARD, Engine};
use std::fs;
use std::path::Path;

const THEMES: [&str; 4] = ["Adwaita", "hicolor", "breeze", "Papirus"];
const SIZES: [&str; 4] = ["48x48", "32x32", "24x24", "scalable"];

/// The icon as an address that the page can show, or `None` if no theme has it.
#[tauri::command(async)]
pub(crate) fn file_icon_data_url(name: String, is_dir: bool) -> Option<String> {
    if is_dir {
        return theme_icon(&[
            "places/folder",
            "mimetypes/inode-directory",
            "mimetypes/inode_directory",
        ]);
    }
    let extension = Path::new(&name)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let icon = mime_type(&extension).replace('/', "-");
    theme_icon(&[
        &format!("mimetypes/{icon}"),
        &format!("mimetypes/{}", icon.replace('-', "_")),
        "mimetypes/text-x-generic",
        "mimetypes/application-octet-stream",
    ])
}

/// Only one type for each kind of file, because its icon is all that matters.
fn mime_type(extension: &str) -> &'static str {
    match extension {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" => "image/jpeg",
        "mp3" | "ogg" | "wav" | "flac" | "m4a" => "audio/mpeg",
        "mp4" | "mkv" | "webm" | "mov" => "video/mp4",
        "pdf" => "application/pdf",
        "zip" | "7z" | "rar" | "tar" | "gz" => "application/zip",
        "txt" | "md" => "text/plain",
        "html" | "htm" => "text/html",
        "rs" | "py" | "ts" | "js" | "c" | "h" => "text/x-script",
        "docx" | "odt" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" | "ods" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        _ => "application/octet-stream",
    }
}

/// The first match. The theme counts most, then the size, then the order of `names`.
fn theme_icon(names: &[&str]) -> Option<String> {
    for theme in THEMES {
        for size in SIZES {
            let folder = Path::new("/usr/share/icons").join(theme).join(size);
            for name in names {
                for (extension, mime) in [("png", "image/png"), ("svg", "image/svg+xml")] {
                    let path = folder.join(format!("{name}.{extension}"));
                    if path.is_file() {
                        let data = STANDARD.encode(fs::read(path).ok()?);
                        return Some(format!("data:{mime};base64,{data}"));
                    }
                }
            }
        }
    }
    None
}
