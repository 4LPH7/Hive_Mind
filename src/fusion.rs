//! Multi-query search: the caller (an LLM agent) passes its question plus a few keyword rewordings, each is
//! searched on its own and the ranked lists are merged by reciprocal rank fusion (Cormack et al., SIGIR 2009).
//! Fusing ranks, not BM25 scores, keeps one wordy phrasing from drowning the others.

use crate::index::{Hit, Index};
use std::collections::HashMap;

/// RRF damping constant from the paper; larger values flatten the weight of the top ranks.
const RRF_K: f64 = 60.0;
/// Most phrasings one call may fuse (the query plus three rewrites).
pub const MAX_QUERIES: usize = 4;

/// Each hit scores the sum of `1 / (RRF_K + rank)` over the lists that contain it. Ties keep first-seen
/// order, so with equal evidence the original query's ranking wins.
pub fn rrf(lists: Vec<Vec<Hit>>, limit: usize) -> Vec<Hit> {
    let mut order: Vec<Hit> = Vec::new();
    let mut fused: HashMap<String, f64> = HashMap::new();
    for list in lists {
        for (i, hit) in list.into_iter().enumerate() {
            let gain = 1.0 / (RRF_K + (i + 1) as f64);
            if let Some(score) = fused.get_mut(&hit.path) {
                *score += gain;
            } else {
                fused.insert(hit.path.clone(), gain);
                order.push(hit);
            }
        }
    }
    let mut hits: Vec<Hit> = order
        .into_iter()
        .map(|mut h| {
            h.score = fused[&h.path];
            h
        })
        .collect();
    // stable sort: equal scores stay in first-seen order
    hits.sort_by(|a, b| b.score.total_cmp(&a.score));
    hits.truncate(limit);
    hits
}

pub(crate) fn phrasings<'a>(query: &'a str, rewrites: &'a [String]) -> Vec<&'a str> {
    let mut phrasings = vec![query];
    for r in rewrites.iter().map(|r| r.trim()) {
        if !r.is_empty() && !phrasings.contains(&r) && phrasings.len() < MAX_QUERIES {
            phrasings.push(r);
        }
    }
    phrasings
}

/// Searches the query and each non-blank rewrite (at most `MAX_QUERIES` phrasings) and fuses the lists.
/// With no usable rewrite this is exactly `Index::search`.
pub fn search_multi(
    idx: &mut Index,
    query: &str,
    rewrites: &[String],
    project: &str,
    limit: usize,
    scope: &str,
) -> Result<Vec<Hit>, String> {
    let phrasings = phrasings(query, rewrites);
    if phrasings.len() == 1 {
        return idx.search(query, project, limit, scope);
    }
    let mut lists = Vec::with_capacity(phrasings.len());
    for q in phrasings {
        lists.push(idx.search(q, project, limit, scope)?);
    }
    Ok(rrf(lists, limit))
}

/// `search_multi` for a caller with a question: also writes the ledger row in which `hive mine` finds the questions
/// nothing answered.
pub fn search_recorded(
    idx: &mut Index,
    ledger: &std::path::Path,
    query: &str,
    rewrites: &[String],
    project: &str,
    limit: usize,
    scope: &str,
) -> Result<Vec<Hit>, String> {
    let t0 = std::time::Instant::now();
    let hits = search_multi(idx, query, rewrites, project, limit, scope)?;
    let duration_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let paths: Vec<String> = hits.iter().map(|h| h.path.clone()).collect();
    crate::ledger::record(
        ledger,
        "query",
        project,
        query,
        &paths,
        &[],
        duration_ms,
        None,
        None,
    );
    Ok(hits)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(path: &str) -> Hit {
        Hit {
            path: path.to_string(),
            title: String::new(),
            project: String::new(),
            r#type: "note".to_string(),
            status: "active".to_string(),
            updated: String::new(),
            agent: String::new(),
            source: String::new(),
            score: 1.0,
            snippet: String::new(),
        }
    }

    fn paths(hits: &[Hit]) -> Vec<&str> {
        hits.iter().map(|h| h.path.as_str()).collect()
    }

    #[test]
    fn rrf_rewards_agreement_and_keeps_first_seen_order_on_ties() {
        let a = vec![hit("x"), hit("y"), hit("z")];
        let b = vec![hit("y"), hit("w")];
        let fused = rrf(vec![a, b], 10);
        // y is in both lists, so it beats x (rank 1 in one list only)
        assert_eq!(paths(&fused), ["y", "x", "w", "z"]);
        assert!((fused[0].score - (1.0 / 62.0 + 1.0 / 61.0)).abs() < 1e-12);
        // x (rank 1 of list a) and w (rank 2 of b) do not tie; two rank-1 hits do, and keep list order
        let tie = rrf(vec![vec![hit("p")], vec![hit("q")]], 10);
        assert_eq!(paths(&tie), ["p", "q"]);
    }

    #[test]
    fn search_multi_finds_what_only_a_rewrite_names() {
        let dir = std::env::temp_dir().join(format!("hive_fusion_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("milk.md"),
            "# Milk ledger\ndairy calendar and monthly bill",
        )
        .unwrap();
        std::fs::write(dir.join("boat.md"), "# Boats\nferry timetable").unwrap();
        let mut idx = Index::new(Some(dir.clone()), Some(dir.join("t.sqlite"))).unwrap();
        let q = "household delivery tracker";
        assert!(idx.search(q, "", 5, "all").unwrap().is_empty());
        let rewrites = vec![
            " ".to_string(),
            "dairy bill".to_string(),
            "dairy bill".to_string(),
        ];
        let hits = search_multi(&mut idx, q, &rewrites, "", 5, "all").unwrap();
        assert_eq!(paths(&hits), ["milk.md"]);
        // no usable rewrite: exactly a plain search
        let plain = search_multi(&mut idx, "ferry", &[], "", 5, "all").unwrap();
        assert_eq!(paths(&plain), ["boat.md"]);
        drop(idx);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rrf_truncates_to_limit_and_handles_empty_lists() {
        assert!(rrf(vec![], 5).is_empty());
        assert!(rrf(vec![vec![], vec![]], 5).is_empty());
        let fused = rrf(vec![vec![hit("a"), hit("b"), hit("c")]], 2);
        assert_eq!(paths(&fused), ["a", "b"]);
    }
}
