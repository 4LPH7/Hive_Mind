//! Change impact for `hive_graph` with `mode: "impact"`: the graph symbols that the working tree's changes against
//! a git ref touch (untracked files included), the code that depends on them (up to IMPACT_HOPS) and the tests
//! that reach them. Hunks use the diff's old-side line numbers, which match a graph built at or near that ref;
//! symbol ends come from the ref's own file text (`graph_span`), since graphify records start lines only.

use crate::graph::{fmt_node, Graph, Node};
use crate::graph_arch::{is_test, is_vendored, DEP_RELS};
use crate::graph_span::block_end;
use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::Path;
use std::time::Duration;

/// Dependency hops followed back from a changed symbol.
pub const IMPACT_HOPS: usize = 2;
/// Longest git ref accepted as the base of the diff.
const MAX_REF_CHARS: usize = 200;
/// Longest one git call may run.
const GIT_TIMEOUT: Duration = Duration::from_secs(20);
/// Changed files whose old text is read for end lines; past this, files fall back to start lines only.
const MAX_SOURCE_FILES: usize = 500;
/// Old files larger than this are not read (they fall back to start lines).
const MAX_SOURCE_BYTES: usize = 2 * 1024 * 1024;
/// Untracked files taken from `git ls-files`.
const MAX_UNTRACKED: usize = 10_000;

/// Changed old-side lines `lo..=hi` of a repo-relative file, 1-based. A pure insertion after line `a` is the
/// empty range `(a + 1, a)`: it touches a symbol only when inserted strictly inside it.
pub type Hunk = (String, usize, usize);

/// What impact mode reads from git.
#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    pub hunks: Vec<Hunk>,
    /// Files the diff adds, then untracked files that are neither ignored nor generated/vendored.
    pub new_files: Vec<String>,
    /// Text of each changed file at the base ref, keyed by path (absent: unreadable, too big or past the cap).
    pub sources: HashMap<String, String>,
}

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

/// `-a,b` of a hunk header: lines a..=a+b-1, or the empty range after line a for a pure insertion (b = 0).
fn old_range(header: &str) -> Option<(usize, usize)> {
    let old = header.strip_prefix("@@ -")?.split(' ').next()?;
    let (start, count) = match old.split_once(',') {
        Some((s, c)) => (s.parse::<usize>().ok()?, c.parse::<usize>().ok()?),
        None => (old.parse::<usize>().ok()?, 1),
    };
    Some(if count == 0 {
        (start + 1, start)
    } else {
        (start, start + count - 1)
    })
}

/// Old-side hunks of a `git diff -U0 --src-prefix=a/ --dst-prefix=b/` text, and the files it adds.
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

/// `git cat-file --batch` output for `paths`, in order: `<oid> <type> <size>\n<bytes>\n` per object, or a
/// `<request> missing|ambiguous` line. Blobs over MAX_SOURCE_BYTES are skipped.
fn parse_batch(out: &[u8], paths: &[&str]) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let mut pos = 0;
    for path in paths {
        let Some(nl) = out[pos.min(out.len())..].iter().position(|&b| b == b'\n') else {
            break;
        };
        let header = String::from_utf8_lossy(&out[pos..pos + nl]).into_owned();
        pos += nl + 1;
        if header.ends_with(" missing") || header.ends_with(" ambiguous") {
            continue;
        }
        let mut parts = header.rsplitn(3, ' ');
        let (Some(size), Some(kind)) = (parts.next(), parts.next()) else {
            break;
        };
        let Ok(size) = size.parse::<usize>() else {
            break;
        };
        let end = (pos + size).min(out.len());
        if kind == "blob" && size <= MAX_SOURCE_BYTES {
            map.insert(
                (*path).to_string(),
                String::from_utf8_lossy(&out[pos..end]).into_owned(),
            );
        }
        pos = end + 1;
    }
    map
}

/// Reads the diff against `base`, the untracked files and the old text of every changed file (one
/// `git cat-file --batch`). git runs with external diff, textconv and fsmonitor off: a repo's config runs nothing.
pub fn gather(dir: &Path, base: &str) -> Result<Changes, String> {
    let git = |args: &[&str], input| crate::git_read::git_output(dir, args, input, GIT_TIMEOUT);
    let diff = git(
        &[
            "diff",
            "-U0",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            base,
            "--",
        ],
        None,
    )?;
    let (hunks, mut new_files) = parse_diff(&String::from_utf8_lossy(&diff));
    let untracked = git(&["ls-files", "--others", "--exclude-standard", "-z"], None)?;
    let mut seen: HashSet<String> = new_files.iter().cloned().collect();
    for path in String::from_utf8_lossy(&untracked)
        .split('\0')
        .filter(|p| !p.is_empty() && !is_vendored(p))
        .take(MAX_UNTRACKED)
    {
        if seen.insert(path.to_string()) {
            new_files.push(path.to_string());
        }
    }
    let files: BTreeSet<&str> = hunks.iter().map(|(f, _, _)| f.as_str()).collect();
    let paths: Vec<&str> = files
        .into_iter()
        .filter(|p| !p.contains('\n'))
        .take(MAX_SOURCE_FILES)
        .collect();
    let sources = if paths.is_empty() {
        HashMap::new()
    } else {
        let input: String = paths.iter().map(|p| format!("{base}:{p}\n")).collect();
        let out = git(&["cat-file", "--batch"], Some(input.into_bytes()))?;
        parse_batch(&out, &paths)
    };
    Ok(Changes {
        hunks,
        new_files,
        sources,
    })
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

/// A symbol's lines `start..=end` in its file.
struct Span<'a> {
    id: &'a str,
    start: usize,
    end: usize,
}

/// One file's graph nodes: the file node itself (label = file name) and its symbols with their spans.
#[derive(Default)]
struct FileNodes<'a> {
    file_node: Option<&'a str>,
    spans: Vec<Span<'a>>,
}

/// A file's own node and its symbols as (start line, id), before end lines are known.
type RawFile<'a> = (Option<&'a str>, Vec<(usize, &'a str)>);

fn is_file_node(n: &Node, file: &str) -> bool {
    n.label.as_deref() == Some(file.rsplit('/').next().unwrap_or(file))
}

/// Code nodes per file. A symbol ends where its block ends in the old text; without that text, or in a language
/// `graph_span` cannot read, it ends before the next symbol starts (the last one at the end of the file).
fn files<'a>(g: &'a Graph, sources: &HashMap<String, String>) -> HashMap<String, FileNodes<'a>> {
    let mut by_file: HashMap<String, RawFile> = HashMap::new();
    for (id, n) in &g.nodes {
        if n.file_type.as_deref() != Some("code") {
            continue;
        }
        let Some(file) = n.source_file.as_deref().filter(|f| !f.is_empty()) else {
            continue;
        };
        let file = file.replace('\\', "/");
        let entry = by_file.entry(file.clone()).or_default();
        if is_file_node(n, &file) {
            entry.0 = Some(id);
        } else if let Some(line) = start_line(n.source_location.as_deref()) {
            entry.1.push((line, id));
        }
    }
    by_file
        .into_iter()
        .map(|(file, (file_node, mut starts))| {
            starts.sort_unstable();
            let lines: Option<Vec<&str>> = sources.get(&file).map(|t| t.lines().collect());
            let ext = file.rsplit_once('.').map_or("", |(_, e)| e);
            let spans = starts
                .iter()
                .map(|&(start, id)| {
                    let next = starts.iter().map(|s| s.0).find(|&s| s > start);
                    let fallback = next.map_or(usize::MAX, |n| n - 1);
                    let end = lines
                        .as_deref()
                        .and_then(|ls| block_end(ls, start, ext))
                        .unwrap_or(fallback)
                        .max(start);
                    Span { id, start, end }
                })
                .collect();
            (file, FileNodes { file_node, spans })
        })
        .collect()
}

/// What a set of changes touches.
#[derive(Debug, Default, PartialEq)]
pub struct Impact {
    /// Changed symbol ids, sorted.
    pub changed: Vec<String>,
    /// Dependants and the tests among them, as (id, hop).
    pub callers: Vec<(String, usize)>,
    pub tests: Vec<(String, usize)>,
    /// Files with edits outside every symbol (imports, module constants, code between functions).
    pub module_level: Vec<String>,
    /// Changed files that have no code node in the graph.
    pub unmapped: Vec<String>,
}

/// True when hunk `lo..=hi` changes a line of `s` that none of its nested `children` own. An insertion (the empty
/// range `(a + 1, a)`) counts when it lands inside `s` but outside every child.
fn edits_own_lines(s: &Span, children: &[&&Span], lo: usize, hi: usize) -> bool {
    if lo > hi {
        return !children.iter().any(|c| c.start <= hi && lo <= c.end);
    }
    let (from, to) = (lo.max(s.start), hi.min(s.end));
    let mut covered: Vec<(usize, usize)> = children
        .iter()
        .map(|c| (c.start.max(from), c.end.min(to)))
        .filter(|(a, b)| a <= b)
        .collect();
    covered.sort_unstable();
    let mut next = from;
    for (a, b) in covered {
        if a > next {
            return true;
        }
        next = next.max(b + 1);
    }
    next <= to
}

/// Symbols a hunk touches: each overlapping span whose own lines (outside its nested symbols) it edits, so an
/// edit inside a method charges the method and not its impl or class. No overlap: the edit is module-level and
/// charges the file node.
fn touch(fnodes: &FileNodes, lo: usize, hi: usize, changed: &mut BTreeSet<String>) -> bool {
    let hits: Vec<&Span> = fnodes
        .spans
        .iter()
        .filter(|s| s.start <= hi && lo <= s.end)
        .collect();
    let mut any = false;
    for s in &hits {
        let children: Vec<&&Span> = hits
            .iter()
            .filter(|o| {
                (o.start, o.end) != (s.start, s.end) && o.start >= s.start && o.end <= s.end
            })
            .collect();
        if edits_own_lines(s, &children, lo, hi) {
            changed.insert(s.id.to_string());
            any = true;
        }
    }
    if !any {
        if let Some(f) = fnodes.file_node {
            changed.insert(f.to_string());
        }
    }
    any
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

pub fn impact(g: &Graph, changes: &Changes, hops: usize) -> Impact {
    let by_file = files(g, &changes.sources);
    let mut changed = BTreeSet::new();
    let mut module_level = BTreeSet::new();
    let mut unmapped = BTreeSet::new();
    for (file, lo, hi) in &changes.hunks {
        match by_file.get(file) {
            Some(fnodes) => {
                if !touch(fnodes, *lo, *hi, &mut changed) {
                    module_level.insert(file.clone());
                }
            }
            None => {
                unmapped.insert(file.clone());
            }
        }
    }
    // A new file the graph already holds (built after it was written): all its code is new.
    for fnodes in changes.new_files.iter().filter_map(|f| by_file.get(f)) {
        changed.extend(fnodes.file_node.map(str::to_string));
        changed.extend(fnodes.spans.iter().map(|s| s.id.to_string()));
    }
    let (tests, callers) = dependants(g, &changed, hops)
        .into_iter()
        .filter(|(id, _)| g.nodes[id].file_type.as_deref() == Some("code"))
        .partition(|(id, _)| is_test(&g.nodes[id]));
    Impact {
        changed: changed.into_iter().collect(),
        callers,
        tests,
        module_level: module_level.into_iter().collect(),
        unmapped: unmapped.into_iter().collect(),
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

/// "title: a, b +N more" for a non-empty list.
fn push_names(out: &mut Vec<String>, title: &str, names: &[String], limit: usize) {
    if names.is_empty() {
        return;
    }
    let shown: Vec<&str> = names.iter().take(limit).map(String::as_str).collect();
    let more = names.len().saturating_sub(limit);
    let tail = if more > 0 {
        format!(" +{more} more")
    } else {
        String::new()
    };
    out.push(format!("{title}: {}{tail}", shown.join(", ")));
}

pub fn render(
    repo: &str,
    g: &Graph,
    freshness: &str,
    base: &str,
    changes: &Changes,
    limit: usize,
) -> String {
    if changes.hunks.is_empty() && changes.new_files.is_empty() {
        return format!("{repo}: no changes against {base}. {freshness}");
    }
    let files: BTreeSet<&str> = changes.hunks.iter().map(|(f, _, _)| f.as_str()).collect();
    let imp = impact(g, changes, IMPACT_HOPS);
    let mut out = vec![
        format!(
            "{repo}: changes against {base}: {} changed file(s), {} hunk(s), {} new or untracked file(s); {freshness}",
            files.len(),
            changes.hunks.len(),
            changes.new_files.len()
        ),
        String::new(),
        "changed symbols (* = touched):".to_string(),
    ];
    if imp.changed.is_empty() {
        out.push(
            "  (none: no changed line is inside a graph symbol; is the graph stale?)".to_string(),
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
    push_names(
        &mut out,
        "module-level edits (outside any symbol) in",
        &imp.module_level,
        limit,
    );
    push_names(
        &mut out,
        "changed files with no graph symbols",
        &imp.unmapped,
        limit,
    );
    push_names(
        &mut out,
        "new or untracked files",
        &changes.new_files,
        limit,
    );
    out.join("\n").trim_end().to_string()
}

#[cfg(test)]
#[path = "graph_impact_tests.rs"]
mod tests;
