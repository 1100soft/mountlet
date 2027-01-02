//! The search index: the names of all files and folders that Mountlet has listed,
//! in `metadata-index.sqlite3`.
//!
//! It also fills a folder that opens for the first time, before rclone answers.
//! It can be out of date, so use it only to show something, never to decide
//! whether a file exists.

use crate::app_state::{append_rclone_log, AppState, CacheState, FileEntry, Remote};
use crate::child_process::Command;
use crate::paths::home_relative;
use crate::rclone_messages::Failure;
use crate::rclone_process::ListedEntry;
use crate::remote_paths::checked_remote_path;
use rusqlite::{params, Connection, OpenFlags, ToSql, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::Manager;

/// `parent_path` is the folder that shows the entry. In Google Photos it can differ
/// from the parent in `path`, and several folders can show the same file. `index_state` names the remotes that were indexed
/// completely once.
const TABLES: &str = "
CREATE TABLE IF NOT EXISTS entries (
    remote_name TEXT NOT NULL,
    remote_display TEXT NOT NULL DEFAULT '',
    provider TEXT NOT NULL DEFAULT '',
    backend_type TEXT NOT NULL DEFAULT '',
    path TEXT NOT NULL,
    parent_path TEXT NOT NULL DEFAULT '',
    name TEXT NOT NULL,
    name_folded TEXT NOT NULL,
    is_dir INTEGER NOT NULL DEFAULT 0,
    size INTEGER NOT NULL DEFAULT 0,
    modified TEXT NOT NULL DEFAULT '',
    updated_at REAL NOT NULL DEFAULT 0,
    PRIMARY KEY (remote_name, path, parent_path)
);
CREATE INDEX IF NOT EXISTS idx_entries_parent ON entries(remote_name, parent_path);
CREATE INDEX IF NOT EXISTS idx_entries_name ON entries(name_folded);
CREATE TABLE IF NOT EXISTS index_state (
    remote_name TEXT PRIMARY KEY,
    complete INTEGER NOT NULL DEFAULT 0,
    completed_at REAL NOT NULL DEFAULT 0
);";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchRequest {
    pub(crate) query: String,
    /// Absent: search all remotes.
    pub(crate) remote_id: Option<String>,
    pub(crate) limit: usize,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SearchEntry {
    pub(crate) remote_id: String,
    pub(crate) remote_display: String,
    pub(crate) provider: String,
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) parent_path: String,
    pub(crate) is_dir: bool,
    pub(crate) size: u64,
    pub(crate) modified: String,
    /// `exact`, `phrase` or `filename`, from the best match to the weakest.
    pub(crate) quality: String,
}

fn database() -> Option<PathBuf> {
    home_relative(&[".local", "state", "mountlet", "metadata-index.sqlite3"])
}

/// `None` if nothing was indexed yet.
fn open_to_read() -> rusqlite::Result<Option<Connection>> {
    database()
        .filter(|path| path.is_file())
        .map(|path| Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY))
        .transpose()
}

fn open_to_write(database: &Path) -> Result<Connection, String> {
    if let Some(folder) = database.parent() {
        fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let mut connection = Connection::open(database).map_err(|error| error.to_string())?;
    // Older versions did not create all tables.
    connection
        .execute_batch(TABLES)
        .and_then(|()| allow_several_folders(&mut connection))
        .map_err(|error| error.to_string())?;
    Ok(connection)
}

/// Older versions had one row for each path, so a Google Photos folder took the files from
/// the others that show them too.
fn allow_several_folders(connection: &mut Connection) -> rusqlite::Result<()> {
    let is_old = |connection: &Connection| {
        connection.query_row(
            "SELECT count(*) = 2 FROM pragma_table_info('entries') WHERE pk > 0",
            [],
            |row| row.get::<_, bool>(0),
        )
    };
    if !is_old(connection)? {
        return Ok(());
    }
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // Another thread can have done it while this one waited.
    if is_old(&transaction)? {
        transaction.execute_batch(&format!(
            "ALTER TABLE entries RENAME TO old_entries;
            DROP INDEX IF EXISTS idx_entries_parent;
            DROP INDEX IF EXISTS idx_entries_name;
            {TABLES}
            INSERT INTO entries (remote_name, remote_display, provider, backend_type, path,
                parent_path, name, name_folded, is_dir, size, modified, updated_at)
            SELECT remote_name, remote_display, provider, backend_type, path,
                parent_path, name, name_folded, is_dir, size, modified, updated_at
            FROM old_entries;
            DROP TABLE old_entries;"
        ))?;
    }
    transaction.commit()
}

/// Splits a query at spaces. Quotes keep words together.
fn search_terms(query: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for character in query.chars() {
        if character == '"' {
            quoted = !quoted;
            continue;
        }
        if character.is_whitespace() && !quoted {
            if !current.is_empty() {
                result.push(current.to_lowercase());
                current.clear();
            }
        } else {
            current.push(character);
        }
    }
    if !current.is_empty() {
        result.push(current.to_lowercase());
    }
    result
}

#[tauri::command]
pub(crate) async fn search_index(request: SearchRequest) -> Result<Vec<SearchEntry>, String> {
    tauri::async_runtime::spawn_blocking(move || search(&request))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}

/// Names that contain every word of the query, the best matches first. Returns one
/// more than the limit if there are more, so that the page can say so.
///
/// A file that several folders show is found once, in the folder that was listed last. SQLite
/// takes the other columns from the row with the `max`.
pub(crate) fn search(request: &SearchRequest) -> rusqlite::Result<Vec<SearchEntry>> {
    let terms = search_terms(&request.query);
    if terms.is_empty() || request.limit == 0 {
        return Ok(Vec::new());
    }
    let Some(connection) = open_to_read()? else {
        return Ok(Vec::new());
    };
    let phrase = terms.join(" ");
    let limit = request.limit.saturating_add(1) as i64;
    let mut values: Vec<&dyn ToSql> = vec![&phrase, &request.remote_id, &limit];
    let mut conditions = Vec::new();
    for term in &terms {
        values.push(term);
        conditions.push(format!("instr(name_folded, ?{}) > 0", values.len()));
    }
    if request.remote_id.is_some() {
        conditions.push("remote_name = ?2".into());
    }
    let conditions = conditions.join(" AND ");
    let mut statement = connection.prepare(&format!(
        "SELECT remote_name, remote_display, provider, name, path, parent_path, is_dir, size,
            modified,
            CASE WHEN name_folded = ?1 THEN 'exact'
                WHEN instr(name_folded, ?1) > 0 THEN 'phrase'
                ELSE 'filename' END AS quality,
            max(updated_at)
        FROM entries
        WHERE {conditions}
        GROUP BY remote_name, path
        ORDER BY CASE quality WHEN 'exact' THEN 0 WHEN 'phrase' THEN 1 ELSE 2 END,
            is_dir DESC, name_folded
        LIMIT ?3"
    ))?;
    let rows = statement.query_map(&values[..], |row| {
        Ok(SearchEntry {
            remote_id: row.get(0)?,
            remote_display: row.get(1)?,
            provider: row.get(2)?,
            name: row.get(3)?,
            path: row.get(4)?,
            parent_path: row.get(5)?,
            is_dir: row.get(6)?,
            size: row.get::<_, i64>(7)?.max(0) as u64,
            modified: row.get(8)?,
            quality: row.get(9)?,
        })
    })?;
    rows.collect()
}

/// What the index knows about a folder. Empty if it was never listed. The offline
/// marks are not filled in.
pub(crate) fn indexed_folder(remote_id: &str, path: &str) -> rusqlite::Result<Vec<FileEntry>> {
    let Some(connection) = open_to_read()? else {
        return Ok(Vec::new());
    };
    let mut statement = connection.prepare(
        "SELECT path, name, is_dir, size, modified FROM entries
        WHERE remote_name = ?1 AND parent_path = ?2
        ORDER BY is_dir DESC, name_folded",
    )?;
    let rows = statement.query_map([remote_id, path], |row| {
        let path: String = row.get(0)?;
        Ok(FileEntry {
            id: format!("{remote_id}:{path}"),
            remote_id: remote_id.into(),
            path,
            name: row.get(1)?,
            is_dir: row.get(2)?,
            size: row.get::<_, i64>(3)?.max(0) as u64,
            modified: row.get(4)?,
            cache: CacheState::default(),
        })
    })?;
    rows.collect()
}

/// Replaces what the index knows about one folder. Also forgets what was in its
/// subfolders that no longer exist, or the search would still find those files.
pub(crate) fn store_indexed_folder(
    remote: &Remote,
    path: &str,
    entries: &[FileEntry],
) -> Result<(), String> {
    let Some(database) = database() else {
        return Ok(());
    };
    let mut connection = open_to_write(&database)?;
    (|| {
        let transaction = connection.transaction()?;
        let known: Vec<String> = transaction
            .prepare(
                "SELECT path FROM entries
                WHERE remote_name = ?1 AND parent_path = ?2 AND is_dir",
            )?
            .query_map([&remote.id, path], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let present: HashSet<&str> = entries
            .iter()
            .filter(|entry| entry.is_dir)
            .map(|entry| entry.path.as_str())
            .collect();
        for gone in known.iter().filter(|path| !present.contains(path.as_str())) {
            transaction.execute(
                "DELETE FROM entries
                WHERE remote_name = ?1 AND (substr(path, 1, length(?2)) = ?2
                    OR substr(parent_path || '/', 1, length(?2)) = ?2)",
                [&remote.id, &format!("{gone}/")],
            )?;
        }
        transaction.execute(
            "DELETE FROM entries WHERE remote_name = ?1 AND parent_path = ?2",
            [&remote.id, path],
        )?;
        insert_entries(
            &transaction,
            remote,
            entries.iter().map(|entry| (path, entry)),
        )?;
        transaction.commit()
    })()
    .map_err(|error: rusqlite::Error| error.to_string())
}

/// Adds entries, each with the folder that shows it.
fn insert_entries<'a>(
    transaction: &Transaction,
    remote: &Remote,
    entries: impl Iterator<Item = (&'a str, &'a FileEntry)>,
) -> rusqlite::Result<()> {
    let mut insert = transaction.prepare(
        "INSERT OR REPLACE INTO entries (remote_name, remote_display, provider, backend_type,
            path, parent_path, name, name_folded, is_dir, size, modified, updated_at)
        VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, unixepoch())",
    )?;
    for (folder, entry) in entries {
        insert.execute(params![
            remote.id,
            remote.name,
            remote.provider,
            entry.path,
            folder,
            entry.name,
            entry.name.to_lowercase(),
            entry.is_dir,
            entry.size as i64,
            entry.modified
        ])?;
    }
    Ok(())
}

/// Indexes every remote that was never indexed completely, one after the other.
///
/// The page calls this once, some seconds after the start. A remote that fails is
/// tried again at the next start.
#[tauri::command]
pub(crate) async fn start_initial_metadata_index(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let (rclone, config) = state.rclone_command()?;
    let remotes = state.remote_list()?;
    tauri::async_runtime::spawn_blocking(move || {
        for remote in remotes {
            // Google Photos exposes virtual/date trees that cannot be reliably
            // represented by one recursive listing. It remains visit-indexed.
            if remote.provider == "gphotos" || fully_indexed(&remote.id) {
                continue;
            }
            if let Err(failure) = index_remote_tree(&rclone, &config, &remote) {
                append_rclone_log(&app.state::<AppState>(), failure.log_text());
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    })
    .await
    .map_err(|error| error.to_string())
}

fn fully_indexed(remote_id: &str) -> bool {
    let complete = |connection: Connection| {
        connection.query_row(
            "SELECT complete FROM index_state WHERE remote_name = ?1",
            [remote_id],
            |row| row.get(0),
        )
    };
    matches!(
        open_to_read().map(|found| found.map(complete)),
        Ok(Some(Ok(1)))
    )
}

fn index_remote_tree(rclone: &str, config: &Path, remote: &Remote) -> Result<(), Failure> {
    let target = checked_remote_path(&remote.id, "")?;
    let output = Command::low_priority(rclone)
        .arg("--config")
        .arg(config)
        .args(["lsjson", &target, "--recursive", "--no-mimetype"])
        .output()
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        // The other output can hold thousands of entries.
        return Err(Failure::from_rclone(
            String::from_utf8_lossy(&output.stderr).trim(),
        ));
    }
    let entries: Vec<FileEntry> = serde_json::from_slice::<Vec<ListedEntry>>(&output.stdout)
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|entry| {
            let path = entry.path.trim_matches('/').to_string();
            entry.into_file_entry(&remote.id, path)
        })
        .collect();
    let database = database().ok_or("Metadata index path is unavailable")?;
    let mut connection = open_to_write(&database)?;
    (|| {
        let transaction = connection.transaction()?;
        transaction.execute("DELETE FROM entries WHERE remote_name = ?1", [&remote.id])?;
        let with_folder = entries.iter().map(|entry| {
            let folder = entry.path.rsplit_once('/').map_or("", |(folder, _)| folder);
            (folder, entry)
        });
        insert_entries(&transaction, remote, with_folder)?;
        transaction.execute(
            "INSERT OR REPLACE INTO index_state (remote_name, complete, completed_at)
            VALUES (?1, 1, unixepoch())",
            [&remote.id],
        )?;
        transaction.commit()
    })()
    .map_err(|error: rusqlite::Error| error.to_string().into())
}

/// Keeps the entries of a remote when its ID changes.
pub(crate) fn rename_remote(old: &str, new: &str, display: &str) -> Result<(), String> {
    let Some(database) = database().filter(|path| path.exists()) else {
        return Ok(());
    };
    let connection = open_to_write(&database)?;
    connection
        .execute(
            "UPDATE entries SET remote_name = ?1, remote_display = ?2 WHERE remote_name = ?3",
            [new, display, old],
        )
        .and_then(|_| {
            connection.execute(
                "UPDATE index_state SET remote_name = ?1 WHERE remote_name = ?2",
                [new, old],
            )
        })
        .map(|_| ())
        .map_err(|error| error.to_string())
}

pub(crate) fn forget_remote(remote_id: &str) -> Result<(), String> {
    let Some(database) = database().filter(|path| path.exists()) else {
        return Ok(());
    };
    let connection = open_to_write(&database)?;
    for table in ["entries", "index_state"] {
        connection
            .execute(
                &format!("DELETE FROM {table} WHERE remote_name = ?1"),
                [remote_id],
            )
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires the user's active metadata index"]
    fn active_metadata_search_smoke_test() {
        let results = search(&SearchRequest {
            query: "pdf".into(),
            remote_id: None,
            limit: 10,
        })
        .expect("metadata search should complete");
        assert!(results.len() <= 11);
        assert!(results
            .iter()
            .all(|result| result.name.to_lowercase().contains("pdf")));
    }

    #[test]
    fn quotes_keep_search_words_together() {
        assert_eq!(
            search_terms("Alpha \"two words\"  beta"),
            ["alpha", "two words", "beta"]
        );
        assert!(search_terms(" \"\" ").is_empty());
    }

    #[test]
    fn index_of_an_older_version_is_kept() {
        let mut connection = Connection::open_in_memory().unwrap();
        let old = TABLES.replace("path, parent_path)\n", "path)\n");
        assert_ne!(old, TABLES);
        connection.execute_batch(&old).unwrap();
        let add = |connection: &Connection, folder: &str| {
            connection.execute(
                "INSERT INTO entries (remote_name, path, parent_path, name, name_folded, size)
                VALUES ('a', 'media/all/x', ?1, 'X', 'x', 7)",
                [folder],
            )
        };
        add(&connection, "one").unwrap();
        assert!(add(&connection, "two").is_err());
        for _ in 0..2 {
            allow_several_folders(&mut connection).unwrap();
        }
        add(&connection, "two").unwrap();
        let found: (i64, i64) = connection
            .query_row("SELECT count(*), sum(size) FROM entries", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(found, (2, 14));
        let indexes: i64 = connection
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name LIKE 'idx_%' AND tbl_name = 'entries'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(indexes, 2);
    }
}
