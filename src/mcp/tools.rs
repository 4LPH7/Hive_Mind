use crate::common::{
    active_work_cell_matches, default_projects, est_tokens, frame_section, frame_vault_text,
    note_age, slugify, validate_slug,
};
use crate::graph::{fmt_node, repo_dir, Graph};
use crate::index::{parse_note, Index};
use crate::packer::{default_section_weight, pack, Section};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

/// Windows directory entries already carry mtimes. Group siblings to avoid opening each file.
/// Missing entries, symlinks and unreadable directories still use the regular metadata check.
fn changed_files(dir: &Path, manifest: &HashMap<String, Value>) -> Vec<String> {
    let mut by_dir: HashMap<_, Vec<_>> = HashMap::new();
    for rel in manifest.keys() {
        let path = dir.join(rel);
        by_dir
            .entry(path.parent().unwrap_or(dir).to_owned())
            .or_default()
            .push((rel, path));
    }
    let mut changed = Vec::new();
    for (parent, files) in by_dir {
        let mut listed = HashMap::new();
        if cfg!(windows) && files.len() > 1 {
            if let Ok(entries) = fs::read_dir(parent) {
                let mut wanted: HashSet<_> =
                    files.iter().filter_map(|(_, p)| p.file_name()).collect();
                for entry in entries.flatten() {
                    let name = entry.file_name();
                    if wanted.remove(name.as_os_str()) {
                        if let Ok(meta) = entry.metadata() {
                            if !meta.is_symlink() {
                                listed.insert(name, meta);
                            }
                        }
                        if wanted.is_empty() {
                            break;
                        }
                    }
                }
            }
        }
        for (rel, path) in files {
            let mtime = path
                .file_name()
                .and_then(|name| listed.remove(name))
                .or_else(|| fs::metadata(&path).ok())
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            let recorded = manifest[rel]
                .get("mtime")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            if mtime.is_none_or(|t| (t.as_secs_f64() - recorded).abs() > 1e-3) {
                changed.push(rel.clone());
            }
        }
    }
    changed.sort_unstable();
    changed
}

pub fn graph_freshness(dir: &Path, g: &Graph) -> String {
    let manifest_path = dir.join("graphify-out").join("manifest.json");
    if let Ok(manifest_text) = fs::read_to_string(&manifest_path) {
        if let Ok(val) = serde_json::from_str::<HashMap<String, Value>>(&manifest_text) {
            let changed = changed_files(dir, &val);
            if changed.is_empty() {
                let commit_short = g.commit.get(..8).unwrap_or(&g.commit);
                return format!(
                    "graph current (no tracked file changed since build at {})",
                    if commit_short.is_empty() {
                        "unknown commit"
                    } else {
                        commit_short
                    }
                );
            } else {
                let count = changed.len();
                let names = changed
                    .iter()
                    .take(5)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", ");
                let more = if count > 5 {
                    format!(" +{} more", count - 5)
                } else {
                    String::new()
                };
                return format!(
                    "graph STALE for {} file(s): {}{}; run `graphify update .` in {}",
                    count,
                    names,
                    more,
                    dir.display()
                );
            }
        }
    }
    let commit_short = g.commit.get(..8).unwrap_or(&g.commit);
    format!("graph built at {}", commit_short)
}

pub fn tool_graph(
    idx: &mut Index,
    repo: &str,
    query: &str,
    limit: usize,
    concise: bool,
) -> Result<String, String> {
    // Checked here, not in validate_tool_args: the schema can only mark `query` optional (other modes omit it).
    if query.trim().is_empty() {
        return Err(
            "mode neighbourhood needs a non-empty 'query'; for a whole-repo view use mode \
             architecture or impact"
                .to_string(),
        );
    }
    let (d, g) = load_graph(repo)?;
    Ok(
        render_graph(idx, &d, &g, query, limit, concise).unwrap_or_else(|| {
            let name = d.file_name().and_then(|f| f.to_str()).unwrap_or("repo");
            format!(
                "no symbols in {name} match {query:?}. {}",
                graph_freshness(&d, &g)
            )
        }),
    )
}

/// `hive_graph` with `mode: "architecture"`: hotspots, entry points, leaves, cycles and communities of the repo
/// graph; `scope` (whitespace-separated path prefixes, empty = whole repo) limits which symbols are listed.
pub fn tool_graph_architecture(repo: &str, scope: &str, limit: usize) -> Result<String, String> {
    let (d, g) = load_graph(repo)?;
    let repo_name = d.file_name().and_then(|f| f.to_str()).unwrap_or("repo");
    let scope: Vec<&str> = scope.split_whitespace().collect();
    Ok(crate::graph_arch::render(
        repo_name,
        &g,
        &graph_freshness(&d, &g),
        limit,
        &scope,
    ))
}

/// `hive_graph` with `mode: "impact"`: symbols the working tree's changes against `base` (default HEAD;
/// untracked files included) touch, their dependants and the tests that reach them. Reads git only.
pub fn tool_graph_impact(repo: &str, base: &str, limit: usize) -> Result<String, String> {
    let base = match base.trim() {
        "" => "HEAD",
        b => b,
    };
    if !crate::graph_impact::valid_ref(base) {
        return Err(format!(
            "query must be a git ref (letters, digits, ._/~^@{{}}-, not starting with -), got {base:?}"
        ));
    }
    let (d, g) = load_graph(repo)?;
    let changes = crate::graph_impact::gather(&d, base)?;
    let repo_name = d.file_name().and_then(|f| f.to_str()).unwrap_or("repo");
    Ok(crate::graph_impact::render(
        repo_name,
        &g,
        &graph_freshness(&d, &g),
        base,
        &changes,
        limit,
    ))
}

/// The repo folder for `repo` and its parsed graphify graph (cached while graph.json is unchanged).
fn load_graph(repo: &str) -> Result<(std::path::PathBuf, std::sync::Arc<Graph>), String> {
    let d = repo_dir(repo).ok_or_else(|| {
        format!(
            "no repo folder matching {:?} under {}",
            repo,
            default_projects().display()
        )
    })?;
    let graph_path = d.join("graphify-out").join("graph.json");
    if !graph_path.is_file() {
        return Err(format!(
            "{} has no graphify-out/graph.json; run `graphify update .` there",
            d.file_name().and_then(|f| f.to_str()).unwrap_or("repo")
        ));
    }
    let g = crate::graph::load_cached(&graph_path)?;
    Ok((d, g))
}

/// Context-pack code-graph section: the ranked neighbourhood for `task`, or one hint line when the graph is
/// missing or no symbol matches (the task is never echoed).
fn graph_section(
    idx: &mut Index,
    graph: Result<(std::path::PathBuf, std::sync::Arc<Graph>), String>,
    task: &str,
) -> String {
    match graph {
        Err(_) => {
            "code graph: none for this project (no repo with graphify-out/graph.json)".to_string()
        }
        Ok((d, g)) => match render_graph(idx, &d, &g, task, 12, false) {
            Some(text) => format!(
                "## code graph for this task\n{}",
                frame_vault_text("graphify graph", &text)
            ),
            None => "code graph: no symbol matches this task".to_string(),
        },
    }
}

fn render_graph(
    idx: &mut Index,
    d: &Path,
    g: &Graph,
    query: &str,
    limit: usize,
    concise: bool,
) -> Option<String> {
    let (ranked, edges) = g.query(query, limit);
    if ranked.is_empty() {
        return None;
    }
    let freshness = graph_freshness(d, g);
    let repo_name = d.file_name().and_then(|f| f.to_str()).unwrap_or("repo");
    let mut lines = vec![
        format!(
            "{}: {} nodes, {}. * = matched seed",
            repo_name,
            g.nodes.len(),
            freshness
        ),
        String::new(),
    ];

    if concise {
        // DETAIL-01: no community tags, edges or vault notes (labels are whitespace-collapsed by fmt_node)
        for (nid, _, is_seed) in &ranked {
            let line = fmt_node(&g.nodes[nid], *is_seed);
            lines.push(match line.rsplit_once("  [") {
                Some((head, _)) => head.to_string(),
                None => line,
            });
        }
        return Some(lines.join("\n"));
    }

    for (nid, _, is_seed) in &ranked {
        lines.push(fmt_node(&g.nodes[nid], *is_seed));
    }

    if !edges.is_empty() {
        lines.push(String::new());
        lines.push("edges among these:".to_string());
        for (a, rel, b) in edges.iter().take(25) {
            let label_a = g.nodes[a].label.as_deref().unwrap_or(a);
            let label_b = g.nodes[b].label.as_deref().unwrap_or(b);
            lines.push(format!("  {} -{}-> {}", label_a, rel, label_b));
        }
    }

    let mut stems = HashSet::new();
    for (nid, _, _) in ranked.iter().take(6) {
        if let Some(src) = &g.nodes[nid].source_file {
            if let Some(stem) = Path::new(src).file_stem().and_then(|f| f.to_str()) {
                if !stem.is_empty() {
                    stems.insert(stem.to_string());
                }
            }
        }
    }

    if !stems.is_empty() {
        let stem_query = stems.into_iter().collect::<Vec<_>>().join(" ");
        let slug = slugify(repo_name);
        if let Ok(hits) = idx.search(&stem_query, &slug, 8, "project") {
            let notes: Vec<_> = hits
                .into_iter()
                .filter(|h| h.project == slug && !h.path.starts_with("codices/"))
                .take(4)
                .collect();
            if !notes.is_empty() {
                lines.push(String::new());
                lines.push("vault notes about these files:".to_string());
                for h in notes {
                    lines.push(format!("  {} - {}", h.path, h.title));
                }
            }
        }
    }

    Some(lines.join("\n"))
}

/// `rewrites`: keyword rewordings of `task`, fused with it for the task-notes search (as in `hive_search`).
pub fn tool_context(
    idx: &mut Index,
    project: &str,
    task: &str,
    rewrites: &[String],
    budget: usize,
    handoff: &str,
) -> Result<String, String> {
    let t0 = std::time::Instant::now();
    let slug = validate_slug(project)?;
    if !handoff.is_empty() {
        // HAND-01: a receiving agent asked for one envelope; return only that
        let view = crate::codex::handoff_view(&idx.vault, &slug, handoff, budget)?;
        let _ = crate::ledger::record(
            &crate::ledger::default_ledger_path(),
            "context",
            &slug,
            &format!("handoff {handoff}"),
            &[format!("codices/{slug}/{handoff}.md")],
            &[],
            t0.elapsed().as_secs_f64() * 1000.0,
            None,
            None,
        );
        return Ok(view);
    }

    // 1. Memory parts that are never cut: active-work row and the compact ADR list
    let active_work_text = idx.note("_meta/active-work.md");
    let mut active_row = String::new();
    for line in active_work_text.lines() {
        if line.starts_with('|') {
            let cells: Vec<&str> = line.split('|').map(|c| c.trim()).collect();
            if cells.len() > 1 && active_work_cell_matches(cells[1], &slug) {
                active_row = line.to_string();
                break;
            }
        }
    }
    // F1: every vault-derived part is quoted under an untrusted header; hive's own headings stay outside
    let active_part = if active_row.is_empty() {
        String::new()
    } else {
        format!(
            "active-work:\n{}",
            frame_vault_text("_meta/active-work.md", &active_row)
        )
    };
    let adrs = idx.by_project(&slug, "adr").map(|rows| adr_list(&rows));
    let adr_part = match adrs {
        Ok(list) if list.is_empty() => String::new(),
        Ok(list) => {
            let origin = format!("projects/{slug}/adrs");
            format!("## ADRs\n{}", frame_vault_text(&origin, &list))
        }
        Err(e) => format!("## ADRs\n(not listed: {e})"),
    };

    // If even the most generous allowance overflows, only protected memory can be returned.
    let mem_rel = format!("projects/{slug}/_memory.md");
    let memory_text = idx.note(&mem_rel);
    let (meta, _, body) = parse_note(&memory_text);
    let age = note_age(meta.get("updated").map(|s| s.as_str()).unwrap_or(""));
    let join = |parts: &[&str]| {
        parts
            .iter()
            .filter(|p| !p.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("\n\n")
    };
    let none = crate::note::missing_memory(&idx.vault, &slug);
    let memory = |allow| {
        if memory_text.is_empty() {
            return join(&[&active_part, &format!("## {mem_rel}\n{none}"), &adr_part]);
        }
        crate::packer::fit_blocks(&body, allow, |kept| {
            let framed = crate::common::frame_untrusted(&mem_rel, &meta, kept);
            let mem = format!("## {mem_rel} ({age})\n{framed}");
            join(&[&active_part, &mem, &adr_part])
        })
    };
    let mut memory_section = memory(budget);
    let mut used = est_tokens(&memory_section);
    if used > budget {
        return Ok(memory_section);
    }

    // The same task vocabulary reaches lessons, live signals and sealed session notes.
    let focus = crate::fusion::phrasings(task, rewrites).join(" ");
    let mut scopes = vec!["global".to_string()];
    if slug != "global" {
        scopes.push(slug.clone());
    }
    let rows = crate::ace::select(
        &idx.vault,
        &crate::ledger::default_ledger_path(),
        &scopes,
        &focus,
        crate::ace::INJECT_LIMIT,
    );
    let playbook_section = playbook_part(&rows);

    // 3. Task notes & code graph
    let mut task_notes_section = String::new();
    let mut code_graph_section = String::new();

    if !task.is_empty() {
        let found = crate::fusion::search_multi(idx, task, rewrites, &slug, 6, "project");
        if let Err(e) = &found {
            task_notes_section = format!("## notes for this task\n(not searched: {e})");
        }
        if let Ok(hits) = found {
            let filtered: Vec<_> = hits
                .into_iter()
                .filter(|h| {
                    // Session notes enter only via the integrity and status checks below, lessons only via
                    // the playbook section, which labels unverified ones.
                    !h.path.starts_with("codices/")
                        && !h.path.ends_with("/_memory.md")
                        && !h.path.ends_with("/playbook.md")
                        && (h.project == slug || h.project.is_empty() || h.project == "global")
                })
                .collect();
            if !filtered.is_empty() {
                let note_lines: Vec<String> = filtered
                    .into_iter()
                    .map(|h| {
                        format!(
                            "- {} ({}, age {}): {}",
                            h.path,
                            h.agent,
                            note_age(&h.updated),
                            h.snippet
                        )
                    })
                    .collect();
                task_notes_section = format!(
                    "## notes for this task\n{}",
                    frame_vault_text("vault search", &note_lines.join("\n"))
                );
            }
        }

        code_graph_section = graph_section(idx, load_graph(&slug), task);
    }

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0);
    let traces_section = match crate::trace::active(&idx.conn, &slug, now) {
        // GOV-02: quarantined traces never reach agents
        Ok(items) => crate::trace::context_section(
            &crate::trace::visible_traces(&crate::governance::load_rules(&idx.vault), items),
            &focus,
        ),
        Err(e) => {
            eprintln!("hive: traces skipped: {e}");
            String::new()
        }
    };
    // CODEX-03: codex dead ends / open threads share the traces slice
    let codex_notes = crate::codex::context_section(&idx.vault, &slug, &focus);
    let traces_section = [
        frame_section(&traces_section, "trace log"),
        frame_section(&codex_notes, &format!("codices/{slug}")),
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join("\n\n");

    let others = [
        Section {
            name: "playbook",
            text: &playbook_section,
            weight: default_section_weight("playbook"),
        },
        Section {
            name: "traces",
            text: &traces_section,
            weight: default_section_weight("traces"),
        },
        Section {
            name: "task_notes",
            text: &task_notes_section,
            weight: default_section_weight("task_notes"),
        },
        Section {
            name: "code_graph",
            text: &code_graph_section,
            weight: default_section_weight("code_graph"),
        },
    ];

    let allow = crate::packer::memory_allowance(budget, &others);
    if used > allow {
        memory_section = memory(allow);
        used = est_tokens(&memory_section);
    }
    let rest = pack(&others, budget.saturating_sub(used + 1));
    let refs = shown_lessons(&rows, &rest);
    if !refs.is_empty() {
        let _ = crate::ledger::record(
            &crate::ledger::default_ledger_path(),
            "context",
            &slug,
            task,
            &[],
            &refs,
            t0.elapsed().as_secs_f64() * 1000.0,
            None,
            None,
        );
    }
    Ok(join(&[&memory_section, &rest]))
}

/// Only complete lessons in the leading playbook count. Other vault sections can mention the same ids.
fn shown_lessons(rows: &[(String, String, crate::ace::Bullet)], packed: &str) -> Vec<String> {
    let mut lines = packed.lines();
    if lines.next() != Some(PLAYBOOK_HEADING) {
        return Vec::new();
    }
    lines.next(); // untrusted-text header
    rows.iter()
        .take_while(|row| {
            playbook_part(std::slice::from_ref(*row))
                .lines()
                .skip(2)
                .all(|line| lines.next() == Some(line))
        })
        .map(|(scope, _, b)| crate::ledger::scoped_ref(scope, &b.id))
        .collect()
}

const PLAYBOOK_HEADING: &str = "## Playbook (cite used ids for hive-ace)";

/// The context pack's playbook part: selected bullets under hive's heading; empty when none were selected.
fn playbook_part(rows: &[(String, String, crate::ace::Bullet)]) -> String {
    if rows.is_empty() {
        return String::new();
    }
    format!(
        "{PLAYBOOK_HEADING}\n{}",
        frame_vault_text("playbooks", &crate::ace::format_rows(rows))
    )
}

/// A repo's folder name, its graph's built-at commit (None when it has no graph) and its HEAD sha.
pub type RepoGraph = (String, Option<String>, String);

/// Graph coverage of the projects in `_meta/active-work.md`, one line each; `resolve` maps a project slug to
/// its repo (None for vault-only projects, which are skipped). Commits compare by prefix (short vs full sha).
pub fn graph_coverage(
    active_work: &str,
    resolve: impl Fn(&str) -> Option<RepoGraph>,
) -> Vec<String> {
    let mut out = Vec::new();
    for line in active_work.lines().filter(|l| l.starts_with('|')) {
        let cell = line.split('|').nth(1).unwrap_or("").trim();
        let cell = cell.trim_matches(|c| c == '[' || c == ']').trim();
        let cell = cell.strip_prefix("projects/").unwrap_or(cell);
        let slug = slugify(cell.split('/').next().unwrap_or(cell));
        if slug.is_empty() || slug == "project" || slug.starts_with('-') {
            continue;
        }
        let Some((name, built, head)) = resolve(&slug) else {
            continue;
        };
        let short = |c: &str| c.chars().take(8).collect::<String>();
        out.push(match built {
            None => format!("graph {name}: missing (run `graphify update .` there)"),
            Some(c) if c.is_empty() || head.is_empty() => {
                format!("graph {name}: present, commit unknown")
            }
            Some(c) if c.starts_with(&head) || head.starts_with(&c) => {
                format!("graph {name}: current (built at {} = HEAD)", short(&c))
            }
            Some(c) => format!("graph {name}: STALE (built at {}, HEAD {head})", short(&c)),
        });
    }
    out
}

/// `graph_coverage` resolver for real repos: `repo_dir`, its graph.json commit and `git rev-parse` HEAD.
pub fn resolve_repo_graph(slug: &str) -> Option<RepoGraph> {
    let d = repo_dir(slug)?;
    let name = d.file_name()?.to_string_lossy().to_string();
    let built = crate::graph::graph_commit(&d.join("graphify-out").join("graph.json"));
    Some((name, built, crate::ledger::repo_head(&d)))
}

/// 1-based line of the first body line (after any frontmatter) holding a word that starts with a query
/// content word; 1 when none does. A display locator only: it never affects ranking.
pub fn hit_line(text: &str, query: &str) -> usize {
    let all = crate::tokens::alnum_words(query, 2);
    let content: Vec<&String> = all
        .iter()
        .filter(|w| !crate::tokens::is_stopword(w))
        .collect();
    let terms = if content.is_empty() {
        all.iter().collect()
    } else {
        content
    };
    let lines: Vec<&str> = text.lines().collect();
    let body_start = if lines.first().map(|l| l.trim()) == Some("---") {
        lines
            .iter()
            .skip(1)
            .position(|l| l.trim() == "---")
            .map_or(0, |i| i + 2)
    } else {
        0
    };
    lines
        .iter()
        .enumerate()
        .skip(body_start)
        .find(|(_, l)| {
            crate::tokens::alnum_words(l, 1)
                .iter()
                .any(|w| terms.iter().any(|t| w.starts_with(t.as_str())))
        })
        .map_or(1, |(i, _)| i + 1)
}

/// hive_search concise rows: `- path:line (type) title`.
pub fn search_concise(idx: &Index, hits: &[crate::index::Hit], query: &str) -> String {
    hits.iter()
        .map(|h| {
            let title: String = h.title.chars().take(80).collect();
            let line = hit_line(&idx.note(&h.path), query);
            format!("- {}:{} ({}) {}", h.path, line, h.r#type, title)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `- 0007 Title` for an ADR; a title that already starts with its id is not prefixed twice.
fn adr_line(path: &str, title: &str) -> String {
    let id = adr_id(path);
    let rest = title
        .strip_prefix(id)
        .map(|r| r.trim_start_matches([' ', '-', ':', '.']))
        .unwrap_or(title);
    format!("- {id} {rest}")
}

const MAX_ADR_LINES: usize = 20;

/// The ADRs still in force, at most the newest MAX_ADR_LINES: a replaced decision must not read as current, and a
/// long list pushed the project memory out of the budget. `rows` are (path, title, status, updated) by path.
fn adr_list(rows: &[(String, String, String, String)]) -> String {
    let live: Vec<_> = rows
        .iter()
        .filter(|r| !matches!(r.2.as_str(), "superseded" | "archived"))
        .collect();
    let older = live.len().saturating_sub(MAX_ADR_LINES);
    let mut lines: Vec<String> = live[older..].iter().map(|r| adr_line(&r.0, &r.1)).collect();
    if older > 0 {
        lines.push(format!(
            "({older} older ADRs not listed; hive_search finds them)"
        ));
    }
    lines.join("\n")
}

/// `0007` for `projects/x/adrs/0007-some-title.md`; the file stem when it has no leading number.
fn adr_id(path: &str) -> &str {
    let stem = Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(path);
    stem.split('-').next().unwrap_or(stem)
}

/// Fixed install hint: the untrusted task is never interpolated into a command line.
const REMOTE_INSTALL_HINT: &str =
    "hive does not install remote skills: review a candidate's source, then install it yourself";
/// Why `--auto-install true` installs nothing (security review of 2.11.2): the pinned skills CLI ignores
/// `--dest`, so `skills add` would write into the agents' skill folders before hive could audit anything.
const INSTALL_REFUSED: &str =
    "--auto-install true is refused: the pinned skills CLI ignores --dest, \
    so hive cannot audit a skill before it is written";

/// Top remote candidates and the install hint. The task is not echoed back.
fn remote_candidates_text(candidates: &[crate::skill::RemoteSkillCandidate]) -> String {
    let mut lines = vec!["No matching local skill. Top remote candidates:".to_string()];
    for c in candidates.iter().take(3) {
        lines.push(format!(
            "- `{}` ({} stars): {}",
            c.package_name, c.stars, c.description
        ));
    }
    lines.push(format!("\n{REMOTE_INSTALL_HINT}"));
    lines.join("\n")
}

pub fn tool_skill(task: &str, auto_install: bool, scope: &str) -> Result<String, String> {
    let t0 = std::time::Instant::now();
    let task_str = task.trim();
    if task_str.is_empty() {
        return Ok("task description cannot be empty".to_string());
    }

    let skills = crate::skill::scan_skills(None);
    let match_res = crate::skill::match_skill(task_str, &skills, 0.65);
    let dur_ms = t0.elapsed().as_secs_f64() * 1000.0;

    if match_res.is_match {
        if let Some(s) = match_res.skill {
            let p = Path::new(&s.path);
            let folder = p.parent().unwrap_or(p);
            if let Some(why) = crate::skill::hidden_text(folder) {
                return Err(format!("skill {:?} refused: {why}", s.name));
            }
            let mut ctx = crate::skill::load_skill_context(p);
            if let Some(why) = crate::skill::risky_text(folder) {
                ctx = format!("> [!WARNING] {why}. Check it before you follow this skill.\n{ctx}");
            }
            let _ = crate::ledger::record(
                &crate::ledger::default_ledger_path(),
                "skill",
                &s.name,
                task_str,
                std::slice::from_ref(&s.path),
                &[],
                dur_ms,
                None,
                None,
            );
            return Ok(ctx);
        }
    }

    if scope == "all" {
        let candidates = crate::skill::find_remote_skills(task_str);
        if !candidates.is_empty() {
            let dur_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let _ = crate::ledger::record(
                &crate::ledger::default_ledger_path(),
                "skill",
                "",
                task_str,
                &[],
                &[],
                dur_ms,
                None,
                None,
            );
            let text = remote_candidates_text(&candidates);
            return Ok(if auto_install {
                format!("{text}\n{INSTALL_REFUSED}")
            } else {
                text
            });
        }
    }

    let dur_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let _ = crate::ledger::record(
        &crate::ledger::default_ledger_path(),
        "skill",
        "",
        task_str,
        &[],
        &[],
        dur_ms,
        None,
        None,
    );
    Ok(if scope == "all" {
        format!("no local or remote skills found matching task: {task_str:?}")
    } else {
        format!("no local skill matches task: {task_str:?} (hive skill --scope all in a terminal also asks the public registry)")
    })
}

#[cfg(test)]
#[path = "tools_tests.rs"]
mod tests;
