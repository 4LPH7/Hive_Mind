//! Writing codex and handoff notes, with their DEAD_END traces and playbook proposals.

use super::note::render;
use super::record::{Record, HANDOFF_MAX_LINES, MAX_LINES};
use rusqlite::Connection;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Validate, write the note (never overwrite), leave DEAD_END traces; returns the note path. When the traces cannot
/// be stored the note goes too, so the same record can be written again.
#[allow(clippy::too_many_arguments)]
pub fn write(
    vault: &Path,
    conn: &Connection,
    project: &str,
    rec: &Record,
    agent: &str,
    session: &str,
    date: &str,
    now: i64,
) -> Result<PathBuf, String> {
    let project = crate::common::validate_slug(project)?;
    if !crate::lint::ALLOWED_AGENT.contains(&agent) {
        return Err(format!(
            "codex: agent {agent:?} is not one of {:?}, so hive lint would reject the note; \
             set HIVE_AGENT to the agent writing it",
            crate::lint::ALLOWED_AGENT
        ));
    }
    let (sha, text) = render(&project, rec, agent, session, date);
    let lines = text.lines().count();
    let (kind, max_lines) = if rec.status.is_some() {
        ("handoff", HANDOFF_MAX_LINES)
    } else {
        ("codex", MAX_LINES)
    };
    if lines > max_lines {
        return Err(format!(
            "{kind}: note would be {lines} lines (max {max_lines}); trim the record"
        ));
    }
    let path = vault
        .join("codices")
        .join(&project)
        .join(format!("{date}-{}.md", &sha[..8]));
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let mut fh = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::AlreadyExists => {
                format!(
                    "codex: {} already exists; codices are never edited",
                    path.display()
                )
            }
            _ => e.to_string(),
        })?;
    let written = fh.write_all(text.as_bytes()).map_err(|e| e.to_string());
    drop(fh);
    let target = rec.files.first().map(String::as_str).unwrap_or("session");
    let saved = written.and_then(|()| {
        rec.dead_ends.iter().try_for_each(|dead_end| {
            let summary: String = dead_end
                .chars()
                .take(crate::trace::MAX_SUMMARY_CHARS)
                .collect();
            crate::trace::add(
                conn, &project, "DEAD_END", target, &summary, agent, session, now,
            )
            .map(|_| ())
        })
    });
    if let Err(e) = saved {
        let _ = std::fs::remove_file(&path);
        return Err(format!("{kind}: not saved, run it again: {e}"));
    }
    Ok(path)
}

/// Est tokens of the protected core (goal, outcome, handoff line, dead ends, artifact paths).
pub fn core_tokens(rec: &Record) -> usize {
    let mut parts = vec![
        rec.goal.clone(),
        rec.outcome.clone(),
        format!(
            "{} role={}",
            rec.status.as_deref().unwrap_or(""),
            rec.role.as_deref().unwrap_or("")
        ),
    ];
    parts.extend(rec.dead_ends.iter().cloned());
    parts.extend(rec.artifact_paths.iter().flatten().cloned());
    crate::common::est_tokens(&parts.join("\n"))
}
/// Writes a codex or handoff note and its DEAD_END traces, then drafts any GOV-04 playbook proposals. Returns
/// the note path and the proposal paths. Shared by `hive codex write` and `hive handoff write`.
#[allow(clippy::too_many_arguments)]
pub fn write_record(
    vault: &Path,
    db: &Path,
    project: &str,
    rec: &Record,
    agent: &str,
    session: &str,
    date: &str,
    now: i64,
) -> Result<(PathBuf, Vec<PathBuf>), String> {
    let conn = crate::index::open_db(db).map_err(|e| e.to_string())?.0; // heals a corrupt index
    conn.execute_batch("PRAGMA busy_timeout=10000; PRAGMA journal_mode=WAL;")
        .map_err(|e| e.to_string())?;
    let path = write(vault, &conn, project, rec, agent, session, date, now)?;
    let slug = crate::common::validate_slug(project)?;
    let proposals = crate::trace::propose(vault, &conn, &slug, now)?;
    Ok((path, proposals))
}
