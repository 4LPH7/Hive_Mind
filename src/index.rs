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
/// Hits always kept before the ratio cut, so one dominant hub note cannot hide the rest of the top k.
pub const AUTOCUT_MIN_KEEP: usize = 5;
pub const REFRESH_EVERY_S: f64 = 2.0;
/// A refresh waits this many times the last vault walk (if that exceeds REFRESH_EVERY_S): listing a 20k-note
/// vault takes ~3 s on Windows, and walking it before every search made each one cost that much.
pub const REFRESH_WALK_FACTOR: f64 = 10.0;
/// Upper bound on search hits; caller limits above this are clamped (MCP sends untrusted integers).
pub const MAX_SEARCH_LIMIT: usize = 100;
/// BM25 rows fetched before re-ranking, at least; the coverage boost can only lift notes in this pool.
const MIN_FETCH: usize = 50;
/// Score multiplier per unit of query coverage: a note matching every query word gets 1 + this.
/// Tuned on the dev set and fixture only (0.25..1.0 neutral there, 2.0 hurt the fixture).
pub const COVERAGE_WEIGHT: f64 = 1.0;

pub fn type_prior(t: &str) -> f64 {
    TYPE_PRIOR
        .iter()
        .find(|(k, _)| *k == t)
        .map_or(1.0, |(_, v)| *v)
}

pub fn status_prior(s: &str) -> f64 {
    STATUS_PRIOR
        .iter()
        .find(|(k, _)| *k == s)
        .map_or(1.0, |(_, v)| *v)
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
    /// A refresh that failed after a long wait (another process holds the lock): when it ended, and its error.
    failed_refresh: Option<(Instant, String)>,
    /// Seconds the last vault walk took; refresh waits REFRESH_WALK_FACTOR times this (at least
    /// REFRESH_EVERY_S) before walking again.
    walk_cost_s: f64,
    /// Path asked for; None for in-memory indexes (nothing to heal).
    requested: Option<PathBuf>,
    /// Path actually opened (the `.recovered` sibling while a corrupt file is still locked).
    pub db_path: Option<PathBuf>,
    /// Notes the last vault walk could not read as text.
    pub unreadable: Vec<String>,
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

#[path = "index_db.rs"]
mod db;
#[cfg(test)]
use db::healthy;
use db::is_corruption;
pub use db::open_db;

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
            failed_refresh: None,
            walk_cost_s: 0.0,
            requested: Some(db),
            db_path: Some(used),
            unreadable: Vec::new(),
        })
    }

    /// A long-running process hit corruption: reopen through open_db once.
    fn recover(&mut self) -> Result<(), String> {
        let Some(req) = self.requested.clone() else {
            return Err("in-memory index cannot be recovered".into());
        };
        // SQLite has just found damage, so the stamp of the last check is wrong
        let _ = fs::remove_file(format!("{}.checked", req.display()));
        let (conn, used) = open_db(&req)?;
        Self::init_schema(&conn)?;
        self.conn = conn;
        self.db_path = Some(used);
        self.look_again();
        Ok(())
    }

    fn init_schema(conn: &Connection) -> Result<(), String> {
        db::init_schema(conn, SCHEMA)?;
        db::ensure_chunk_marks(conn)?;
        db::ensure_chunker(conn, crate::chunk::CHUNKER_VERSION)
    }

    #[cfg(test)]
    pub fn in_memory() -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        conn.execute_batch(&format!(
            "PRAGMA user_version=4; {SCHEMA} {}",
            db::CHUNK_MARKS
        ))
        .map_err(|e| e.to_string())?;

        Ok(Self {
            vault: PathBuf::from("."),
            conn,
            last_refresh: None,
            failed_refresh: None,
            walk_cost_s: 0.0,
            requested: None,
            db_path: None,
            unreadable: Vec::new(),
        })
    }

    /// Every `.md` note under the vault with its metadata.
    pub fn walk(&self) -> Vec<(PathBuf, fs::Metadata)> {
        let mut files = crate::vault_files::walk(&self.vault).files;
        files.retain(|(p, _)| p.extension().is_some_and(|ext| ext == "md"));
        files
    }

    fn refresh_now(&mut self, force: bool) -> Result<usize, String> {
        let now = Instant::now();
        if !force {
            if let Some(last) = self.last_refresh {
                let wait = REFRESH_EVERY_S.max(REFRESH_WALK_FACTOR * self.walk_cost_s);
                if now.duration_since(last).as_secs_f64() < wait {
                    return Ok(0);
                }
            }
        }

        let known = db::known_notes(&self.conn)?;
        // F5: a long note counts as indexed only with this chunker's mark for its sha (2.10 rewrites it whole)
        let marks = db::chunk_marks(&self.conn)?;

        let (mut seen, mut unreadable) = (HashSet::new(), Vec::new());
        let mut changed = 0usize;
        let files = self.walk();
        self.walk_cost_s = now.elapsed().as_secs_f64();
        // Notes whose text changed, with the text read once and its hash: their FTS rows are dropped in one
        // statement below. Reading happens before the write lock, so other hive processes are not held up
        // by a cold walk; the stored hash is always the hash of the text indexed.
        // ponytail: a cold build holds the whole vault's text in memory (~60 MB at 20k notes); stream if it hurts.
        let mut todo: Vec<(String, String, f64, i64, String)> = Vec::new();
        // Same text, new mtime or size: only the row's stat columns change.
        let mut touched: Vec<(String, f64, i64)> = Vec::new();

        for (full_path, m) in files {
            let rel = match full_path.strip_prefix(&self.vault) {
                Ok(r) => r.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };
            seen.insert(rel.clone());

            let (mtime, size) = db::stat_key(&m);

            if !force {
                if let Some((k_mtime, k_size, k_hash)) = known.get(&rel) {
                    let same = (k_mtime - mtime).abs() < 1e-4 && *k_size == size;
                    if same && db::chunked(&marks, &rel, k_hash, mtime, size) {
                        continue;
                    }
                }
            }

            let text = match fs::read_to_string(&full_path) {
                Ok(t) => t,
                Err(_) => {
                    unreadable.push(rel);
                    continue;
                }
            };

            let hash = sha256(text.as_bytes());

            if let Some((_, _, k_hash)) = known.get(&rel) {
                if k_hash == &hash && db::chunked(&marks, &rel, &hash, mtime, size) {
                    touched.push((rel, mtime, size));
                    continue;
                }
            }
            todo.push((rel, text, mtime, size, hash));
        }

        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        // Under the lock, drop snapshots of files that changed since they were read (`db::unchanged`), before
        // the bulk delete below, so a stale snapshot never replaces rows another process indexed newer.
        todo.retain(|t| db::unchanged(&self.vault, &t.0, t.2, t.3));
        touched.retain(|t| db::unchanged(&self.vault, &t.0, t.1, t.2));
        for (rel, mtime, size) in &touched {
            tx.execute(
                "UPDATE notes SET mtime = ?, size = ? WHERE path = ?",
                params![mtime, size, rel],
            )
            .map_err(|e| e.to_string())?;
        }

        // `path` is UNINDEXED in notes_fts, so every `DELETE ... WHERE path = ?` scans the whole FTS table: one
        // statement per note made a cold build O(n^2) (20k notes took minutes). One bulk delete scans it once.
        // A note the walk did not list is gone. No `exists()` second look: it ignores case on NTFS/APFS, so a
        // case-only rename kept a ghost row for good; a note missed mid-replace comes back on the next refresh.
        let vanished: Vec<&String> = known.keys().filter(|r| !seen.contains(*r)).collect();
        let stale: Vec<&String> = todo
            .iter()
            .map(|t| &t.0)
            .chain(vanished.iter().copied())
            .collect();
        if !stale.is_empty() {
            let list = serde_json::to_string(&stale).map_err(|e| e.to_string())?;
            tx.execute(
                "DELETE FROM notes_fts WHERE path IN (SELECT value FROM json_each(?1))",
                params![list],
            )
            .map_err(|e| e.to_string())?;
        }
        for rel in &vanished {
            tx.execute("DELETE FROM notes WHERE path=?", params![rel])
                .map_err(|e| e.to_string())?;
            changed += 1;
        }
        db::forget_marks(&tx, &vanished)?;

        for (rel, text, mtime, size, hash) in todo {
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

            let project = crate::note::project_of(&rel, meta.get("project"));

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

            for c in crate::chunk::chunks(&body) {
                let mut grams = crate::tokens::grams(&format!("{title} {} {}", c.heading, c.text));
                // once each: the ranking counts all of a row's words as its length
                grams.sort_unstable();
                grams.dedup();
                let chunk_meta = format!("{meta_text} {} {}", c.heading, grams.join(" "));
                tx.execute(
                    "INSERT INTO notes_fts VALUES(?,?,?,?)",
                    params![&rel, &title, chunk_meta.trim_end(), &c.text],
                )
                .map_err(|e| e.to_string())?;
            }
            db::mark_chunked(&tx, &rel, &hash, mtime, size)?;

            changed += 1;
        }

        tx.commit().map_err(|e| e.to_string())?;
        #[cfg(feature = "semantic")]
        self.embed_missing()?;
        (self.last_refresh, self.unreadable) = (Some(now), unreadable);
        Ok(changed)
    }

    /// The next `refresh` walks the vault, however short ago the last one did.
    pub fn look_again(&mut self) {
        self.last_refresh = None;
        self.failed_refresh = None;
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
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(e)?;
        // Every refresh, not only when notes changed: a DB shared with a build without `semantic` can lose notes
        // that build never pruned vectors for.
        tx.execute(
            "DELETE FROM note_vecs WHERE path NOT IN (SELECT path FROM notes)",
            [],
        )
        .map_err(e)?;
        if !missing.is_empty() {
            // One pass over the FTS table (its path column has no index).
            let todo: Vec<(String, String, String)> = {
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
                let mut by_path: HashMap<String, (String, String)> = HashMap::new();
                for (path, title, body) in rows.flatten().filter(|r| missing.contains_key(&r.0)) {
                    // a chunked note has several rows: embed them rejoined
                    let note = by_path.entry(path).or_insert((title, String::new()));
                    note.1.push_str(&body);
                }
                by_path.into_iter().map(|(p, (t, b))| (p, t, b)).collect()
            };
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
        let project = crate::common::slugify(project); // as the index stores it
        match self.search_inner(query, &project, limit, scope) {
            Err(e) if is_corruption(&e) && self.recover().is_ok() => {
                self.search_inner(query, &project, limit, scope)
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
        let rules = crate::policy::load_rules(&self.vault)?;
        let refreshed = self.refresh(false);

        static TERMS: std::sync::LazyLock<Regex> =
            std::sync::LazyLock::new(|| Regex::new(r"\w+").unwrap());
        let mut terms: Vec<&str> = TERMS.find_iter(query).map(|m| m.as_str()).collect();
        let grams: HashSet<String> = crate::tokens::grams(query).into_iter().collect();
        let looked_up = db::rarest(&self.conn, &grams)?;
        terms.extend(looked_up.iter().map(String::as_str));
        if terms.is_empty() {
            return Ok(Vec::new());
        }

        let match_expr = terms
            .iter()
            .map(|t| format!("\"{}\"", t))
            .collect::<Vec<_>>()
            .join(" OR ");

        let by_rowid = self.coverage(&terms)?;
        let fetch_limit = (limit * 4).max(MIN_FETCH);
        // Same filter for both lists: own project plus global notes when scope is "project".
        let project_filter = if scope == "project" && !project.is_empty() {
            project
        } else {
            ""
        };
        let mut cands: Vec<Cand> = Vec::new();
        // FTS rowid of each candidate: coverage is keyed by it, and snippets are fetched by it for the hits
        // that survive (computing snippet() for every matching row cost more than the ranking on big vaults).
        let mut rowids: HashMap<String, i64> = HashMap::new();
        {
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT f.path, n.title, n.project, n.type, n.status, n.updated, n.agent, n.source,
                        -bm25(notes_fts, 0.0, 5.0, 2.0, 1.0) AS s, f.rowid
                 FROM notes_fts f JOIN notes n ON n.path = f.path
                 WHERE notes_fts MATCH ?1 AND (?2 = '' OR n.project IN (?2, '', 'global'))
                 ORDER BY s DESC LIMIT ?3",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(
                    params![match_expr, project_filter, fetch_limit as i64],
                    |row| {
                        let cand = Cand {
                            path: row.get(0)?,
                            title: row.get(1)?,
                            project: row.get(2)?,
                            ntype: row.get(3)?,
                            status: row.get(4)?,
                            updated: row.get(5)?,
                            agent: row.get(6)?,
                            source: row.get(7)?,
                            score: row.get(8)?,
                            snippet: String::new(),
                        };
                        Ok((cand, row.get::<_, i64>(9)?))
                    },
                )
                .map_err(|e| e.to_string())?;
            // rows come best-first; a long note has one row per chunk, so keep its best chunk only
            for (c, rowid) in rows.flatten() {
                if !rowids.contains_key(&c.path) {
                    rowids.insert(c.path.clone(), rowid);
                    cands.push(c);
                }
            }
        }
        let coverage: HashMap<String, f64> = rowids
            .iter()
            .map(|(p, r)| (p.clone(), by_rowid.get(r).copied().unwrap_or(0.0)))
            .collect();
        let cov_boost =
            |path: &str| 1.0 + COVERAGE_WEIGHT * coverage.get(path).copied().unwrap_or(0.0);

        let mut hits = Vec::new();
        for c in cands {
            let mut score =
                c.score * type_prior(&c.ntype) * status_prior(&c.status) * cov_boost(&c.path);
            if !project.is_empty() && c.project == project {
                score *= PROJECT_BOOST;
            }
            hits.push(c.into_hit(score));
        }

        // GOV-02: quarantined notes and playbooks never surface (before autocut, like hive.py)
        let visible = |h: &Hit| {
            rules.is_empty()
                || !(crate::policy::note_hidden(&rules, &h.path, &h.source, &h.agent, &h.updated)
                    || crate::policy::playbook_hidden(&self.vault, &rules, &h.path))
        };
        hits.retain(&visible);

        hits.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let keep = autocut_len(&hits.iter().map(|h| h.score).collect::<Vec<_>>());
        hits.truncate(keep);

        // ADR 0012: the model is consulted only when BM25 is weak (no hit, or the best hit covers too little of
        // the query); confident keyword queries never load it. It knows English: for another script it returns noise.
        #[cfg(feature = "semantic")]
        if grams.is_empty() {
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
        let mut stmt = self
            .conn
            .prepare(
                "SELECT snippet(notes_fts, 3, '[', ']', '...', 18) FROM notes_fts
                 WHERE notes_fts MATCH ?1 AND rowid = ?2",
            )
            .map_err(|e| e.to_string())?;
        // SQLite's snippet looks for words, and a piece is none
        let mut body = self
            .conn
            .prepare("SELECT body FROM notes_fts WHERE rowid = ?1")
            .map_err(|e| e.to_string())?;
        for h in hits.iter_mut().filter(|h| h.snippet.is_empty()) {
            if let Some(rowid) = rowids.get(&h.path) {
                let part = (!grams.is_empty())
                    .then(|| body.query_row(params![rowid], |r| r.get::<_, String>(0)))
                    .and_then(|text| crate::tokens::best_part(&text.ok()?, &grams));
                let s = part.map(|(_, text)| text).unwrap_or_else(|| {
                    stmt.query_row(params![match_expr, rowid], |r| r.get(0))
                        .unwrap_or_default()
                });
                h.snippet = s.split_whitespace().collect::<Vec<_>>().join(" ");
            }
        }
        db::up_to_date(hits, refreshed)
    }

    /// Fraction of the distinct query words (stopwords dropped unless that leaves none) each note matches, by
    /// FTS rowid. One MATCH per word over the whole table, so every note gets its value.
    fn coverage(&self, terms: &[&str]) -> Result<HashMap<i64, f64>, String> {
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
        // rowids only: reading the UNINDEXED path of every matching row cost ~25x more on a 20k-note vault
        let mut stmt = self
            .conn
            .prepare("SELECT rowid FROM notes_fts WHERE notes_fts MATCH ?")
            .map_err(|e| e.to_string())?;
        let mut counts: HashMap<i64, usize> = HashMap::new();
        for w in &words {
            let rows = stmt
                .query_map(params![format!("\"{w}\"")], |row| row.get::<_, i64>(0))
                .map_err(|e| e.to_string())?;
            for p in rows.flatten() {
                *counts.entry(p).or_default() += 1;
            }
        }
        let n = words.len() as f64;
        Ok(counts.into_iter().map(|(p, c)| (p, c as f64 / n)).collect())
    }

    /// The text of a note, None when the vault has no such note (a path that leads out of it included). An error when
    /// it cannot be read or a quarantine rule hides it.
    pub fn note(&self, rel: &str) -> Result<Option<String>, String> {
        let full = self.vault.join(rel);
        if let (Ok(note), Ok(vault)) = (full.canonicalize(), self.vault.canonicalize()) {
            if !is_relative_to(&note, &vault) {
                return Ok(None);
            }
        }
        let Some(text) = crate::vault_files::read_optional(&full)? else {
            return Ok(None);
        };
        let rules = crate::policy::load_rules(&self.vault)?;
        let (meta, _, _) = parse_note(&text);
        let of = |key: &str| meta.get(key).map_or("", String::as_str);
        let (source, agent, updated) = (of("source"), of("agent"), of("updated"));
        match crate::policy::hiding_rule(&rules, rel, source, agent, updated) {
            Some(r) => Err(format!("{rel} is hidden by quarantine rule {}", r.id)),
            None => Ok(Some(text)),
        }
    }

    pub fn by_project(
        &mut self,
        project: &str,
        ntype: &str,
    ) -> Result<Vec<(String, String, String, String)>, String> {
        let rules = crate::policy::load_rules(&self.vault)?;
        let refreshed = self.refresh(false);
        let mut stmt = self
            .conn
            .prepare(
                "SELECT path, title, status, updated, source, agent FROM notes
                 WHERE project=? AND type=? ORDER BY path",
            )
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![project, ntype], |row| {
                let note = (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
                Ok((note, row.get::<_, String>(4)?, row.get::<_, String>(5)?))
            })
            .map_err(|e| e.to_string())?;
        let mut notes: Vec<((String, String, String, String), _, _)> = rows.flatten().collect();
        notes.retain(|((path, _, _, updated), source, agent)| {
            !crate::policy::note_hidden(&rules, path, source, agent, updated)
        });
        db::up_to_date(notes.into_iter().map(|n| n.0).collect(), refreshed)
    }
}

/// How many score-sorted hits survive autocut: the first `AUTOCUT_MIN_KEEP`, then those within `AUTOCUT_RATIO` of the best.
fn autocut_len(scores: &[f64]) -> usize {
    let Some(&top) = scores.first() else { return 0 };
    let floor = AUTOCUT_RATIO * top;
    scores
        .iter()
        .enumerate()
        .take_while(|&(i, &s)| i < AUTOCUT_MIN_KEEP || s >= floor)
        .count()
}

#[cfg(test)]
#[path = "index_tests.rs"]
mod tests;
