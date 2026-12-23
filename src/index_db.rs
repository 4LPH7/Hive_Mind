//! Opening the disposable SQLite index and healing a corrupt one (split out of index.rs to keep it short).

use super::{Index, RECOVERED_SUFFIX, REFRESH_EVERY_S};
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// A refresh that fails after this many seconds was waiting for a lock.
const SLOW_FAILURE_S: f64 = 1.0;

impl Index {
    /// Bring the index up to date with the vault. After a slow failure the next calls get the same error at once
    /// for REFRESH_EVERY_S, or every search of one request would wait for the lock again.
    pub fn refresh(&mut self, force: bool) -> Result<usize, String> {
        if let Some((at, e)) = self.failed_refresh.as_ref().filter(|_| !force) {
            if at.elapsed().as_secs_f64() < REFRESH_EVERY_S {
                return Err(e.clone());
            }
        }
        let start = Instant::now();
        let result = self.refresh_now(force);
        self.failed_refresh = match &result {
            Err(e) if start.elapsed().as_secs_f64() >= SLOW_FAILURE_S => {
                Some((Instant::now(), e.clone()))
            }
            _ => None,
        };
        result
    }
}

/// True when the SQLite file is absent (it will be created), passes PRAGMA quick_check, or cannot be checked
/// for a reason other than corruption: a file busy or locked by another hive process is in use, not broken,
/// and must never be moved aside. The check reads every page (most of a search's time on a big vault), so
/// `<path>.checked` keeps the mtime and size that last passed and an unchanged file is not checked again.
pub(crate) fn healthy(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return true;
    };
    let (stamp, passed) = (
        format!("{:?}", stat_key(&meta)),
        format!("{}.checked", path.display()),
    );
    if fs::read_to_string(&passed).is_ok_and(|s| s == stamp) {
        return true;
    }
    let checked = Connection::open(path).and_then(|c| {
        c.busy_timeout(std::time::Duration::from_secs(10))?;
        c.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))
    });
    match checked {
        Ok(s) if s == "ok" => {
            let _ = fs::write(passed, stamp);
            true
        }
        Ok(_) => false,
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

/// Bump when the project or title stored for a note is worked out differently. A key of its own beside `chunker`: an
/// older hive on the same index reads only that one, so the two do not rebuild the index in turn.
const FIELDS_VERSION: &str = "2";

/// An index built by another chunker version (or before chunking), or with other note fields, is emptied once so the
/// next refresh re-indexes every note with the current rules. The version lives in its own table instead of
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
        let same: i64 = conn.query_row(
            "SELECT count(*) FROM index_meta
             WHERE (key = 'chunker' AND value = ?1) OR (key = 'fields' AND value = ?2)",
            [version, FIELDS_VERSION],
            |r| r.get(0),
        )?;
        Ok(same == 2)
    };
    if current().map_err(e)? {
        return Ok(());
    }
    conn.execute_batch("BEGIN IMMEDIATE").map_err(e)?;
    let done = (|| -> rusqlite::Result<()> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS index_meta(key TEXT PRIMARY KEY, value TEXT);
             DELETE FROM notes; DELETE FROM notes_fts; DELETE FROM note_chunked;",
        )?;
        conn.execute(
            "INSERT OR REPLACE INTO index_meta VALUES('chunker', ?1), ('fields', ?2)",
            [version, FIELDS_VERSION],
        )?;
        conn.execute_batch("COMMIT")
    })();
    if done.is_err() {
        let _ = conn.execute_batch("ROLLBACK");
    }
    done.map_err(e)
}

/// The pieces of a question to look up (`tokens::grams`): all of a short one, and of a long one those that stand in the
/// fewest notes. They say most, and SQLite's ranking takes minutes for the thousands in a pasted page.
pub(crate) fn rarest(conn: &Connection, grams: &HashSet<String>) -> Result<Vec<String>, String> {
    const MAX_PIECES: usize = 64;
    let mut pieces: Vec<(i64, &String)> = grams.iter().map(|g| (0, g)).collect();
    if pieces.len() > MAX_PIECES {
        let e = |e: rusqlite::Error| e.to_string();
        conn.execute_batch(
            "CREATE VIRTUAL TABLE IF NOT EXISTS temp.pieces USING fts5vocab(main, notes_fts, row)",
        )
        .map_err(e)?;
        let mut notes = conn
            .prepare("SELECT doc FROM temp.pieces WHERE term = ?1")
            .map_err(e)?;
        for p in &mut pieces {
            p.0 = notes.query_row([p.1], |r| r.get(0)).unwrap_or(0);
        }
        pieces.retain(|p| p.0 > 0);
    }
    pieces.sort();
    pieces.truncate(MAX_PIECES);
    Ok(pieces.into_iter().map(|p| p.1.clone()).collect())
}

/// Every indexed note: path -> (mtime, size, sha256).
pub(crate) fn known_notes(
    conn: &Connection,
) -> Result<HashMap<String, (f64, i64, String)>, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let mut stmt = conn
        .prepare("SELECT path, mtime, size, sha256 FROM notes")
        .map_err(e)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))
        .map_err(e)?;
    Ok(rows.flatten().collect())
}

/// F5: `note_chunked` maps each long note this chunker split to the sha256 and mtime of the file it split. A
/// 2.10 binary sharing the DB re-inserts a changed long note as one whole row and updates `notes`, never this
/// table, so a long note whose sha or mtime differs from its mark is split again on the next refresh (the
/// mtime catches 2.10 rewriting a note reverted to text this chunker split before). A table of its own: a
/// column on `notes` breaks 2.10's positional INSERT, and a new user_version makes the two binaries rebuild
/// in turn. Created only when missing, so opening a current index stays read-only.
pub(crate) fn ensure_chunk_marks(conn: &Connection) -> Result<(), String> {
    let e = |e: rusqlite::Error| e.to_string();
    let exists: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE name = 'note_chunked'",
            [],
            |r| r.get(0),
        )
        .map_err(e)?;
    if exists == 0 {
        conn.execute_batch(CHUNK_MARKS).map_err(e)?;
    }
    Ok(())
}

pub(crate) const CHUNK_MARKS: &str =
    "CREATE TABLE IF NOT EXISTS note_chunked(path TEXT PRIMARY KEY, sha256 TEXT, mtime REAL);";

/// path -> (sha256, mtime) of the file this chunker split.
pub(crate) type ChunkMarks = HashMap<String, (String, f64)>;

pub(crate) fn chunk_marks(conn: &Connection) -> Result<ChunkMarks, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let mut stmt = conn
        .prepare("SELECT path, sha256, mtime FROM note_chunked")
        .map_err(e)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))
        .map_err(e)?;
    Ok(rows.flatten().collect())
}

/// True when a note's rows already match its file: a short note is one row in every version; a long one
/// needs this chunker's mark for this `sha` and `mtime`. `size` is the file size, an upper bound on the body.
pub(crate) fn chunked(marks: &ChunkMarks, rel: &str, sha: &str, mtime: f64, size: i64) -> bool {
    !crate::chunk::may_split(usize::try_from(size).unwrap_or(0))
        || marks
            .get(rel)
            .is_some_and(|(s, m)| s.as_str() == sha && (*m - mtime).abs() < 1e-4)
}

/// Record that this chunker split `rel` at `sha` and `mtime` (long notes only; see `chunked`).
pub(crate) fn mark_chunked(
    conn: &Connection,
    rel: &str,
    sha: &str,
    mtime: f64,
    size: i64,
) -> Result<(), String> {
    if !crate::chunk::may_split(usize::try_from(size).unwrap_or(0)) {
        return Ok(());
    }
    conn.execute(
        "INSERT OR REPLACE INTO note_chunked VALUES(?1, ?2, ?3)",
        rusqlite::params![rel, sha, mtime],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Drop the marks of notes that left the vault, in one statement.
pub(crate) fn forget_marks(conn: &Connection, gone: &[&String]) -> Result<(), String> {
    if gone.is_empty() {
        return Ok(());
    }
    let list = serde_json::to_string(gone).map_err(|e| e.to_string())?;
    conn.execute(
        "DELETE FROM note_chunked WHERE path IN (SELECT value FROM json_each(?1))",
        [list],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// `rows` read after a refresh that may have failed (another process can hold the index for longer than the busy
/// timeout). What was found is still good, but an empty answer from an index that is behind proves nothing.
pub(crate) fn up_to_date<T>(
    rows: Vec<T>,
    refreshed: Result<usize, String>,
) -> Result<Vec<T>, String> {
    match refreshed {
        Err(e) if rows.is_empty() || is_corruption(&e) => Err(format!(
            "the note index could not be refreshed ({e}), so notes may be missing from it; try again"
        )),
        Err(e) => {
            eprintln!("hive: index not refreshed, results may be out of date: {e}");
            Ok(rows)
        }
        Ok(_) => Ok(rows),
    }
}

/// Errors SQLite raises for a damaged file (not for a busy or locked one).
pub(crate) fn is_corruption(err: &str) -> bool {
    err.contains("malformed") || err.contains("not a database")
}

/// (mtime seconds, size) as stored in `notes`.
pub(crate) fn stat_key(m: &fs::Metadata) -> (f64, i64) {
    let dur = m
        .modified()
        .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
        .duration_since(std::time::SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    (dur.as_secs_f64(), m.len() as i64)
}

/// The note still has the mtime and size it had when refresh read it. If not, another process may already
/// have indexed newer text, and the snapshot is skipped; the next refresh sees the new mtime and indexes it.
pub(crate) fn unchanged(vault: &Path, rel: &str, mtime: f64, size: i64) -> bool {
    fs::metadata(vault.join(rel))
        .map(|m| stat_key(&m))
        .is_ok_and(|(t, s)| (t - mtime).abs() < 1e-4 && s == size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_unchanged_spots_an_edit_after_the_read() {
        let dir = std::env::temp_dir().join(format!("hive-unchanged-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.md"), "v1").unwrap();
        let (t, s) = stat_key(&fs::metadata(dir.join("a.md")).unwrap());
        assert!(unchanged(&dir, "a.md", t, s));
        fs::write(dir.join("a.md"), "v2 newer").unwrap();
        assert!(!unchanged(&dir, "a.md", t, s), "edited after the snapshot");
        fs::remove_file(dir.join("a.md")).unwrap();
        assert!(!unchanged(&dir, "a.md", t, s), "deleted after the snapshot");
        let _ = fs::remove_dir_all(&dir);
    }
}
