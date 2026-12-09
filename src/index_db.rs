//! Opening the disposable SQLite index and healing a corrupt one (split out of index.rs to keep it short).

use super::RECOVERED_SUFFIX;
use rusqlite::Connection;
use std::fs;
use std::path::{Path, PathBuf};

/// True when the SQLite file is absent (it will be created), passes PRAGMA quick_check, or cannot be checked
/// for a reason other than corruption: a file busy or locked by another hive process is in use, not broken,
/// and must never be moved aside.
pub(crate) fn healthy(path: &Path) -> bool {
    if !path.exists() {
        return true;
    }
    let checked = Connection::open(path).and_then(|c| {
        c.busy_timeout(std::time::Duration::from_secs(10))?;
        c.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))
    });
    match checked {
        Ok(s) => s == "ok",
        Err(e) => !is_corruption(&e.to_string()),
    }
}

/// Rename a corrupt db and its -wal/-shm to *.corrupt-<time> (kept for inspection). False if it is locked.
pub(crate) fn move_aside(path: &Path) -> bool {
    let stamp = chrono::Local::now().format("%Y%m%d%H%M%S").to_string();
    let with = |suffix: &str| PathBuf::from(format!("{}{suffix}", path.display()));
    if fs::rename(path, with(&format!(".corrupt-{stamp}"))).is_err() {
        return false;
    }
    for side in ["-wal", "-shm"] {
        let _ = fs::rename(with(side), with(&format!("{side}.corrupt-{stamp}")));
    }
    true
}

/// Connection to the disposable index at `path`, healing corruption: a corrupt file is moved aside and rebuilt;
/// when another process still holds it open, every new process shares `<path>.recovered` instead. Returns
/// (connection, path actually used).
pub fn open_db(path: &Path) -> Result<(Connection, PathBuf), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let mut target = path.to_path_buf();
    if !healthy(path) {
        eprintln!(
            "hive: {} is corrupt; rebuilding the index from the vault",
            path.display()
        );
        if !move_aside(path) {
            // The index is disposable: drop the file that cannot be renamed and rebuild it from the vault.
            let _ = fs::remove_file(path);
            for side in ["-wal", "-shm"] {
                let _ = fs::remove_file(format!("{}{side}", path.display()));
            }
            if path.exists() {
                target = PathBuf::from(format!("{}{RECOVERED_SUFFIX}", path.display()));
                if !healthy(&target) && !move_aside(&target) {
                    return Err(format!(
                        "{} and {} are corrupt and locked",
                        path.display(),
                        target.display()
                    ));
                }
            }
        }
    }
    let conn = Connection::open(&target).map_err(|e| e.to_string())?;
    conn.busy_timeout(std::time::Duration::from_secs(10))
        .map_err(|e| e.to_string())?;
    enable_wal(&conn)?;
    Ok((conn, target))
}

/// Switch to WAL. A brand-new file starts in rollback mode, and when several processes switch it at once each
/// holds a shared lock and wants an exclusive one: SQLite then fails all but one with "database is locked"
/// at once, without the busy handler (deadlock avoidance). Seen in CI with 8 processes; retry for up to 10 s.
fn enable_wal(conn: &Connection) -> Result<(), String> {
    const TRIES: u32 = 200;
    for attempt in 0.. {
        match conn.query_row("PRAGMA journal_mode=WAL", [], |r| r.get::<_, String>(0)) {
            Ok(_) => return Ok(()),
            Err(e) if attempt < TRIES && e.to_string().contains("locked") => {
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    unreachable!("the loop returns")
}

/// Create or migrate the index tables. Read-only when the schema is already current (the usual case), so
/// opening the index never waits on another process's long refresh; otherwise one IMMEDIATE transaction, so
/// processes creating a fresh index at once cannot both read version 0 and drop each other's new tables.
pub(crate) fn init_schema(conn: &Connection, schema: &str) -> Result<(), String> {
    let current = || -> rusqlite::Result<bool> {
        let version: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let tables: i64 = conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name IN ('notes', 'notes_fts', 'note_vecs')",
            [],
            |r| r.get(0),
        )?;
        Ok(version == 4 && tables == 3)
    };
    if current().map_err(|e| e.to_string())? {
        return Ok(());
    }
    let setup = || -> rusqlite::Result<()> {
        let version: i32 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version != 4 {
            conn.execute_batch(
                "DROP TABLE IF EXISTS notes; DROP TABLE IF EXISTS notes_fts; PRAGMA user_version=4;",
            )?;
        }
        conn.execute_batch(schema)
    };
    conn.execute_batch("BEGIN IMMEDIATE")
        .map_err(|e| e.to_string())?;
    let done = setup().and_then(|_| conn.execute_batch("COMMIT"));
    if done.is_err() {
        let _ = conn.execute_batch("ROLLBACK");
    }
    done.map_err(|e| e.to_string())
}

/// An index built by another chunker version (or before chunking) is emptied once so the next refresh
/// re-indexes every note with the current chunk boundaries. The version lives in its own table instead of
/// `user_version`: an older binary sharing the DB would drop the tables on an unknown version, and the two
/// would rebuild in turn. The older binary still searches the chunked rows (it does not merge chunks).
pub(crate) fn ensure_chunker(conn: &Connection, version: &str) -> Result<(), String> {
    let e = |e: rusqlite::Error| e.to_string();
    let current = || -> rusqlite::Result<bool> {
        let has_table: i64 = conn.query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'index_meta'",
            [],
            |r| r.get(0),
        )?;
        if has_table == 0 {
            return Ok(false);
        }
        let v: Option<String> = conn
            .query_row(
                "SELECT value FROM index_meta WHERE key = 'chunker'",
                [],
                |r| r.get(0),
            )
            .ok();
        Ok(v.as_deref() == Some(version))
    };
    if current().map_err(e)? {
        return Ok(());
    }
    conn.execute_batch("BEGIN IMMEDIATE").map_err(e)?;
    let done = (|| -> rusqlite::Result<()> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS index_meta(key TEXT PRIMARY KEY, value TEXT);
             DELETE FROM notes; DELETE FROM notes_fts;",
        )?;
        conn.execute(
            "INSERT OR REPLACE INTO index_meta VALUES('chunker', ?1)",
            [version],
        )?;
        conn.execute_batch("COMMIT")
    })();
    if done.is_err() {
        let _ = conn.execute_batch("ROLLBACK");
    }
    done.map_err(e)
}

/// Errors SQLite raises for a damaged file (not for a busy or locked one).
pub(crate) fn is_corruption(err: &str) -> bool {
    err.contains("malformed") || err.contains("not a database")
}
