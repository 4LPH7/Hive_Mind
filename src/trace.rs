//! Stigmergic trace layer (v2.6.0, TRACE-01/02). Agents leave short, decaying signals in the disposable
//! `hive.sqlite` instead of messaging each other: strength halves every `half_life_h` hours, faint traces
//! are hidden, old ones purged. Canonical Markdown is never touched. A trace someone left by hand is in the ledger
//! too (`keep`), so a new index gets it back.

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use std::io::Write;
use std::path::Path;

/// Kinds and half-lives in hours. `ACTIVE_LEASE` waits for evidence of concurrent edits (TRACE-06).
pub const KINDS: [(&str, f64); 3] = [("DEAD_END", 24.0), ("RECENT_FIX", 48.0), ("HOT_FILE", 12.0)];
pub const MIN_STRENGTH: f64 = 0.15;
pub const MAX_STRENGTH: f64 = 3.0;
pub const MAX_SUMMARY_CHARS: usize = 200;
pub const PURGE_AFTER_SECS: i64 = 7 * 24 * 3600;

#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    pub id: i64,
    pub project: String,
    pub kind: String,
    pub target: String,
    pub summary: String,
    pub agent: String,
    pub session_id: String,
    pub w0: f64,
    pub created_at: i64,
    pub half_life_h: f64,
}

pub fn half_life(kind: &str) -> Option<f64> {
    KINDS.iter().find(|(k, _)| *k == kind).map(|(_, h)| *h)
}

/// w(t) = w0 * 2^(-dt / h), dt in hours; never negative time.
pub fn strength(w0: f64, created_at: i64, now: i64, half_life_h: f64) -> f64 {
    let dt_h = (now - created_at).max(0) as f64 / 3600.0;
    w0 * 2f64.powf(-dt_h / half_life_h)
}

pub fn ensure_table(conn: &Connection) -> Result<(), String> {
    let known: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE name = 'traces')",
            [],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    // Legacy trace_sessions lacked the finding, agent and time. It cannot prove agreement.
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS traces(id INTEGER PRIMARY KEY AUTOINCREMENT, project TEXT NOT NULL,
            kind TEXT NOT NULL, target TEXT NOT NULL, summary TEXT NOT NULL, agent TEXT NOT NULL,
            session_id TEXT NOT NULL, w0 REAL NOT NULL, created_at INTEGER NOT NULL, half_life_h REAL NOT NULL);
         CREATE INDEX IF NOT EXISTS traces_project ON traces(project, kind, target);
         CREATE TABLE IF NOT EXISTS trace_evidence(trace_id INTEGER NOT NULL, session_id TEXT NOT NULL,
            agent TEXT NOT NULL, created_at INTEGER NOT NULL, summary TEXT NOT NULL,
            PRIMARY KEY(trace_id, session_id));",
    )
    .map_err(|e| e.to_string())?;
    // only the index that the ledger belongs to: any other file (a test's, a copy) starts empty
    let cfg = crate::common::active_config();
    let real = |p: &Path| p.canonicalize().ok();
    let own = conn.path().and_then(|p| real(Path::new(p)));
    if !known && own.is_some() && own == real(&cfg.db) {
        restore(conn, &cfg.ledger, chrono::Utc::now().timestamp());
    }
    Ok(())
}

/// The ledger event of a kept trace.
const KEPT: &str = "trace";

/// Writes a trace to the ledger, from where `restore` brings it back when the index is gone.
pub fn keep(ledger: &Path, project: &str, kind: &str, target: &str, summary: &str) -> bool {
    let what = [kind.to_string(), target.to_string()];
    crate::ledger::record(ledger, KEPT, project, summary, &what, &[], 0.0, None, None)
}

/// Adds the traces the ledger kept that are not too old, each at its own time and for its own session.
fn restore(conn: &Connection, ledger: &Path, now: i64) {
    let since = chrono::DateTime::from_timestamp(now - PURGE_AFTER_SECS, 0).unwrap_or_default();
    let recent =
        crate::exposure::tail_since(ledger, &since.format("%Y-%m-%dT%H:%M:%S").to_string());
    for line in String::from_utf8_lossy(&recent.unwrap_or_default()).lines() {
        let Ok(e) = serde_json::from_str::<crate::ledger::LedgerEntry>(line) else {
            continue;
        };
        let (KEPT, [kind, target], Some(at)) = (
            e.event.as_str(),
            e.hits.as_slice(),
            crate::ledger::row_unix_ts(&e),
        ) else {
            continue;
        };
        if at < now - PURGE_AFTER_SECS {
            continue;
        }
        let (by, of) = (&e.agent, &e.session_id);
        if let Err(e) = add(conn, &e.project, kind, target, &e.query, by, of, at) {
            eprintln!("hive: a trace could not be brought back from the ledger: {e}");
        }
    }
}

/// A session can reinforce a finding once. HOT_FILE tracks activity on the target itself.
#[allow(clippy::too_many_arguments)]
pub fn add(
    conn: &Connection,
    project: &str,
    kind: &str,
    target: &str,
    summary: &str,
    agent: &str,
    session_id: &str,
    now: i64,
) -> Result<i64, String> {
    let h = half_life(kind).ok_or_else(|| {
        let known: Vec<&str> = KINDS.iter().map(|(k, _)| *k).collect();
        format!("unknown trace kind {kind:?}; use one of {known:?}")
    })?;
    let summary = summary.split_whitespace().collect::<Vec<_>>().join(" ");
    if project.trim().is_empty() || target.trim().is_empty() || summary.is_empty() {
        return Err("project, target and summary are required".into());
    }
    if summary.chars().count() > MAX_SUMMARY_CHARS {
        return Err(format!("summary over {MAX_SUMMARY_CHARS} characters"));
    }
    if crate::secrets::is_secret(&summary) || crate::secrets::is_secret(target) {
        return Err("trace looks like it contains a secret; not stored".into());
    }
    ensure_table(conn)?;
    // Serialize the read/modify/write across agents, including the first report for a target.
    let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let existing: Option<(i64, String, f64, i64, f64)> = tx
        .query_row(
            "SELECT id, session_id, w0, created_at, half_life_h FROM traces
             WHERE project=?1 AND kind=?2 AND target=?3 AND (kind='HOT_FILE' OR summary=?4)
             AND created_at >= ?5 ORDER BY created_at DESC, id DESC LIMIT 1",
            params![project, kind, target, summary, now - PURGE_AFTER_SECS],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    let record = |id: i64| -> Result<bool, String> {
        if crate::ledger::is_anonymous(session_id) {
            return Ok(false);
        }
        tx.execute(
            "INSERT INTO trace_evidence VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(trace_id, session_id) DO NOTHING",
            params![id, session_id, agent, now, summary],
        )
        .map(|n| n == 1)
        .map_err(|e| e.to_string())
    };
    let id = if let Some((id, sess, w0, created, hl)) = existing {
        if record(id)? && sess != session_id {
            let w = if crate::ledger::is_anonymous(&sess) {
                1.0
            } else {
                (strength(w0, created, now, hl) + 1.0).min(MAX_STRENGTH)
            };
            tx.execute(
                "UPDATE traces SET w0=?1, created_at=?2, summary=?3, agent=?4, session_id=?5 WHERE id=?6",
                params![w, now, summary, agent, session_id, id],
            )
            .map_err(|e| e.to_string())?;
        }
        id
    } else {
        tx.execute(
            "INSERT INTO traces(project, kind, target, summary, agent, session_id, w0, created_at, half_life_h)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1.0, ?7, ?8)",
            params![project, kind, target, summary, agent, session_id, now, h],
        )
        .map_err(|e| e.to_string())?;
        let id = tx.last_insert_rowid();
        record(id)?;
        id
    };
    tx.commit().map_err(|e| e.to_string())?;
    Ok(id)
}

/// GOV-04: kinds that become playbook ADD proposals once >= PROPOSE_SESSIONS distinct sessions left them.
pub const PROPOSE_SECTIONS: [(&str, &str); 2] =
    [("DEAD_END", "pitfalls"), ("RECENT_FIX", "strategies")];
pub const PROPOSE_SESSIONS: usize = 2;

/// GOV-04: one inbox/ playbook ADD proposal per active DEAD_END / RECENT_FIX trace left by >= 2 distinct
/// identifiable sessions (never applied; quarantined traces skipped). The file name is stable per
/// (project, kind, target, summary), so reruns never duplicate. Returns the paths written.
pub fn propose(
    vault: &std::path::Path,
    conn: &Connection,
    project: &str,
    now: i64,
) -> Result<Vec<std::path::PathBuf>, String> {
    let rules = crate::policy::load_rules(vault)?;
    let mut written = Vec::new();
    let items = visible_traces(&rules, active(conn, project, now)?);
    let mut stmt = conn
        .prepare(
            "SELECT session_id, agent, created_at FROM trace_evidence
                  WHERE trace_id=?1 AND summary=?2 AND created_at>=?3 ORDER BY session_id",
        )
        .map_err(|e| e.to_string())?;
    for (t, w) in items {
        let Some(section) = PROPOSE_SECTIONS
            .iter()
            .find(|(k, _)| *k == t.kind)
            .map(|(_, s)| *s)
        else {
            continue;
        };
        let witnesses = stmt
            .query_map(params![t.id, t.summary, now - PURGE_AFTER_SECS], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut sessions = Vec::new();
        let mut author = None;
        for witness in witnesses {
            let (session, agent, at) = witness.map_err(|e| e.to_string())?;
            if !crate::policy::is_quarantined(&rules, &session, &agent, at) {
                if crate::lint::ALLOWED_AGENT.contains(&agent.as_str())
                    && (author.is_none() || session == t.session_id)
                {
                    author = Some(agent);
                }
                sessions.push(session);
            }
        }
        if sessions.len() < PROPOSE_SESSIONS {
            continue;
        }
        let Some(author) = author else {
            eprintln!(
                "hive: trace {} has no known author for its proposal. Set HIVE_AGENT.",
                t.id
            );
            continue;
        };
        let key = crate::common::sha256(
            serde_json::json!([project, t.kind, t.target, t.summary])
                .to_string()
                .as_bytes(),
        );
        let proposal_path = |key: &str| {
            vault.join("inbox").join(format!(
                "trace-{}-{}.md",
                crate::common::slugify(project),
                &key[..8]
            ))
        };
        let path = proposal_path(&key);
        let today = chrono::DateTime::from_timestamp(now, 0)
            .unwrap_or_default()
            .format("%Y-%m-%d")
            .to_string();
        let lesson = format!("{}: {}", t.target, t.summary);
        let delta = serde_json::json!({"operations": [{"type": "ADD", "section": section, "content": lesson}]}).to_string();
        // Pre-upgrade proposals shared one filename per target. Only skip identical findings.
        let old_key =
            crate::common::sha256(format!("{project}|{}|{}", t.kind, t.target).as_bytes());
        if std::fs::read_to_string(proposal_path(&old_key))
            .is_ok_and(|old| old.lines().any(|l| l == delta))
        {
            continue;
        }
        let text = [
            "---".to_string(),
            "type: note".into(),
            format!("project: {project}"),
            format!("agent: {author}"),
            "status: active".into(),
            format!("updated: {today}"),
            format!("source: hive traces (trace {}, sessions {})", t.id, sessions.join(", ")),
            "---".into(),
            format!("# Playbook ADD proposal: {} {}", t.kind, t.target),
            String::new(),
            format!(
                "> {} independent sessions left this {} trace (strength {w:.2}). Nothing was",
                sessions.len(),
                t.kind
            ),
            format!(
                "> applied. Verify the finding, add the relevant commit SHA as `failure_ref` on the ADD, then run `hive ace apply {project} <file>`. A new scout needs its own quorum."
            ),
            String::new(),
            "```json".into(),
            delta,
            "```".into(),
            String::new(),
        ]
        .join("\n");
        std::fs::create_dir_all(vault.join("inbox")).map_err(|e| e.to_string())?;
        match std::fs::File::create_new(&path) {
            Ok(mut file) => file.write_all(text.as_bytes()).map_err(|e| e.to_string())?,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
        written.push(path);
    }
    Ok(written)
}

/// Traces still above `MIN_STRENGTH`, strongest first, after purging anything older than 7 days.
pub fn active(conn: &Connection, project: &str, now: i64) -> Result<Vec<(Trace, f64)>, String> {
    ensure_table(conn)?;
    let cutoff = now - PURGE_AFTER_SECS;
    let stale: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM traces WHERE created_at < ?1)",
            params![cutoff],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if stale {
        // write + fsync only when something is stale: reads stay read-only (Phase 7 gate < 10 ms)
        conn.execute("DELETE FROM traces WHERE created_at < ?1", params![cutoff])
            .map_err(|e| e.to_string())?;
        conn.execute(
            "DELETE FROM trace_evidence WHERE trace_id NOT IN (SELECT id FROM traces)",
            [],
        )
        .map_err(|e| e.to_string())?;
    }
    let mut stmt = conn
        .prepare(
            "SELECT id, project, kind, target, summary, agent, session_id, w0, created_at, half_life_h
             FROM traces WHERE project=?1",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![project], |r| {
            Ok(Trace {
                id: r.get(0)?,
                project: r.get(1)?,
                kind: r.get(2)?,
                target: r.get(3)?,
                summary: r.get(4)?,
                agent: r.get(5)?,
                session_id: r.get(6)?,
                w0: r.get(7)?,
                created_at: r.get(8)?,
                half_life_h: r.get(9)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out: Vec<(Trace, f64)> = rows
        .filter_map(Result::ok)
        .map(|t| {
            let w = strength(t.w0, t.created_at, now, t.half_life_h);
            (t, w)
        })
        .filter(|(_, w)| *w >= MIN_STRENGTH)
        .collect();
    out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    Ok(out)
}

pub const CONTEXT_MAX_TRACES: usize = 5;

pub(crate) fn words(s: &str) -> std::collections::HashSet<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() >= 3)
        .map(str::to_string)
        .collect()
}

/// TRACE-04: `hive_context` section. With a task, keep traces whose target/summary share a word with it.
pub fn context_section(items: &[(Trace, f64)], task: &str) -> String {
    let want = words(task);
    let lines: Vec<String> = items
        .iter()
        .filter(|(t, _)| {
            want.is_empty() || !words(&format!("{} {}", t.target, t.summary)).is_disjoint(&want)
        })
        .take(CONTEXT_MAX_TRACES)
        .map(|(t, w)| {
            format!(
                "- {} {} ({}, w={:.2}): {}",
                t.kind, t.target, t.agent, w, t.summary
            )
        })
        .collect();
    if lines.is_empty() {
        return String::new();
    }
    format!(
        "## live traces (decaying signals from other agents)\n{}",
        lines.join("\n")
    )
}

/// Drop quarantined traces from active() output.
pub fn visible_traces(
    rules: &[crate::policy::Rule],

    items: Vec<(Trace, f64)>,
) -> Vec<(Trace, f64)> {
    items
        .into_iter()
        .filter(|(t, _)| {
            !crate::policy::is_quarantined(rules, &t.session_id, &t.agent, t.created_at)
        })
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;

    const H: i64 = 3600;

    fn db() -> Connection {
        Connection::open_in_memory().unwrap()
    }

    #[test]
    fn test_strength_halves_per_half_life() {
        assert!((strength(1.0, 0, 24 * H, 24.0) - 0.5).abs() < 1e-9);
        assert!((strength(1.0, 0, 48 * H, 24.0) - 0.25).abs() < 1e-9);
        assert_eq!(strength(1.0, 100, 0, 24.0), 1.0); // clock skew never inflates
    }

    #[test]
    fn test_dead_end_visible_then_evaporates_then_purged() {
        let c = db();
        add(
            &c,
            "demo",
            "DEAD_END",
            "src/a.rs",
            "patching tokenizer breaks static link",
            "claude",
            "s1",
            0,
        )
        .unwrap();
        assert_eq!(active(&c, "demo", 24 * H).unwrap().len(), 1); // 0.5
        assert!(active(&c, "demo", 72 * H).unwrap().is_empty()); // 0.125 < 0.15
        assert!(active(&c, "other", 0).unwrap().is_empty()); // project isolation
        active(&c, "demo", 8 * 24 * H).unwrap();
        let n: i64 = c
            .query_row("SELECT COUNT(*) FROM traces", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn test_two_sessions_propose_once_and_hot_file_never() {
        let c = db();
        let vault = std::env::temp_dir().join(format!("hive-propose-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&vault);
        add(
            &c,
            "demo",
            "DEAD_END",
            "src/a.rs",
            "patching breaks link",
            "claude",
            "s1",
            0,
        )
        .unwrap();
        assert!(propose(&vault, &c, "demo", 0).unwrap().is_empty());
        add(
            &c,
            "demo",
            "DEAD_END",
            "src/a.rs",
            "patching breaks link",
            "codex",
            "s2",
            H,
        )
        .unwrap();
        add(&c, "demo", "HOT_FILE", "src/d.rs", "x", "claude", "s1", H).unwrap();
        add(&c, "demo", "HOT_FILE", "src/d.rs", "x", "codex", "s2", H).unwrap();
        let written = propose(&vault, &c, "demo", H).unwrap();
        assert_eq!(written.len(), 1);
        let text = std::fs::read_to_string(&written[0]).unwrap();
        assert!(
            text.contains(r#""section":"pitfalls""#) && text.contains("sessions s1, s2"),
            "{text}"
        );
        assert!(
            propose(&vault, &c, "demo", H).unwrap().is_empty(),
            "never duplicated"
        );
        let old_key = crate::common::sha256(b"demo|DEAD_END|src/a.rs");
        let old_path = vault
            .join("inbox")
            .join(format!("trace-demo-{}.md", &old_key[..8]));
        std::fs::rename(&written[0], old_path).unwrap();
        assert!(propose(&vault, &c, "demo", H).unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&vault);
    }

    #[test]
    fn findings_require_independent_agreement_on_the_same_summary() {
        let c = db();
        let vault = std::env::temp_dir().join(format!("hive-evidence-{}", std::process::id()));
        let report = |session, agent, summary, at| {
            add(
                &c,
                "demo",
                "RECENT_FIX",
                "parser.rs",
                summary,
                agent,
                session,
                at,
            )
            .unwrap()
        };
        let first = report("s1", "codex", "normalize tabs", 0);
        let second = report("s2", "claude", "preserve tabs", H);
        assert_ne!(first, second);
        assert!(propose(&vault, &c, "demo", H).unwrap().is_empty());
        assert_eq!(first, report("s2", "claude", " normalize  tabs ", 2 * H));
        let before = active(&c, "demo", 3 * H).unwrap();
        assert_eq!(first, report("s1", "codex", "normalize tabs", 3 * H));
        assert_eq!(before, active(&c, "demo", 3 * H).unwrap());
        report("s3", "claude", "preserve tabs", 3 * H);
        crate::policy::save(
            &vault,
            &[crate::policy::Rule {
                id: "q".into(),
                session: "s1".into(),
                agent: "codex".into(),
                since: 0,
                reason: String::new(),
                created: 0,
            }],
        )
        .unwrap();
        let proposals = propose(&vault, &c, "demo", 3 * H).unwrap();
        assert_eq!(proposals.len(), 1);
        assert!(std::fs::read_to_string(&proposals[0])
            .unwrap()
            .contains("preserve tabs"));
        crate::policy::save(&vault, &[]).unwrap();
        let remaining = propose(&vault, &c, "demo", 3 * H).unwrap();
        assert_eq!(remaining.len(), 1);
        assert!(std::fs::read_to_string(&remaining[0])
            .unwrap()
            .contains("normalize tabs"));
        let _ = std::fs::remove_dir_all(vault);
    }

    #[test]
    fn test_anonymous_process_sessions_never_reinforce() {
        let c = db();
        add(
            &c, "demo", "HOT_FILE", "src/b.rs", "x", "claude", "proc-1-a", 0,
        )
        .unwrap();
        add(
            &c, "demo", "HOT_FILE", "src/b.rs", "x", "claude", "proc-2-b", 0,
        )
        .unwrap();
        add(
            &c, "demo", "HOT_FILE", "src/b.rs", "x", "codex", "real-s2", 0,
        )
        .unwrap();
        assert!((active(&c, "demo", 0).unwrap()[0].1 - 1.0).abs() < 1e-9);
    }

    #[test]
    fn test_reinforcement_only_from_another_session() {
        let c = db();
        let id = add(
            &c,
            "demo",
            "HOT_FILE",
            "src/b.rs",
            "3 failed runs",
            "claude",
            "s1",
            0,
        )
        .unwrap();
        assert_eq!(
            add(&c, "demo", "HOT_FILE", "src/b.rs", "again", "claude", "s1", H).unwrap(),
            id
        );
        let (_, w) = active(&c, "demo", H).unwrap().remove(0);
        assert!(w < 1.0); // same session: no reinforcement
        add(
            &c,
            "demo",
            "HOT_FILE",
            "src/b.rs",
            "codex saw it too",
            "codex",
            "s2",
            12 * H,
        )
        .unwrap();
        let (t, w) = active(&c, "demo", 12 * H).unwrap().remove(0);
        assert!((w - 1.5).abs() < 1e-9); // 0.5 decayed + 1.0
        assert_eq!((t.agent.as_str(), t.id), ("codex", id));
    }

    #[test]
    fn test_rejects_bad_kind_long_summary_and_secrets() {
        let c = db();
        assert!(add(&c, "demo", "ACTIVE_LEASE", "x", "y", "a", "s", 0).is_err());
        assert!(add(&c, "demo", "DEAD_END", "x", &"y".repeat(201), "a", "s", 0).is_err());
        assert!(add(
            &c,
            "demo",
            "DEAD_END",
            "x",
            "token ghp_123456789012345678901234567890123456",
            "a",
            "s",
            0
        )
        .is_err());
        assert!(add(&c, "demo", "DEAD_END", " ", "y", "a", "s", 0).is_err());
    }

    #[test]
    fn test_context_section_filters_by_task_overlap() {
        let c = db();
        add(
            &c,
            "demo",
            "DEAD_END",
            "src/tokenizer.rs",
            "patching breaks static link",
            "claude",
            "s1",
            0,
        )
        .unwrap();
        add(
            &c,
            "demo",
            "HOT_FILE",
            "src/ui.rs",
            "3 failed runs",
            "codex",
            "s2",
            0,
        )
        .unwrap();
        let items = active(&c, "demo", H).unwrap();
        let s = context_section(&items, "fix the tokenizer link error");
        assert!(s.starts_with("## live traces"));
        assert!(s.contains("DEAD_END src/tokenizer.rs"));
        assert!(!s.contains("src/ui.rs"));
        assert!(context_section(&items, "").contains("src/ui.rs"));
        assert_eq!(context_section(&items, "unrelated words only"), "");
        assert_eq!(context_section(&[], ""), "");
    }
}
