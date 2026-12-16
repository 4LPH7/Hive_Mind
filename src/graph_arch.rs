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
    /// Groups of mutually dependent symbols (strongly connected, 2+ members), largest first; ids sorted.
    pub cycles: Vec<Vec<String>>,
    /// All such groups before `limit`.
    pub cycle_count: usize,
    /// Code nodes from generated, vendored or runtime folders, left out of every list.
    pub vendored: usize,
    /// Up to three top-level folders those nodes come from.
    pub vendored_dirs: Vec<String>,
}

/// Relations that express a code dependency.
pub(crate) const DEP_RELS: &[&str] = &["calls", "references", "imports_from", "imports"];

/// Interpreter and package folders graphify picks up when they sit untracked in a repo (a stray `Python/`
/// runtime once inflated a graph to 36k nodes).
const RUNTIME_DIRS: &[&str] = &["site-packages", ".venv", "venv", "__pycache__", "vendor"];

/// Generated, vendored or runtime code: `graph::is_generated`, a RUNTIME_DIRS folder or a `pythoncore*` folder.
pub(crate) fn is_vendored(source_file: &str) -> bool {
    crate::graph::is_generated(source_file)
        || source_file
            .replace('\\', "/")
            .to_lowercase()
            .split('/')
            .any(|d| RUNTIME_DIRS.contains(&d) || d.starts_with("pythoncore"))
}

/// Test code: a `test_` symbol, a file under a test folder, or a file named like a test module.
/// ponytail: name heuristic (graphify marks no test nodes); replace it if graphify ever tags them.
pub(crate) fn is_test(n: &Node) -> bool {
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

/// A code node with a source file (external types such as `Value` have none).
fn in_repo_code(n: &Node) -> bool {
    n.file_type.as_deref() == Some("code")
        && n.source_file.as_deref().is_some_and(|f| !f.is_empty())
}

/// Production code in this repo: in-repo code that is neither test code nor generated/vendored/runtime code.
fn is_code(g: &Graph, id: &str) -> bool {
    g.nodes.get(id).is_some_and(|n| {
        in_repo_code(n) && !is_test(n) && !is_vendored(n.source_file.as_deref().unwrap_or(""))
    })
}

/// Dependency edges (source, target) between production code nodes.
fn dep_edges(g: &Graph) -> Vec<(&str, &str)> {
    let mut edges = Vec::new();
    for (src, targets) in &g.out_adj {
        for (dst, (_, rel)) in targets {
            if DEP_RELS.contains(&rel.as_str()) && is_code(g, src) && is_code(g, dst) {
                edges.push((src.as_str(), dst.as_str()));
            }
        }
    }
    edges
}

/// (fan_in, fan_out) per code node, counting dependency relations between code nodes only.
fn dep_degrees<'a>(edges: &[(&'a str, &'a str)]) -> HashMap<&'a str, (usize, usize)> {
    let mut deg: HashMap<&str, (usize, usize)> = HashMap::new();
    for &(src, dst) in edges {
        deg.entry(src).or_default().1 += 1;
        deg.entry(dst).or_default().0 += 1;
    }
    deg
}

/// Strongly connected components with 2+ members (Tarjan, iterative so a deep graph cannot overflow the stack),
/// each sorted by id, largest first then by first id.
fn cycles(edges: &[(&str, &str)]) -> Vec<Vec<String>> {
    let mut adj: HashMap<&str, Vec<&str>> = HashMap::new();
    for &(src, dst) in edges {
        adj.entry(src).or_default().push(dst);
        adj.entry(dst).or_default();
    }
    let mut roots: Vec<&str> = adj.keys().copied().collect();
    roots.sort_unstable();
    let mut t = Tarjan::default();
    let mut found: Vec<Vec<String>> = Vec::new();
    for root in roots {
        if t.index.contains_key(root) {
            continue;
        }
        t.visit(root);
        while let Some(&(v, next)) = t.call.last() {
            if let Some(&w) = adj[v].get(next) {
                if let Some(frame) = t.call.last_mut() {
                    frame.1 += 1;
                }
                if !t.index.contains_key(w) {
                    t.visit(w);
                } else if t.on_stack.contains(w) && t.index[w] < t.low[v] {
                    t.low.insert(v, t.index[w]);
                }
                continue;
            }
            t.call.pop();
            if let Some(&(parent, _)) = t.call.last() {
                if t.low[v] < t.low[parent] {
                    t.low.insert(parent, t.low[v]);
                }
            }
            if t.low[v] == t.index[v] {
                let group = t.pop_group(v);
                if group.len() > 1 {
                    found.push(group);
                }
            }
        }
    }
    found.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a[0].cmp(&b[0])));
    found
}

/// State of an iterative Tarjan walk: `call` is the explicit recursion stack of (node, next successor).
#[derive(Default)]
struct Tarjan<'a> {
    index: HashMap<&'a str, usize>,
    low: HashMap<&'a str, usize>,
    on_stack: HashSet<&'a str>,
    stack: Vec<&'a str>,
    call: Vec<(&'a str, usize)>,
}

impl<'a> Tarjan<'a> {
    fn visit(&mut self, w: &'a str) {
        let n = self.index.len();
        self.index.insert(w, n);
        self.low.insert(w, n);
        self.stack.push(w);
        self.on_stack.insert(w);
        self.call.push((w, 0));
    }

    /// Pops the stack down to `v`: one strongly connected component, ids sorted.
    fn pop_group(&mut self, v: &str) -> Vec<String> {
        let mut group = Vec::new();
        while let Some(w) = self.stack.pop() {
            self.on_stack.remove(w);
            group.push(w.to_string());
            if w == v {
                break;
            }
        }
        group.sort_unstable();
        group
    }
}

/// Count of in-repo code nodes from generated, vendored or runtime folders, and up to three top-level folders.
fn vendored(g: &Graph) -> (usize, Vec<String>) {
    let mut count = 0;
    let mut dirs = std::collections::BTreeSet::new();
    for n in g.nodes.values().filter(|n| in_repo_code(n)) {
        let file = n.source_file.as_deref().unwrap_or("").replace('\\', "/");
        if !is_vendored(&file) {
            continue;
        }
        count += 1;
        dirs.insert(file.split('/').next().unwrap_or("").to_string());
    }
    (count, dirs.into_iter().take(3).collect())
}

/// Path prefixes that limit which symbols are listed (`hive_graph` architecture `query`); empty = all.
/// Callers and dependencies are still counted from the whole repo.
struct Scope(Vec<String>);

impl Scope {
    fn new(prefixes: &[&str]) -> Self {
        Scope(
            prefixes
                .iter()
                .map(|p| p.replace('\\', "/").trim_start_matches("./").to_string())
                .filter(|p| !p.is_empty())
                .collect(),
        )
    }

    fn holds(&self, g: &Graph, id: &str) -> bool {
        self.0.is_empty()
            || g.nodes
                .get(id)
                .and_then(|n| n.source_file.as_deref())
                .is_some_and(|f| {
                    let f = f.replace('\\', "/");
                    self.0.iter().any(|p| f.starts_with(p.as_str()))
                })
    }
}

/// Nodes passing `keep(id, fan_in, fan_out)`, ranked by `score` (highest first, ties by id), at most `limit`.
fn select(
    deg: &HashMap<&str, (usize, usize)>,
    limit: usize,
    keep: impl Fn(&str, usize, usize) -> bool,
    score: impl Fn(usize, usize) -> usize,
) -> Vec<(String, usize)> {
    let mut rows: Vec<(String, usize)> = deg
        .iter()
        .filter(|(id, d)| keep(id, d.0, d.1))
        .map(|(id, d)| ((*id).to_string(), score(d.0, d.1)))
        .collect();
    rows.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    rows.truncate(limit);
    rows
}

fn communities(g: &Graph, limit: usize, scope: &Scope) -> Vec<(String, usize)> {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for (id, n) in &g.nodes {
        if !is_code(g, id) || !scope.holds(g, id) {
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

/// Overview of the graph; `scope` (path prefixes, empty = all) limits which symbols are listed and counted.
pub fn sections(g: &Graph, limit: usize, scope: &[&str]) -> Sections {
    let scope = Scope::new(scope);
    let edges = dep_edges(g);
    let deg = dep_degrees(&edges);
    let mut groups: Vec<Vec<String>> = cycles(&edges)
        .into_iter()
        .filter(|group| group.iter().any(|id| scope.holds(g, id)))
        .collect();
    let cycle_count = groups.len();
    groups.truncate(limit);
    let (vendored, vendored_dirs) = vendored(g);
    let listed = |id: &str| scope.holds(g, id);
    let hotspots = select(&deg, limit, |id, fi, _| fi > 0 && listed(id), |fi, _| fi);
    // The busiest leaves are usually hotspots already; list the next ones instead of repeating them.
    let shown: HashSet<&str> = hotspots.iter().map(|(id, _)| id.as_str()).collect();
    let leaves = select(
        &deg,
        usize::MAX,
        |id, fi, fo| fo == 0 && fi > 0 && listed(id),
        |fi, _| fi,
    )
    .into_iter()
    .filter(|(id, _)| !shown.contains(id.as_str()))
    .take(limit)
    .collect();
    Sections {
        code_nodes: g
            .nodes
            .keys()
            .filter(|id| is_code(g, id) && listed(id))
            .count(),
        dep_edges: edges
            .iter()
            .filter(|(src, dst)| listed(src) || listed(dst))
            .count(),
        entry_points: select(
            &deg,
            limit,
            |id, fi, fo| fi == 0 && fo > 0 && listed(id),
            |_, fo| fo,
        ),
        hotspots,
        leaves,
        communities: communities(g, limit, &scope),
        cycles: groups,
        cycle_count,
        vendored,
        vendored_dirs,
    }
}

/// Labels of a cycle group, at most six, then "+N more".
fn cycle_line(g: &Graph, group: &[String]) -> String {
    let mut names: Vec<&str> = group
        .iter()
        .take(6)
        .map(|id| g.nodes[id].label.as_deref().unwrap_or(id))
        .collect();
    let more = group.len().saturating_sub(names.len());
    let extra = format!("+{more} more");
    if more > 0 {
        names.push(&extra);
    }
    format!("{:>5}  {}", group.len(), names.join(", "))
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

pub fn render(repo: &str, g: &Graph, freshness: &str, limit: usize, scope: &[&str]) -> String {
    let s = sections(g, limit, scope);
    let within = if scope.is_empty() {
        String::new()
    } else {
        format!(" in {}", scope.join(" "))
    };
    let mut out = vec![format!(
        "{repo}{within}: {} code nodes, {} dependency edges, {freshness}",
        s.code_nodes, s.dep_edges
    )];
    if s.vendored > 0 {
        out.push(format!(
            "warning: {} nodes from generated, vendored or runtime folders ({}) are left out; add them to \
             .graphifyignore and run `graphify update . --force`",
            s.vendored,
            s.vendored_dirs.join(", ")
        ));
    }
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
    out.push(format!(
        "cycles (mutually dependent symbols; {} group(s), largest first):",
        s.cycle_count
    ));
    if s.cycles.is_empty() {
        out.push("  (none)".to_string());
    }
    for group in &s.cycles {
        out.push(cycle_line(g, group));
    }
    out.push(String::new());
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
        let s = sections(&g, 10, &[]);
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
        let s = sections(&g, 1, &[]);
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
        let out = render("demo", &g, "graph built at abc1234", 10, &[]);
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
        let out = render("empty", &g, "graph built at ?", 10, &[]);
        assert_eq!(out.matches("(none)").count(), 5);
        assert!(!out.contains("warning:"));
    }

    /// x -> y -> z -> x is one cycle; z -> w and v <-> u (a second, smaller one) around it.
    const CYCLIC: &str = r#"{
        "nodes": [
            {"id": "x", "label": "x_fn", "file_type": "code", "source_file": "src/x.rs"},
            {"id": "y", "label": "y_fn", "file_type": "code", "source_file": "src/y.rs"},
            {"id": "z", "label": "z_fn", "file_type": "code", "source_file": "src/z.rs"},
            {"id": "w", "label": "w_fn", "file_type": "code", "source_file": "src/w.rs"},
            {"id": "u", "label": "u_fn", "file_type": "code", "source_file": "src/u.rs"},
            {"id": "v", "label": "v_fn", "file_type": "code", "source_file": "src/v.rs"}
        ],
        "links": [
            {"source": "x", "target": "y", "relation": "calls"},
            {"source": "y", "target": "z", "relation": "calls"},
            {"source": "z", "target": "x", "relation": "calls"},
            {"source": "z", "target": "w", "relation": "calls"},
            {"source": "u", "target": "v", "relation": "calls"},
            {"source": "v", "target": "u", "relation": "references"}
        ]
    }"#;

    #[test]
    fn test_cycles_are_strongly_connected_groups_largest_first() {
        let g = Graph::from_json_str(CYCLIC).unwrap();
        let s = sections(&g, 10, &[]);
        assert_eq!(s.cycle_count, 2);
        assert_eq!(
            s.cycles,
            vec![
                vec!["x".to_string(), "y".to_string(), "z".to_string()],
                vec!["u".to_string(), "v".to_string()],
            ]
        );
        assert_eq!(sections(&g, 1, &[]).cycles.len(), 1);
        assert_eq!(sections(&g, 1, &[]).cycle_count, 2);
        assert!(render("r", &g, "f", 10, &[]).contains("    3  x_fn, y_fn, z_fn"));
        assert!(sections(&Graph::from_json_str(FIXTURE).unwrap(), 10, &[])
            .cycles
            .is_empty());
    }

    #[test]
    fn test_cycles_survive_a_long_chain() {
        let n = 20_000;
        let nodes: Vec<String> = (0..n)
            .map(|i| format!(r#"{{"id":"n{i}","label":"f{i}","file_type":"code","source_file":"src/f{i}.rs"}}"#))
            .collect();
        let mut links: Vec<String> = (0..n - 1)
            .map(|i| {
                format!(
                    r#"{{"source":"n{i}","target":"n{}","relation":"calls"}}"#,
                    i + 1
                )
            })
            .collect();
        links.push(format!(
            r#"{{"source":"n{}","target":"n0","relation":"calls"}}"#,
            n - 1
        ));
        let json = format!(
            r#"{{"nodes":[{}],"links":[{}]}}"#,
            nodes.join(","),
            links.join(",")
        );
        let s = sections(&Graph::from_json_str(&json).unwrap(), 5, &[]);
        assert_eq!(s.cycle_count, 1);
        assert_eq!(s.cycles[0].len(), n);
    }

    #[test]
    fn test_vendored_folders_are_left_out_and_reported() {
        let json = r#"{
            "nodes": [
                {"id": "a", "label": "a_fn", "file_type": "code", "source_file": "src/a.rs"},
                {"id": "p", "label": "py_fn", "file_type": "code", "source_file": "Python/pythoncore-3.15-64/Lib/os.py"},
                {"id": "n", "label": "nm_fn", "file_type": "code", "source_file": "web/node_modules/x/i.js"}
            ],
            "links": [
                {"source": "a", "target": "p", "relation": "calls"},
                {"source": "n", "target": "a", "relation": "calls"}
            ]
        }"#;
        let g = Graph::from_json_str(json).unwrap();
        let s = sections(&g, 10, &[]);
        assert_eq!((s.code_nodes, s.dep_edges), (1, 0));
        assert_eq!(s.vendored, 2);
        assert_eq!(
            s.vendored_dirs,
            vec!["Python".to_string(), "web".to_string()]
        );
        let out = render("r", &g, "f", 10, &[]);
        assert!(out.contains(
            "warning: 2 nodes from generated, vendored or runtime folders (Python, web)"
        ));
        assert!(!out.contains("py_fn") && !out.contains("nm_fn"));
    }

    #[test]
    fn test_scope_lists_only_symbols_under_the_prefixes() {
        let g = Graph::from_json_str(FIXTURE).unwrap();
        let s = sections(&g, 10, &["./src/c", "src\\d"]);
        assert_eq!((s.code_nodes, s.dep_edges), (2, 2));
        assert_eq!(s.hotspots, pairs(&[("d", 1)]));
        assert_eq!(s.entry_points, pairs(&[("c", 2)]));
        assert_eq!(s.communities, pairs(&[("io", 2)]));
        let out = render("demo", &g, "f", 10, &["src/c"]);
        assert!(out.starts_with("demo in src/c: 1 code nodes, 2 dependency edges"));
        assert!(
            !out.contains("util_fn  src/util.rs"),
            "util is outside the scope"
        );
    }
}
