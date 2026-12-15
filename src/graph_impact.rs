//! Change impact for `hive_graph` with `mode: "impact"`: the graph symbols that the working tree's changes against
//! a git ref touch, the code that depends on them (up to IMPACT_HOPS) and the tests that reach them. Hunks use the
//! diff's old-side line numbers, which match a graph built at or near that ref.

use crate::graph::{fmt_node, Graph};
use crate::graph_arch::{is_test, DEP_RELS};
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

/// Dependency hops followed back from a changed symbol.
pub const IMPACT_HOPS: usize = 2;
/// Longest git ref accepted as the base of the diff.
const MAX_REF_CHARS: usize = 200;

/// A changed old-side line range: (repo-relative file, first line, last line), 1-based and inclusive.
pub type Hunk = (String, usize, usize);

/// A git ref safe to pass to `git diff`: no leading `-` (never an option), only ref characters.
pub fn valid_ref(r: &str) -> bool {
    !r.is_empty()
        && r.len() <= MAX_REF_CHARS
        && !r.starts_with('-')
        && r.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._/~^@{}-".contains(c))
}

fn unquote(path: &str) -> &str {
    path.trim().trim_matches('"')
}

/// `-a,b` of a hunk header: lines a..a+b-1, or line a alone for a pure insertion (b = 0) after line a.
fn old_range(header: &str) -> Option<(usize, usize)> {
    let old = header.strip_prefix("@@ -")?.split(' ').next()?;
    let (start, count) = match old.split_once(',') {
        Some((s, c)) => (s.parse::<usize>().ok()?, c.parse::<usize>().ok()?),
        None => (old.parse::<usize>().ok()?, 1),
    };
    let start = start.max(1);
    Some((start, start + count.max(1) - 1))
}

/// Old-side hunks of a `git diff -U0 --src-prefix=a/ --dst-prefix=b/` text, and the files the diff adds
/// (they have no old side, so no graph symbols yet).
/// ponytail: paths git quotes with octal escapes (non-ASCII names) are kept as quoted and match nothing.
pub fn parse_diff(diff: &str) -> (Vec<Hunk>, Vec<String>) {
    let mut hunks = Vec::new();
    let mut new_files = Vec::new();
    let mut file: Option<String> = None;
    let mut adding = false;
    // `---`/`+++` are file headers only between `diff --git` and the first hunk: inside a hunk the same text is
    // a removed `-- ...` or added `++ ...` line.
    let mut in_header = false;
    for line in diff.lines() {
        if line.starts_with("diff --git ") {
            in_header = true;
            file = None;
            adding = false;
        } else if line.starts_with("@@ -") {
            in_header = false;
            if let (Some(f), Some((lo, hi))) = (&file, old_range(line)) {
                hunks.push((f.clone(), lo, hi));
            }
        } else if !in_header {
            continue;
        } else if let Some(rest) = line.strip_prefix("--- ") {
            let path = unquote(rest);
            adding = path == "/dev/null";
            file = path.strip_prefix("a/").map(str::to_string);
        } else if let Some(rest) = line.strip_prefix("+++ ") {
            if adding {
                if let Some(path) = unquote(rest).strip_prefix("b/") {
                    new_files.push(path.to_string());
                }
            }
        }
    }
    (hunks, new_files)
}

/// Start line of a node from `source_location` ("L12" or "L12-L30").
fn start_line(loc: Option<&str>) -> Option<usize> {
    let digits: String = loc?
        .trim_start_matches('L')
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// What a set of hunks touches: changed symbol ids (sorted), dependants and reaching tests as (id, hop).
#[derive(Debug, Default, PartialEq)]
pub struct Impact {
    pub changed: Vec<String>,
    pub callers: Vec<(String, usize)>,
    pub tests: Vec<(String, usize)>,
}

/// Code symbols a hunk touches: those starting inside it, and the last one starting before it (the symbol whose
/// body the hunk edits). ponytail: graphify records start lines only, so an edit after a symbol's end is
/// charged to that symbol; use end lines if graphify ever emits them.
fn changed_symbols(g: &Graph, hunks: &[Hunk]) -> BTreeSet<String> {
    let mut by_file: HashMap<String, Vec<(usize, &str)>> = HashMap::new();
    for (id, n) in &g.nodes {
        if n.file_type.as_deref() != Some("code") {
            continue;
        }
        let (Some(file), Some(line)) = (
            n.source_file.as_deref(),
            start_line(n.source_location.as_deref()),
        ) else {
            continue;
        };
        by_file
            .entry(file.replace('\\', "/"))
            .or_default()
            .push((line, id));
    }
    for list in by_file.values_mut() {
        list.sort_unstable();
    }
    let mut changed = BTreeSet::new();
    for (file, lo, hi) in hunks {
        let Some(list) = by_file.get(file) else {
            continue;
        };
        if let Some(&(_, id)) = list.iter().rev().find(|(line, _)| line < lo) {
            changed.insert(id.to_string());
        }
        for &(_, id) in list.iter().filter(|(line, _)| (*lo..=*hi).contains(line)) {
            changed.insert(id.to_string());
        }
    }
    changed
}

/// Breadth-first walk back along dependency edges from `start`, up to `hops`; each reached node with its hop.
fn dependants(g: &Graph, start: &BTreeSet<String>, hops: usize) -> Vec<(String, usize)> {
    let mut seen: HashSet<&str> = start.iter().map(String::as_str).collect();
    let mut queue: VecDeque<(&str, usize)> = start.iter().map(|id| (id.as_str(), 0)).collect();
    let mut found = Vec::new();
    while let Some((id, hop)) = queue.pop_front() {
        if hop == hops {
            continue;
        }
        let Some(sources) = g.in_adj.get(id) else {
            continue;
        };
        for (src, (_, rel)) in sources {
            if DEP_RELS.contains(&rel.as_str()) && seen.insert(src.as_str()) {
                found.push((src.clone(), hop + 1));
                queue.push_back((src.as_str(), hop + 1));
            }
        }
    }
    found.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    found
}

pub fn impact(g: &Graph, hunks: &[Hunk], hops: usize) -> Impact {
    let changed = changed_symbols(g, hunks);
    let (tests, callers) = dependants(g, &changed, hops)
        .into_iter()
        .filter(|(id, _)| g.nodes[id].file_type.as_deref() == Some("code"))
        .partition(|(id, _)| is_test(&g.nodes[id]));
    Impact {
        changed: changed.into_iter().collect(),
        callers,
        tests,
    }
}

fn push_rows(
    out: &mut Vec<String>,
    title: &str,
    rows: &[(String, usize)],
    g: &Graph,
    limit: usize,
) {
    out.push(title.to_string());
    if rows.is_empty() {
        out.push("  (none)".to_string());
    }
    for (id, hop) in rows.iter().take(limit) {
        out.push(format!("{hop:>5}  {}", fmt_node(&g.nodes[id], false)));
    }
    if rows.len() > limit {
        out.push(format!("  +{} more", rows.len() - limit));
    }
    out.push(String::new());
}

pub fn render(
    repo: &str,
    g: &Graph,
    freshness: &str,
    base: &str,
    diff: (&[Hunk], &[String]),
    limit: usize,
) -> String {
    let (hunks, new_files) = diff;
    if hunks.is_empty() && new_files.is_empty() {
        return format!("{repo}: no changes against {base}. {freshness}");
    }
    let files: BTreeSet<&str> = hunks.iter().map(|(f, _, _)| f.as_str()).collect();
    let imp = impact(g, hunks, IMPACT_HOPS);
    let mut out = vec![
        format!(
            "{repo}: changes against {base}: {} changed file(s), {} hunk(s), {} new file(s); {freshness}",
            files.len(),
            hunks.len(),
            new_files.len()
        ),
        String::new(),
        "changed symbols (* = touched by a hunk):".to_string(),
    ];
    if imp.changed.is_empty() {
        out.push(
            "  (none: the changed lines hold no graph symbol; is the graph stale?)".to_string(),
        );
    }
    for id in imp.changed.iter().take(limit) {
        out.push(format!("       {}", fmt_node(&g.nodes[id], true)));
    }
    if imp.changed.len() > limit {
        out.push(format!("  +{} more", imp.changed.len() - limit));
    }
    out.push(String::new());
    push_rows(
        &mut out,
        "dependants (hop: 1 = direct):",
        &imp.callers,
        g,
        limit,
    );
    push_rows(
        &mut out,
        "tests that reach the change (hop):",
        &imp.tests,
        g,
        limit,
    );
    if !new_files.is_empty() {
        let shown: Vec<&str> = new_files.iter().take(limit).map(String::as_str).collect();
        out.push(format!(
            "new files (not in the graph yet): {}",
            shown.join(", ")
        ));
    }
    out.join("\n").trim_end().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIFF: &str = "diff --git a/src/a.rs b/src/a.rs\n\
        index 1..2 100644\n\
        --- a/src/a.rs\n\
        +++ b/src/a.rs\n\
        @@ -12,2 +12,3 @@ fn a_fn()\n\
        -old\n\
        --- a removed SQL comment\n\
        +++ an added line that looks like a header\n\
        +new\n\
        @@ -40,0 +42 @@\n\
        +added\n\
        diff --git a/src/new.rs b/src/new.rs\n\
        new file mode 100644\n\
        --- /dev/null\n\
        +++ b/src/new.rs\n\
        @@ -0,0 +1,3 @@\n\
        +x\n";

    #[test]
    fn test_parse_diff_uses_old_side_and_lists_new_files() {
        let (hunks, new_files) = parse_diff(DIFF);
        assert_eq!(
            hunks,
            vec![
                ("src/a.rs".to_string(), 12, 13),
                ("src/a.rs".to_string(), 40, 40)
            ]
        );
        assert_eq!(new_files, vec!["src/new.rs".to_string()]);
        assert_eq!(parse_diff(""), (vec![], vec![]));
    }

    #[test]
    fn test_valid_ref_refuses_options_and_odd_characters() {
        for ok in [
            "HEAD",
            "main",
            "origin/main",
            "HEAD~3",
            "v2.11.2",
            "abc1234",
            "HEAD@{1}",
            "main^",
        ] {
            assert!(valid_ref(ok), "{ok}");
        }
        for bad in [
            "",
            "-p",
            "--output=x",
            "main;rm",
            "a b",
            "$(x)",
            &"a".repeat(201),
        ] {
            assert!(!valid_ref(bad), "{bad}");
        }
    }

    /// src/a.rs: a_fn at L10, helper at L30 (both touched by DIFF); b_fn calls a_fn; c_fn calls b_fn;
    /// d_fn calls c_fn (3 hops: out of range); test_a calls a_fn; notes.md (a document) references a_fn.
    const GRAPH: &str = r#"{
        "nodes": [
            {"id": "a", "label": "a_fn", "file_type": "code", "source_file": "src/a.rs", "source_location": "L10"},
            {"id": "h", "label": "helper", "file_type": "code", "source_file": "src/a.rs", "source_location": "L30"},
            {"id": "z", "label": "zed", "file_type": "code", "source_file": "src/a.rs", "source_location": "L90"},
            {"id": "b", "label": "b_fn", "file_type": "code", "source_file": "src/b.rs", "source_location": "L5"},
            {"id": "c", "label": "c_fn", "file_type": "code", "source_file": "src/c.rs", "source_location": "L5"},
            {"id": "d", "label": "d_fn", "file_type": "code", "source_file": "src/d.rs", "source_location": "L5"},
            {"id": "t", "label": "test_a", "file_type": "code", "source_file": "tests/a.rs", "source_location": "L3"},
            {"id": "m", "label": "notes.md", "file_type": "document", "source_file": "docs/notes.md"}
        ],
        "links": [
            {"source": "b", "target": "a", "relation": "calls"},
            {"source": "c", "target": "b", "relation": "calls"},
            {"source": "d", "target": "c", "relation": "calls"},
            {"source": "t", "target": "a", "relation": "calls"},
            {"source": "m", "target": "a", "relation": "references"},
            {"source": "a", "target": "z", "relation": "contains"}
        ]
    }"#;

    #[test]
    fn test_impact_maps_hunks_to_symbols_dependants_and_tests() {
        let g = Graph::from_json_str(GRAPH).unwrap();
        let (hunks, _) = parse_diff(DIFF);
        let imp = impact(&g, &hunks, IMPACT_HOPS);
        assert_eq!(imp.changed, vec!["a".to_string(), "h".to_string()]);
        assert_eq!(
            imp.callers,
            vec![("b".to_string(), 1), ("c".to_string(), 2)]
        );
        assert_eq!(imp.tests, vec![("t".to_string(), 1)]);
    }

    #[test]
    fn test_render_reports_counts_new_files_and_empty_diff() {
        let g = Graph::from_json_str(GRAPH).unwrap();
        let (hunks, new_files) = parse_diff(DIFF);
        let out = render(
            "demo",
            &g,
            "graph current",
            "HEAD",
            (&hunks, &new_files),
            10,
        );
        assert!(out.starts_with(
            "demo: changes against HEAD: 1 changed file(s), 2 hunk(s), 1 new file(s); graph current"
        ));
        assert!(out.contains("* a_fn  src/a.rs:10"));
        assert!(out.contains("tests that reach the change (hop):\n    1  - test_a"));
        assert!(out.ends_with("new files (not in the graph yet): src/new.rs"));
        assert!(!out.contains("d_fn") && !out.contains("notes.md"));
        assert_eq!(
            render("demo", &g, "graph current", "main", (&[], &[]), 10),
            "demo: no changes against main. graph current"
        );
    }
}
