use crate::common::{default_db_path, default_vault, is_relative_to, sha256};
use regex::Regex;
use rusqlite::{params, Connection};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

pub const TYPE_PRIOR: &[(&str, f64)] = &[
    ("project-memory", 1.4),
    ("adr", 1.25),
    ("note", 1.0),
    ("journal", 0.8),
];

pub const STATUS_PRIOR: &[(&str, f64)] = &[("superseded", 0.3), ("archived", 0.4)];

pub const PROJECT_BOOST: f64 = 2.0;
pub const AUTOCUT_RATIO: f64 = 0.30;
pub const REFRESH_EVERY_S: f64 = 2.0;
/// Upper bound on search hits; caller limits above this are clamped (MCP sends untrusted integers).
pub const MAX_SEARCH_LIMIT: usize = 100;
/// BM25 rows fetched before re-ranking, at least; the coverage boost can only lift notes in this pool.
const MIN_FETCH: usize = 50;
/// Score multiplier per unit of query coverage: a note matching every query word gets 1 + this.
/// Tuned on the dev set and fixture only (0.25..1.0 neutral there, 2.0 hurt the fixture).
pub const COVERAGE_WEIGHT: f64 = 1.0;
pub const SKIP_DIRS: &[&str] = &[
    ".git",
    ".obsidian",
    ".claude",
    ".agents",
    ".trash",
    "Python",
    "_attachments",
    "graph",
    "node_modules",
    "templates",
    "_template",
    ".claude-flow",
];

pub fn type_prior(t: &str) -> f64 {
    for &(k, v) in TYPE_PRIOR {
        if k == t {
            return v;
        }
    }
    1.0
}

pub fn status_prior(s: &str) -> f64 {
    for &(k, v) in STATUS_PRIOR {
        if k == s {
            return v;
        }
    }
    1.0
}

pub use crate::note::parse_note;

#[derive(Debug, Clone, serde::Serialize)]
pub struct Hit {
    pub path: String,
    pub title: String,
    pub project: String,
    pub r#type: String,
    pub status: String,
    pub updated: String,
    pub agent: String,
    pub source: String,
    pub score: f64,
    pub snippet: String,
}

pub struct Index {
    pub vault: PathBuf,
    pub conn: Connection,
    last_refresh: Option<Instant>,
    /// Path asked for; None for in-memory indexes (nothing to heal).
    requested: Option<PathBuf>,
    /// Path actually opened (the `.recovered` sibling while a corrupt file is still locked).
    pub db_path: Option<PathBuf>,
}

pub const RECOVERED_SUFFIX: &str = ".recovered";

/// `note_vecs` (feature `semantic`) sits beside the v4 tables without bumping user_version, so an older binary
/// sharing the DB neither drops it nor loops on a rebuild. A row counts only while its sha and model match.
const SCHEMA: &str =
    "CREATE TABLE IF NOT EXISTS notes(path TEXT PRIMARY KEY, mtime REAL, size INTEGER, sha256 TEXT, project TEXT,
        type TEXT, status TEXT, agent TEXT, updated TEXT, source TEXT, title TEXT);
     CREATE VIRTUAL TABLE IF NOT EXISTS notes_fts USING fts5(
        path UNINDEXED, title, meta, body, tokenize='porter unicode61');
     CREATE TABLE IF NOT EXISTS note_vecs(path TEXT PRIMARY KEY, sha TEXT, model TEXT, vec BLOB, head TEXT);";

/// Rescue mode (ADR 0012) runs when BM25 finds nothing or its best hit matches less than this fraction of the
/// query's content words. Frozen after a grid on eval_golden.json and the synthetic fixture only: every cut from
/// 0.3 to 0.75 scored the BM25 baseline exactly (dev R@5 29/30, nDCG@5 0.867; fixture MRR 1.0, nDCG@5 0.971);
/// 0.9 and 1.0 cost dev nDCG@5 0.010. 0.5 is the ADR's starting value, mid-plateau.
#[cfg(feature = "semantic")]
const COVERAGE_RESCUE: f64 = 0.5;
/// Cosine hits below this are dropped in rescue mode. The gibberish query `zzqxv plorbnak` reaches 0.347 on the
/// real vault (0.179 on the fixture); 0.35..0.50 scored identically on dev and fixture, so 0.40 keeps a 0.05
/// margin over gibberish while staying as low as the grid allows.
#[cfg(feature = "semantic")]
const SIM_FLOOR: f64 = 0.40;

/// ADR 0012 ordering in rescue mode: BM25 hits that cover the query, then cosine hits (already above the
/// similarity floor, best first), then the remaining BM25 hits. Scores are capped so the list stays sorted.
#[cfg_attr(not(feature = "semantic"), allow(dead_code))]
fn rescue_merge(bm25: Vec<Hit>, cos: Vec<Hit>, covers: impl Fn(&str) -> bool) -> Vec<Hit> {
    let (strong, weak): (Vec<Hit>, Vec<Hit>) = bm25.into_iter().partition(|h| covers(&h.path));
    let mut out = strong;
    out.extend(cos);
    out.extend(weak);
    let mut cap = f64::INFINITY;
    for h in &mut out {
        h.score = h.score.min(cap);
        cap = h.score;
    }
    out
}

/// One candidate before the priors: BM25 row, or a cosine-only note when `semantic` is on.
struct Cand {
    path: String,
    title: String,
    project: String,
    ntype: String,
    status: String,
    updated: String,
    agent: String,
    source: String,
    score: f64,
    snippet: String,
}

impl Cand {
    fn into_hit(self, score: f64) -> Hit {
        Hit {
            path: self.path,
            title: self.title,
            project: self.project,
            r#type: self.ntype,
            status: self.status,
            updated: self.updated,
            agent: self.agent,
            source: self.source,
            score: (score * 1000.0).round() / 1000.0,
            snippet: self.snippet,
        }
    }
}

/// True when the SQLite file is absent (it will be created) or passes PRAGMA quick_check.
fn healthy(path: &Path) -> bool {
    if !path.exists() {
        return true;
    }
    Connection::open(path)
        .and_then(|c| c.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)))
        .map(|s| s == "ok")
        .unwrap_or(false)
}

/// Rename a corrupt db and its -wal/-shm to *.corrupt-<time> (kept for inspection). False if it is locked.
fn move_aside(path: &Path) -> bool {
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
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout=10000;")
        .map_err(|e| e.to_string())?;
    Ok((conn, target))
}

/// Errors SQLite raises for a damaged file (not for a busy or locked one).
fn is_corruption(err: &str) -> bool {
    err.contains("malformed") || err.contains("not a database")
}

impl Index {
    pub fn new(vault: Option<PathBuf>, db_path: Option<PathBuf>) -> Result<Self, String> {
        let v = vault.unwrap_or_else(default_vault);
        let db = db_path.unwrap_or_else(default_db_path);
        let (conn, used) = open_db(&db)?;
        Self::init_schema(&conn)?;
        Ok(Self {
            vault: v,
            conn,
            last_refresh: None,
            requested: Some(db),
            db_path: Some(used),
        })
    }

    /// A long-running process hit corruption: reopen through open_db once.
    fn recover(&mut self) -> Result<(), String> {
        let Some(req) = self.requested.clone() else {
            return Err("in-memory index cannot be recovered".into());
        };
        let (conn, used) = open_db(&req)?;
        Self::init_schema(&conn)?;
        self.conn = conn;
        self.db_path = Some(used);
        self.last_refresh = None;
        Ok(())
    }

    fn init_schema(conn: &Connection) -> Result<(), String> {
        let user_version: i32 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap_or(0);

        if user_version != 4 {
            conn.execute_batch(
                "DROP TABLE IF EXISTS notes; DROP TABLE IF EXISTS notes_fts; PRAGMA user_version=4;",
            ).map_err(|e| e.to_string())?;
        }

        conn.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        conn.execute_batch(&format!("PRAGMA user_version=4; {SCHEMA}"))
            .map_err(|e| e.to_string())?;

        Ok(Self {
            vault: PathBuf::from("."),
            conn,
            last_refresh: None,
            requested: None,
            db_path: None,
        })
    }

    pub fn walk(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        let mut stack = vec![self.vault.clone()];

        while let Some(dir) = stack.pop() {
            if let Ok(entries) = fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    let file_name = path.file_name().and_then(|f| f.to_str()).unwrap_or("");
                    if path.is_dir() {
                        if !SKIP_DIRS.contains(&file_name) {
                            stack.push(path);
                        }
                    } else if path.extension().and_then(|ext| ext.to_str()) == Some("md") {
                        out.push(path);
                    }
                }
            }
        }
        out
    }

    pub fn refresh(&mut self, force: bool) -> Result<usize, String> {
        let now = Instant::now();
        if !force {
            if let Some(last) = self.last_refresh {
                if now.duration_since(last).as_secs_f64() < REFRESH_EVERY_S {
                    return Ok(0);
                }
            }
        }
        self.last_refresh = Some(now);

        let mut known: HashMap<String, (f64, i64, String)> = HashMap::new();
        {
            let mut stmt = self
                .conn
                .prepare("SELECT path, mtime, size, sha256 FROM notes")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, f64>(1)?,
                        row.get::<_, i64>(2)?,
                        row.get::<_, String>(3)?,
                    ))
                })
                .map_err(|e| e.to_string())?;
            for r in rows.flatten() {
                known.insert(r.0, (r.1, r.2, r.3));
            }
        }

        let mut seen = HashSet::new();
        let mut changed = 0usize;
        let files = self.walk();

        let tx = self.conn.transaction().map_err(|e| e.to_string())?;

        for full_path in files {
            let rel = match full_path.strip_prefix(&self.vault) {
                Ok(r) => r.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };
            seen.insert(rel.clone());

            let meta_res = fs::metadata(&full_path);
            let (mtime, size) = match meta_res {
                Ok(m) => {
                    let dur = m
                        .modified()
                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
                        .duration_since(std::time::SystemTime::UNIX_EPOCH)
                        .unwrap_or_default();
                    (dur.as_secs_f64(), m.len() as i64)
                }
                Err(_) => continue,
            };

            if !force {
                if let Some((k_mtime, k_size, _)) = known.get(&rel) {
                    if (k_mtime - mtime).abs() < 1e-4 && *k_size == size {
                        continue;
                    }
                }
            }

            let text = match fs::read_to_string(&full_path) {
                Ok(t) => t,
                Err(_) => continue,
            };

            let hash = sha256(text.as_bytes());

            if let Some((_, _, k_hash)) = known.get(&rel) {
                if k_hash == &hash {
                    tx.execute(
                        "UPDATE notes SET mtime = ?, size = ? WHERE path = ?",
                        params![mtime, size, &rel],
                    )
                    .map_err(|e| e.to_string())?;
                    continue;
                }
            }

            let (meta, parsed_title, body) = parse_note(&text);
            let title = if !parsed_title.is_empty() {
                parsed_title
            } else {
                Path::new(&rel)
                    .file_stem()
                    .and_then(|f| f.to_str())
                    .unwrap_or("")
                    .to_string()
            };

            let project = if let Some(p) = meta.get("project") {
                p.clone()
            } else if rel.starts_with("projects/") {
                rel.split('/').nth(1).unwrap_or("").to_string()
            } else {
                String::new()
            };

            let ntype = meta
                .get("type")
                .cloned()
                .unwrap_or_else(|| "note".to_string());
            let status = meta
                .get("status")
                .cloned()
                .unwrap_or_else(|| "active".to_string());
            let agent = meta.get("agent").cloned().unwrap_or_default();
            let updated = meta.get("updated").cloned().unwrap_or_default();
            let source = meta.get("source").cloned().unwrap_or_default();

            tx.execute("DELETE FROM notes_fts WHERE path=?", params![&rel])
                .map_err(|e| e.to_string())?;

            tx.execute(
                "INSERT OR REPLACE INTO notes VALUES(?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    &rel, mtime, size, &hash, &project, &ntype, &status, &agent, &updated, &source,
                    &title
                ],
            )
            .map_err(|e| e.to_string())?;

            let rel_words: Vec<&str> = rel
                .trim_end_matches(".md")
                .split(['/', '_', '.', '-'])
                .collect();
            let meta_text = format!("{} {} {}", project, ntype, rel_words.join(" "));

            tx.execute(
                "INSERT INTO notes_fts VALUES(?,?,?,?)",
                params![&rel, &title, &meta_text, &body],
            )
            .map_err(|e| e.to_string())?;

            changed += 1;
        }

        for (rel, _) in known {
            if !seen.contains(&rel) {
                tx.execute("DELETE FROM notes WHERE path=?", params![&rel])
                    .map_err(|e| e.to_string())?;
                tx.execute("DELETE FROM notes_fts WHERE path=?", params![&rel])
                    .map_err(|e| e.to_string())?;
                changed += 1;
            }
        }

        tx.commit().map_err(|e| e.to_string())?;
        #[cfg(feature = "semantic")]
        self.embed_missing()?;
        Ok(changed)
    }

    /// Embed every note without a vector for its current sha and model (new, changed, or indexed by a build
    /// without `semantic`); drop vectors of deleted notes.
    #[cfg(feature = "semantic")]
    fn embed_missing(&mut self) -> Result<(), String> {
        let e = |e: rusqlite::Error| e.to_string();
        let missing: HashMap<String, String> = {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT n.path, n.sha256 FROM notes n LEFT JOIN note_vecs v
                     ON v.path = n.path AND v.sha = n.sha256 AND v.model = ?1 WHERE v.path IS NULL",
                )
                .map_err(e)?;
            let rows = stmt
                .query_map(params![crate::semantic::MODEL_ID], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(e)?;
            rows.flatten().collect()
        };
        let tx = self.conn.transaction().map_err(e)?;
        // Every refresh, not only when notes changed: a DB shared with a build without `semantic` can lose notes
        // that build never pruned vectors for.
        tx.execute(
            "DELETE FROM note_vecs WHERE path NOT IN (SELECT path FROM notes)",
            [],
        )
        .map_err(e)?;
        if !missing.is_empty() {
            // One pass over the FTS table (its path column has no index).
            let mut todo: Vec<(String, String, String)> = Vec::new();
            {
                let mut stmt = tx
                    .prepare("SELECT path, title, body FROM notes_fts")
                    .map_err(e)?;
                let rows = stmt
                    .query_map([], |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                        ))
                    })
                    .map_err(e)?;
                for (path, title, body) in rows.flatten() {
                    if missing.contains_key(&path) {
                        todo.push((path, title, body));
                    }
                }
            }
            let texts: Vec<String> = todo.iter().map(|(_, t, b)| format!("{t}\n{b}")).collect();
            let vecs = crate::semantic::embed(&texts);
            for ((path, _, body), v) in todo.iter().zip(vecs) {
                let head: String = body
                    .split_whitespace()
                    .take(18)
                    .collect::<Vec<_>>()
                    .join(" ");
                tx.execute(
                    "INSERT OR REPLACE INTO note_vecs VALUES(?,?,?,?,?)",
                    params![
                        path,
                        missing[path],
                        crate::semantic::MODEL_ID,
                        crate::semantic::to_blob(&v),
                        head
                    ],
                )
                .map_err(e)?;
            }
        }
        tx.commit().map_err(e)
    }

    /// Cosine top `n` over cached note vectors (same project filter as BM25), as candidates with their
    /// metadata and a fallback snippet.
    #[cfg(feature = "semantic")]
    fn cosine_top(&self, query: &str, project_filter: &str, n: usize) -> Result<Vec<Cand>, String> {
        let q = crate::semantic::embed(&[query.to_string()]).remove(0);
        let mut stmt = self
            .conn
            .prepare(
                "SELECT v.path, v.vec, v.head, n.title, n.project, n.type, n.status, n.updated, n.agent, n.source
                 FROM note_vecs v JOIN notes n ON n.path = v.path AND n.sha256 = v.sha
                 WHERE v.model = ?1 AND (?2 = '' OR n.project IN (?2, '', 'global'))",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![crate::semantic::MODEL_ID, project_filter], |r| {
                let v = crate::semantic::from_blob(&r.get::<_, Vec<u8>>(1)?);
                Ok(Cand {
                    path: r.get(0)?,
                    snippet: r.get::<_, String>(2)?,
                    title: r.get(3)?,
                    project: r.get(4)?,
                    ntype: r.get(5)?,
                    status: r.get(6)?,
                    updated: r.get(7)?,
                    agent: r.get(8)?,
                    source: r.get(9)?,
                    score: crate::semantic::dot(&q, &v) as f64,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut out: Vec<Cand> = rows.flatten().collect();
        out.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        out.truncate(n);
        Ok(out)
    }

    /// BM25 search; heals a corrupt index once.
    pub fn search(
        &mut self,
        query: &str,
        project: &str,
        limit: usize,
        scope: &str,
    ) -> Result<Vec<Hit>, String> {
        let limit = limit.min(MAX_SEARCH_LIMIT);
        match self.search_inner(query, project, limit, scope) {
            Err(e) if is_corruption(&e) && self.recover().is_ok() => {
                self.search_inner(query, project, limit, scope)
            }
            other => other,
        }
    }

    fn search_inner(
        &mut self,
        query: &str,
        project: &str,
        limit: usize,
        scope: &str,
    ) -> Result<Vec<Hit>, String> {
        let _ = self.refresh(false);

        let re_terms = Regex::new(r"\w+").unwrap();
        let terms: Vec<&str> = re_terms.find_iter(query).map(|m| m.as_str()).collect();
        if terms.is_empty() {
            return Ok(Vec::new());
        }

        let match_expr = terms
            .iter()
            .map(|t| format!("\"{}\"", t))
            .collect::<Vec<_>>()
            .join(" OR ");

        let coverage = self.coverage(&terms)?;
        let cov_boost =
            |path: &str| 1.0 + COVERAGE_WEIGHT * coverage.get(path).copied().unwrap_or(0.0);
        let fetch_limit = (limit * 4).max(MIN_FETCH);
        // Same filter for both lists: own project plus global notes when scope is "project".
        let project_filter = if scope == "project" && !project.is_empty() {
            project
        } else {
            ""
        };
        let mut cands: Vec<Cand> = Vec::new();
        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT f.path, n.title, n.project, n.type, n.status, n.updated, n.agent, n.source,
                        -bm25(notes_fts, 0.0, 5.0, 2.0, 1.0) AS s,
                        snippet(notes_fts, 3, '[', ']', '...', 18)
                 FROM notes_fts f JOIN notes n ON n.path = f.path
                 WHERE notes_fts MATCH ?1 AND (?2 = '' OR n.project IN (?2, '', 'global'))
                 ORDER BY s DESC LIMIT ?3",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(
                    params![match_expr, project_filter, fetch_limit as i64],
                    |row| {
                        Ok(Cand {
                            path: row.get(0)?,
                            title: row.get(1)?,
                            project: row.get(2)?,
                            ntype: row.get(3)?,
                            status: row.get(4)?,
                            updated: row.get(5)?,
                            agent: row.get(6)?,
                            source: row.get(7)?,
                            score: row.get(8)?,
                            snippet: row
                                .get::<_, String>(9)?
                                .split_whitespace()
                                .collect::<Vec<_>>()
                                .join(" "),
                        })
                    },
                )
                .map_err(|e| e.to_string())?;
            cands.extend(rows.flatten());
        }

        let mut hits = Vec::new();
        for c in cands {
            let mut score =
                c.score * type_prior(&c.ntype) * status_prior(&c.status) * cov_boost(&c.path);
            if !project.is_empty() && c.project == project {
                score *= PROJECT_BOOST;
            }
            hits.push(c.into_hit(score));
        }

        // GOV-02: quarantined inbox proposals / codices never surface (before autocut, like hive.py)
        let rules = crate::policy::load_rules(&self.vault);
        let visible = |h: &Hit| {
            rules.is_empty()
                || !crate::policy::note_hidden(&rules, &h.path, &h.source, &h.agent, &h.updated)
        };
        hits.retain(&visible);

        hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        if !hits.is_empty() {
            let floor = AUTOCUT_RATIO * hits[0].score;
            hits.retain(|h| h.score >= floor);
        }

        // ADR 0012: the model is consulted only when BM25 is weak (no hit, or the best hit covers too little of
        // the query); confident keyword queries never load it.
        #[cfg(feature = "semantic")]
        {
            let covers = |p: &str| coverage.get(p).copied().unwrap_or(0.0) >= COVERAGE_RESCUE;
            if hits.first().is_none_or(|h| !covers(&h.path)) {
                let have: HashSet<String> = hits.iter().map(|h| h.path.clone()).collect();
                let cos: Vec<Hit> = self
                    .cosine_top(query, project_filter, fetch_limit)?
                    .into_iter()
                    .filter(|c| c.score >= SIM_FLOOR && !have.contains(&c.path))
                    .map(|c| {
                        let s = c.score;
                        c.into_hit(s)
                    })
                    .filter(&visible)
                    .collect();
                hits = rescue_merge(hits, cos, covers);
            }
        }

        hits.truncate(limit);
        Ok(hits)
    }

    /// Fraction of the distinct query words (stopwords dropped unless that leaves none) each note matches.
    /// One MATCH per word over the whole table, so a note outside the BM25 top rows still gets its value.
    fn coverage(&self, terms: &[&str]) -> Result<HashMap<String, f64>, String> {
        let mut seen = HashSet::new();
        let all: Vec<String> = terms
            .iter()
            .map(|t| t.to_lowercase())
            .filter(|t| seen.insert(t.clone()))
            .collect();
        let content: Vec<String> = all
            .iter()
            .filter(|t| !crate::tokens::is_stopword(t))
            .cloned()
            .collect();
        let words = if content.is_empty() { all } else { content };
        let mut stmt = self
            .conn
            .prepare("SELECT DISTINCT path FROM notes_fts WHERE notes_fts MATCH ?")
            .map_err(|e| e.to_string())?;
        let mut counts: HashMap<String, usize> = HashMap::new();
        for w in &words {
            let rows = stmt
                .query_map(params![format!("\"{w}\"")], |row| row.get::<_, String>(0))
                .map_err(|e| e.to_string())?;
            for p in rows.flatten() {
                *counts.entry(p).or_default() += 1;
            }
        }
        let n = words.len() as f64;
        Ok(counts.into_iter().map(|(p, c)| (p, c as f64 / n)).collect())
    }

    pub fn note(&self, rel: &str) -> String {
        let full = self.vault.join(rel);
        if let Ok(resolved) = full.canonicalize() {
            if let Ok(v_resolved) = self.vault.canonicalize() {
                if !is_relative_to(&resolved, &v_resolved) {
                    return String::new();
                }
            }
        }
        fs::read_to_string(&full).unwrap_or_default()
    }

    pub fn by_project(
        &mut self,
        project: &str,
        ntype: &str,
    ) -> Result<Vec<(String, String, String, String)>, String> {
        let _ = self.refresh(false);
        let mut stmt = self.conn.prepare(
            "SELECT path, title, status, updated FROM notes WHERE project=? AND type=? ORDER BY path"
        ).map_err(|e| e.to_string())?;

        let rows = stmt
            .query_map(params![project, ntype], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .map_err(|e| e.to_string())?;

        let mut out = Vec::new();
        for r in rows.flatten() {
            out.push(r);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_corrupt_index_is_moved_aside_and_rebuilt() {
        let root = std::env::temp_dir().join(format!("hive-recover-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let vault = root.join("vault");
        fs::create_dir_all(vault.join("projects").join("demo")).unwrap();
        fs::write(
            vault.join("projects").join("demo").join("keys.md"),
            "---\ntype: note\nproject: demo\nagent: claude\nstatus: active\nupdated: 2026-11-26\n---\n# Cache keys\n\nzebracache rule\n",
        )
        .unwrap();
        let db = root.join("hive.sqlite");
        let mut bytes = b"SQLite format 3\x00".to_vec();
        bytes.extend(std::iter::repeat_n(0xffu8, 4096));
        fs::write(&db, bytes).unwrap();
        assert!(!healthy(&db));
        let mut idx = Index::new(Some(vault), Some(db.clone())).unwrap();
        let hits = idx.search("zebracache", "demo", 5, "project").unwrap();
        assert_eq!(
            hits.iter().map(|h| h.path.as_str()).collect::<Vec<_>>(),
            vec!["projects/demo/keys.md"]
        );
        assert_eq!(idx.db_path.as_deref(), Some(db.as_path()));
        let moved = fs::read_dir(&root)
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("hive.sqlite.corrupt-")
            })
            .count();
        assert_eq!(moved, 1, "kept for inspection");
        assert!(
            is_corruption("database disk image is malformed")
                && !is_corruption("database is locked")
        );
        drop(idx);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_fts5_in_memory() {
        let temp_dir = std::env::temp_dir().join(format!("hive_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&temp_dir);
        let mut idx =
            Index::new(Some(temp_dir.clone()), Some(temp_dir.join("test.sqlite"))).unwrap();

        let test_file = temp_dir.join("test.md");
        fs::write(&test_file, "---\ntype: note\nproject: proj\nstatus: active\nupdated: 2026-11-24\n---\n# Test Title\nContent about rust migration and fts5 search").unwrap();
        idx.refresh(true).unwrap();

        let hits = idx.search("migration", "proj", 5, "project").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, "test.md");
        assert_eq!(hits[0].title, "Test Title");
        let _ = fs::remove_dir_all(&temp_dir);
    }

    /// A throwaway vault holding `files` (relative path, text), indexed.
    fn vault_with(tag: &str, files: &[(&str, &str)]) -> (Index, PathBuf) {
        let dir = std::env::temp_dir().join(format!("hive_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for (rel, text) in files {
            let p = dir.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        let mut idx = Index::new(Some(dir.clone()), Some(dir.join("t.sqlite"))).unwrap();
        idx.refresh(true).unwrap();
        (idx, dir)
    }

    /// A note matching every query word beats one that repeats a single word in its title and body.
    #[test]
    fn test_query_coverage_outranks_single_term_repetition() {
        let filler: Vec<(String, String)> = (0..8)
            .map(|i| {
                (
                    format!("f{i}.md"),
                    format!("# Filler {i}\ngarden shed rake soil"),
                )
            })
            .collect();
        let mut files: Vec<(&str, &str)> = filler
            .iter()
            .map(|(p, t)| (p.as_str(), t.as_str()))
            .collect();
        files.extend([
            ("one.md", "# Kettle\nkettle kettle kettle notes"),
            (
                "all.md",
                "# Brewing\nthe kettle boils water, then the timer rings while the scale weighs \
                     the leaves",
            ),
            ("c.md", "# Other\nthe timer and the scale in the garden"),
            ("d.md", "# More\na timer, a scale, a shed"),
        ]);
        let (mut idx, dir) = vault_with("cover", &files);
        let hits = idx.search("kettle timer scale", "", 5, "").unwrap();
        assert_eq!(hits[0].path, "all.md");
        let _ = fs::remove_dir_all(&dir);
    }

    fn hit(path: &str, score: f64) -> Hit {
        Hit {
            path: path.into(),
            title: String::new(),
            project: String::new(),
            r#type: String::new(),
            status: String::new(),
            updated: String::new(),
            agent: String::new(),
            source: String::new(),
            score,
            snippet: String::new(),
        }
    }

    /// ADR 0012: rescue hits never go above a BM25 hit that covers the query, and scores stay sorted.
    #[test]
    fn test_rescue_merge_keeps_covering_hits_first() {
        let bm25 = vec![hit("weak.md", 9.0), hit("covers.md", 5.0)];
        let cos = vec![hit("near.md", 0.8)];
        let out = rescue_merge(bm25, cos, |p| p == "covers.md");
        let paths: Vec<&str> = out.iter().map(|h| h.path.as_str()).collect();
        assert_eq!(paths[0], "covers.md");
        assert_eq!(paths.len(), 3);
        assert!(out.windows(2).all(|w| w[0].score >= w[1].score));
    }

    fn para_vault(tag: &str) -> (Index, PathBuf) {
        vault_with(
            tag,
            &[
                (
                    "oil.md",
                    "# Engine upkeep\nChange the motor oil and the filter every five thousand miles; \
                     rotate the tyres when you do.",
                ),
                ("bread.md", "# Sourdough\nFeed the starter, knead the dough, bake at high heat."),
                ("tax.md", "# Taxes\nFile the yearly return before April with receipts attached."),
                ("garden.md", "# Garden\nWater tomatoes at dawn and prune the roses in winter."),
            ],
        )
    }

    /// Synthetic paraphrase: the query shares no word with its answer. BM25 alone finds nothing;
    /// with `semantic`, the rescue path finds the answer.
    #[test]
    fn test_paraphrase_query_found_only_by_semantic() {
        let (mut idx, dir) = para_vault("para");
        let hits = idx
            .search("automobile servicing schedule", "", 5, "")
            .unwrap();
        if cfg!(feature = "semantic") {
            assert_eq!(hits[0].path, "oil.md");
            assert!(!hits[0].snippet.is_empty());
        } else {
            assert!(hits.is_empty(), "BM25 shares no word with the answer");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    /// The similarity floor keeps gibberish empty, and a query BM25 covers is answered by BM25 alone.
    #[test]
    fn test_gibberish_is_empty_and_confident_query_is_not_rescued() {
        let (mut idx, dir) = para_vault("gib");
        assert!(idx.search("zzqxv plorbnak", "", 5, "").unwrap().is_empty());
        let hits = idx.search("knead dough starter", "", 5, "").unwrap();
        let paths: Vec<&str> = hits.iter().map(|h| h.path.as_str()).collect();
        assert_eq!(paths, ["bread.md"]);
        let _ = fs::remove_dir_all(&dir);
    }

    /// An MCP client can send limit = u64::MAX; `limit * 4` overflowed and killed the server.
    #[test]
    fn test_search_huge_limit_is_clamped() {
        let temp_dir = std::env::temp_dir().join(format!("hive_limit_{}", std::process::id()));
        let _ = fs::create_dir_all(&temp_dir);
        let mut idx =
            Index::new(Some(temp_dir.clone()), Some(temp_dir.join("test.sqlite"))).unwrap();
        for i in 0..3 {
            fs::write(
                temp_dir.join(format!("n{i}.md")),
                "---\ntype: note\nproject: proj\n---\n# Note\nclamp limit text",
            )
            .unwrap();
        }
        idx.refresh(true).unwrap();

        let hits = idx.search("clamp", "proj", usize::MAX, "project").unwrap();
        assert!(!hits.is_empty() && hits.len() <= MAX_SEARCH_LIMIT);
        let _ = fs::remove_dir_all(&temp_dir);
    }
}
