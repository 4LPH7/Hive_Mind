//! Architecture view of a graphify graph (`hive_graph` with `mode: "architecture"`): hotspots, entry points,
//! leaves and communities, computed from graph.json alone. Only code-to-code relations count as dependencies:
//! `contains`, `method`, `case_of` and rationale links describe structure or notes, not calls.

use crate::graph::{fmt_node, Graph, Node};
use std::collections::{HashMap, HashSet};

/// Overview of one repo graph. Each list holds `(node id, count)`, highest count first.
#[derive(Debug, Default, PartialEq)]
pub struct Sections {
    pub code_nodes: usize,
    pub dep_edges: usize,
    /// Most callers (fan-in), at least one.
    pub hotspots: Vec<(String, usize)>,
    /// Call others, have no callers (fan-out), at least one.
    pub entry_points: Vec<(String, usize)>,
    /// Called by others, call nothing (fan-in), at least one.
    pub leaves: Vec<(String, usize)>,
    /// Code nodes per community, largest first.
    pub communities: Vec<(String, usize)>,
}

/// Relations that express a code dependency.
const DEP_RELS: &[&str] = &["calls", "references", "imports_from", "imports"];

/// Test code: a `test_` symbol, a file under a test folder, or a file named like a test module.
/// ponytail: name heuristic (graphify marks no test nodes); replace it if graphify ever tags them.
fn is_test(n: &Node) -> bool {
    if n.label.as_deref().is_some_and(|l| l.starts_with("test_")) {
        return true;
    }
    let path = n.source_file.as_deref().unwrap_or("").replace('\\', "/");
    let (dirs, file) = path.rsplit_once('/').unwrap_or(("", &path));
    if dirs
        .split('/')
        .any(|d| matches!(d, "tests" | "test" | "__tests__" | "spec"))
    {
        return true;
    }
    let stem = file.split('.').next().unwrap_or("");
    let ext = &file[stem.len()..];
    stem == "tests"
        || stem.starts_with("test_")
        || stem.ends_with("_test")
        || stem.ends_with("_tests")
        || ext.starts_with(".test.")
        || ext.starts_with(".spec.")
}

/// Production code in this repo: a code node with a source file (external types such as `Value` have none)
/// that is not test code.
fn is_code(g: &Graph, id: &str) -> bool {
    g.nodes.get(id).is_some_and(|n| {
        n.file_type.as_deref() == Some("code")
            && n.source_file.as_deref().is_some_and(|f| !f.is_empty())
            && !is_test(n)
    })
}

/// (fan_in, fan_out) per code node, counting dependency relations between code nodes only.
fn dep_degrees(g: &Graph) -> HashMap<&str, (usize, usize)> {
    let mut deg: HashMap<&str, (usize, usize)> = HashMap::new();
    for (src, targets) in &g.out_adj {
        for (dst, (_, rel)) in targets {
            if !DEP_RELS.contains(&rel.as_str()) || !is_code(g, src) || !is_code(g, dst) {
                continue;
            }
            deg.entry(src.as_str()).or_default().1 += 1;
            deg.entry(dst.as_str()).or_default().0 += 1;
        }
    }
    deg
}

/// Nodes passing `keep`, ranked by `score` (highest first, ties by id), at most `limit`.
fn select(
    deg: &HashMap<&str, (usize, usize)>,
    limit: usize,
    keep: impl Fn(usize, usize) -> bool,
    score: impl Fn(usize, usize) -> usize,
) -> Vec<(String, usize)> {
    let mut rows: Vec<(String, usize)> = deg
        .iter()
        .filter(|(_, d)| keep(d.0, d.1))
        .map(|(id, d)| ((*id).to_string(), score(d.0, d.1)))
        .collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    rows.truncate(limit);
    rows
}

fn communities(g: &Graph, limit: usize) -> Vec<(String, usize)> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for (id, n) in &g.nodes {
        if !is_code(g, id) {
            continue;
        }
        if let Some(name) = n.community_name.as_deref().filter(|c| !c.is_empty()) {
            *counts.entry(name).or_default() += 1;
        }
    }
    let mut rows: Vec<(String, usize)> = counts
        .into_iter()
        .map(|(name, n)| (name.to_string(), n))
        .collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    rows.truncate(limit);
    rows
}

pub fn sections(g: &Graph, limit: usize) -> Sections {
    let deg = dep_degrees(g);
    let hotspots = select(&deg, limit, |fi, _| fi > 0, |fi, _| fi);
    // The busiest leaves are usually hotspots already; list the next ones instead of repeating them.
    let shown: HashSet<&str> = hotspots.iter().map(|(id, _)| id.as_str()).collect();
    let leaves = select(&deg, usize::MAX, |fi, fo| fo == 0 && fi > 0, |fi, _| fi)
        .into_iter()
        .filter(|(id, _)| !shown.contains(id.as_str()))
        .take(limit)
        .collect();
    Sections {
        code_nodes: g.nodes.keys().filter(|id| is_code(g, id)).count(),
        dep_edges: deg.values().map(|d| d.1).sum(),
        entry_points: select(&deg, limit, |fi, fo| fi == 0 && fo > 0, |_, fo| fo),
        hotspots,
        leaves,
        communities: communities(g, limit),
    }
}

fn push_list(out: &mut Vec<String>, title: &str, rows: &[(String, usize)], g: &Graph) {
    out.push(title.to_string());
    if rows.is_empty() {
        out.push("  (none)".to_string());
    }
    for (id, n) in rows {
        out.push(format!("{n:>5}  {}", fmt_node(&g.nodes[id], false)));
    }
    out.push(String::new());
}

pub fn render(repo: &str, g: &Graph, freshness: &str, limit: usize) -> String {
    let s = sections(g, limit);
    let mut out = vec![format!(
        "{repo}: {} code nodes, {} dependency edges, {freshness}",
        s.code_nodes, s.dep_edges
    )];
    out.push(String::new());
    push_list(&mut out, "hotspots (most callers):", &s.hotspots, g);
    push_list(
        &mut out,
        "entry points (calls out, no callers):",
        &s.entry_points,
        g,
    );
    push_list(
        &mut out,
        "leaves (used, call nothing; hotspots not repeated):",
        &s.leaves,
        g,
    );
    out.push("communities (code nodes):".to_string());
    if s.communities.is_empty() {
        out.push("  (none)".to_string());
    }
    for (name, n) in &s.communities {
        out.push(format!("{n:>5}  {name}"));
    }
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Graph;

    /// a -calls-> b, a -calls-> util, b -references-> util, c -imports_from-> util, c -calls-> d.
    /// Must not count: f (a document) -contains-> a, the test `test_a` (tests/a_test.rs) calling a and util,
    /// and a -references-> ext (an external type with no source file).
    const FIXTURE: &str = r#"{
        "built_at_commit": "abc1234",
        "nodes": [
            {"id": "a", "label": "a_fn", "file_type": "code", "source_file": "src/a.rs", "community_name": "core"},
            {"id": "b", "label": "b_fn", "file_type": "code", "source_file": "src/b.rs", "community_name": "core"},
            {"id": "c", "label": "c_fn", "file_type": "code", "source_file": "src/c.rs", "community_name": "io"},
            {"id": "d", "label": "d_fn", "file_type": "code", "source_file": "src/d.rs", "community_name": "io"},
            {"id": "util", "label": "util_fn", "file_type": "code", "source_file": "src/util.rs", "community_name": "core"},
            {"id": "f", "label": "notes.md", "file_type": "document", "source_file": "docs/notes.md"},
            {"id": "t", "label": "test_a", "file_type": "code", "source_file": "tests/a_test.rs", "community_name": "tests"},
            {"id": "ext", "label": "Value", "file_type": "code", "community_name": "core"}
        ],
        "links": [
            {"source": "a", "target": "b", "relation": "calls"},
            {"source": "a", "target": "util", "relation": "calls"},
            {"source": "b", "target": "util", "relation": "references"},
            {"source": "c", "target": "util", "relation": "imports_from"},
            {"source": "c", "target": "d", "relation": "calls"},
            {"source": "f", "target": "a", "relation": "contains"},
            {"source": "t", "target": "a", "relation": "calls"},
            {"source": "t", "target": "util", "relation": "calls"},
            {"source": "a", "target": "ext", "relation": "references"}
        ]
    }"#;

    fn pairs(rows: &[(&str, usize)]) -> Vec<(String, usize)> {
        rows.iter().map(|(id, n)| (id.to_string(), *n)).collect()
    }

    #[test]
    fn test_sections_rank_code_dependencies_only() {
        let g = Graph::from_json_str(FIXTURE).unwrap();
        let s = sections(&g, 10);
        assert_eq!(s.code_nodes, 5);
        assert_eq!(s.dep_edges, 5);
        assert_eq!(s.hotspots, pairs(&[("util", 3), ("b", 1), ("d", 1)]));
        assert_eq!(s.entry_points, pairs(&[("a", 2), ("c", 2)]));
        assert!(s.leaves.is_empty(), "both leaves are already hotspots");
        assert_eq!(s.communities, pairs(&[("core", 3), ("io", 2)]));
    }

    #[test]
    fn test_sections_respect_limit_and_skip_shown_hotspots_in_leaves() {
        let g = Graph::from_json_str(FIXTURE).unwrap();
        let s = sections(&g, 1);
        assert_eq!(s.hotspots, pairs(&[("util", 3)]));
        assert_eq!(s.leaves, pairs(&[("d", 1)]));
        assert_eq!(s.communities, pairs(&[("core", 3)]));
    }

    #[test]
    fn test_is_test_matches_common_layouts_only() {
        let node = |label: &str, file: &str| Node {
            id: label.to_string(),
            label: Some(label.to_string()),
            file_type: Some("code".to_string()),
            source_file: Some(file.to_string()),
            source_location: None,
            community_name: None,
        };
        for (label, file) in [
            ("test_parse", "src/parser.rs"),
            ("helper", "tests/integration_tests.rs"),
            ("helper", "src/ace_tests.rs"),
            ("helper", "src\\codex\\tests.rs"),
            ("helper", "pkg/server_test.go"),
            ("helper", "src/button.test.tsx"),
            ("helper", "web/__tests__/x.js"),
            ("helper", "test_utils.py"),
        ] {
            assert!(is_test(&node(label, file)), "{label} in {file}");
        }
        for (label, file) in [
            ("parse", "src/parser.rs"),
            ("attest", "src/attestation.rs"),
            ("contest", "src/latest.rs"),
        ] {
            assert!(!is_test(&node(label, file)), "{label} in {file}");
        }
    }

    #[test]
    fn test_render_lists_each_section_and_hides_document_nodes() {
        let g = Graph::from_json_str(FIXTURE).unwrap();
        let out = render("demo", &g, "graph built at abc1234", 10);
        assert!(out.starts_with("demo: 5 code nodes, 5 dependency edges, graph built at abc1234"));
        assert!(out.contains("hotspots (most callers):"));
        assert!(out.contains("entry points (calls out, no callers):"));
        assert!(out.contains("leaves (used, call nothing"));
        assert!(out.contains("communities (code nodes):"));
        assert!(!out.contains("notes.md"));
        assert!(!out.contains("test_a"));
        assert!(!out.contains("Value"));
    }

    #[test]
    fn test_render_shows_none_for_empty_sections() {
        let g = Graph::from_json_str(r#"{"nodes": [], "links": []}"#).unwrap();
        let out = render("empty", &g, "graph built at ?", 10);
        assert_eq!(out.matches("(none)").count(), 4);
    }
}
