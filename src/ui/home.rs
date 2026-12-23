//! What the Home and Agents screens show. Names, dates and states only: no text of a note, and of an agent's settings
//! nothing but the state of hive's own entry.

use crate::agents::{self, AgentState};
use crate::common::HiveConfig;
use crate::health::{self, GraphState, Health};
use crate::index::Index;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
pub struct Home {
    /// Why hive has no vault to show; then everything about notes is empty.
    pub broken: Option<String>,
    pub version: &'static str,
    pub vault: String,
    pub health: Option<Health>,
    pub projects: Vec<Project>,
    pub agents: Vec<AgentState>,
}

#[derive(Serialize)]
pub struct Project {
    pub slug: String,
    /// Path of its memory in the vault.
    pub note: String,
    /// `updated:` of its memory, as written.
    pub updated: String,
    /// Notes of the project with a later date than its memory.
    pub newer: i64,
    pub graph: Option<GraphState>,
}

pub fn without_vault(why: &str) -> Home {
    Home {
        broken: Some(why.into()),
        version: crate::VERSION,
        vault: String::new(),
        health: None,
        projects: Vec::new(),
        agents: agents::detect_all(&BTreeMap::new()),
    }
}

pub fn view(cfg: &HiveConfig, idx: &mut Index) -> Home {
    let mut health = health::check(idx);
    let memories = memories(idx).unwrap_or_else(|e| {
        health.index_error.get_or_insert(e);
        Vec::new()
    });
    let slugs: Vec<String> = memories.iter().map(|p| p.slug.clone()).collect();
    let mut graphs = health::graphs(&slugs, crate::mcp::resolve_repo_graph);
    let projects = memories
        .into_iter()
        .map(|p| Project {
            graph: graphs.remove(&p.slug),
            ..p
        })
        .collect();
    Home {
        broken: None,
        version: crate::VERSION,
        vault: cfg.vault.display().to_string(),
        health: Some(health),
        projects,
        agents: agents::detect_all(&last_seen(cfg)),
    }
}

/// Every project with a `_memory.md`, the latest first.
fn memories(idx: &Index) -> Result<Vec<Project>, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let sql = "SELECT m.path, m.updated,
        (SELECT count(*) FROM notes n WHERE n.project = m.project AND n.path <> m.path AND n.updated > m.updated
            AND n.path LIKE 'projects/%' AND n.path NOT LIKE '%/playbook.md')
        FROM notes m WHERE m.path LIKE 'projects/%/\\_memory.md' ESCAPE '\\' ORDER BY m.updated DESC, m.path";
    let mut stmt = idx.conn.prepare(sql).map_err(e)?;
    let rows = stmt
        .query_map([], |r| {
            let note: String = r.get(0)?;
            Ok(Project {
                slug: note.split('/').nth(1).unwrap_or_default().to_string(),
                note,
                updated: r.get(1)?,
                newer: r.get(2)?,
                graph: None,
            })
        })
        .map_err(e)?;
    rows.collect::<Result<_, _>>().map_err(e)
}

/// The last ledger row of each agent. No ledger yet, or one that cannot be read, means that nobody was seen.
fn last_seen(cfg: &HiveConfig) -> BTreeMap<String, String> {
    let rows = crate::ledger::read_ledger(&cfg.ledger, None, None).unwrap_or_default();
    let mut seen = BTreeMap::new();
    for row in rows {
        let last: &mut String = seen.entry(row.agent).or_default();
        if row.ts > *last {
            *last = row.ts;
        }
    }
    seen
}
