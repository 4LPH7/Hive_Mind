//! One look at hive's own health, for `hive status`, the MCP tool `hive_status` and the page, so they never disagree.

use crate::index::Index;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Serialize)]
pub struct Health {
    pub notes: i64,
    /// Why the index could not be brought up to date; the count may be old then.
    pub index_error: Option<String>,
    /// Notes that no search finds, because they cannot be read as UTF-8 text.
    pub unreadable: Vec<String>,
    /// Notes that agents proposed and nobody has filed.
    pub waiting: usize,
}

pub fn check(idx: &mut Index) -> Health {
    // by time and size: a forced refresh re-read every note (7 s on a 20k-note vault)
    let refreshed = idx.refresh(false);
    let count = idx
        .conn
        .query_row("SELECT count(*) FROM notes", [], |r| r.get(0));
    Health {
        notes: count.unwrap_or(0),
        index_error: refreshed.err(),
        unreadable: idx.unreadable.clone(),
        waiting: crate::mcp::open_proposals(&idx.vault).len(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum GraphState {
    Current,
    Stale,
    Missing,
    Unknown,
}

/// The state of a code graph from the commit it was built at (None: no graph) and the repo's HEAD, either of which can be
/// a short or a full hash.
pub fn graph_state(built: Option<&str>, head: &str) -> GraphState {
    match built {
        None => GraphState::Missing,
        Some(c) if c.is_empty() || head.is_empty() => GraphState::Unknown,
        Some(c) if c.starts_with(head) || head.starts_with(c) => GraphState::Current,
        Some(_) => GraphState::Stale,
    }
}

/// The graph of every project that has a repo. Each asks git, so they run side by side.
pub fn graphs(
    slugs: &[String],
    resolve: impl Fn(&str) -> Option<crate::mcp::RepoGraph> + Sync,
) -> BTreeMap<String, GraphState> {
    let one = |slug: &String| {
        let (_, built, head) = resolve(slug)?;
        Some((slug.clone(), graph_state(built.as_deref(), &head)))
    };
    let mut found = BTreeMap::new();
    for group in slugs.chunks(8) {
        std::thread::scope(|s| {
            let running: Vec<_> = group.iter().map(|slug| s.spawn(|| one(slug))).collect();
            found.extend(running.into_iter().filter_map(|t| t.join().ok().flatten()));
        });
    }
    found
}
