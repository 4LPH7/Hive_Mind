//! What the Home and Agents screens show. Names, dates and states only: no text of a note, and of an agent's settings
//! nothing but the state of hive's own entry.

use crate::agents::{self, AgentState};
use crate::common::HiveConfig;
use crate::health::{self, GraphState, Health};
use crate::index::Index;
use crate::scan::Scan;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

#[derive(Serialize, Default)]
pub struct Home {
    /// Why hive has no vault to show; then everything about notes is empty.
    pub broken: Option<String>,
    /// Suggestions, when nobody has chosen a vault yet.
    pub setup: Option<Scan>,
    pub version: &'static str,
    pub vault: String,
    pub health: Option<Health>,
    pub projects: Vec<Project>,
    pub agents: Vec<AgentState>,
    pub others: Vec<agents::Other>,
    pub folders: Folders,
    /// Obsidian has this vault in its list, so its links work.
    pub obsidian: bool,
    /// No lightning and no motion.
    pub calm: bool,
}

/// The page cannot remember this by itself: its address has another port every time.
fn calm_file() -> PathBuf {
    agents::home().join(".local/state/hive/window-calm")
}

pub fn keep_calm(calm: bool) -> Result<(), String> {
    let file = calm_file();
    let done = if calm {
        let folder = file.parent().map_or(Ok(()), fs::create_dir_all);
        folder.and_then(|()| fs::write(&file, ""))
    } else if file.exists() {
        fs::remove_file(&file)
    } else {
        Ok(())
    };
    done.map_err(|e| format!("This choice cannot be kept: {e}."))
}

#[derive(Serialize, Default)]
pub struct Folders {
    pub projects: String,
    /// The program that agents start.
    pub program: String,
    /// This is that program, not a copy in Downloads or a newer one that is not installed yet.
    pub installed: bool,
    /// Some version is installed, so agents can be connected.
    pub ready: bool,
    /// The config file in use, empty when there is none.
    pub config: String,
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
        calm: calm_file().exists(),
        ..Home::default()
    }
}

pub fn before_setup() -> Home {
    Home {
        setup: Some(crate::scan::scan(&agents::home())),
        agents: agents::detect_all(&BTreeMap::new()),
        folders: Folders {
            program: crate::install::destination()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            ..Folders::default()
        },
        ..without_vault("No folder was chosen for your notes yet.")
    }
}

fn folders(cfg: &HiveConfig) -> Folders {
    let ready = agents::installed(&agents::home()).is_some();
    let program = agents::program(&agents::home());
    let same = |a: &std::path::Path, b: &std::path::Path| {
        a == b
            || a.canonicalize()
                .ok()
                .is_some_and(|a| b.canonicalize().is_ok_and(|b| a == b))
    };
    let here = std::env::current_exe().unwrap_or_default();
    let place = crate::install::destination().unwrap_or_default();
    let config = cfg.config_source.as_ref();
    Folders {
        projects: cfg.projects.display().to_string(),
        installed: same(&here, &place),
        ready,
        program: program.display().to_string(),
        config: config.map(|p| p.display().to_string()).unwrap_or_default(),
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
        setup: None,
        version: crate::VERSION,
        vault: cfg.vault.display().to_string(),
        health: Some(health),
        projects,
        agents: agents::detect_all(&last_seen(cfg)),
        others: agents::others(),
        folders: folders(cfg),
        obsidian: crate::scan::obsidian_has(&cfg.vault),
        calm: calm_file().exists(),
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
