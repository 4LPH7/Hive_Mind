use crate::common::{active_work_cell_matches, default_projects, note_age, slugify, validate_slug};
use crate::graph::{fmt_node, repo_dir, Graph};
use crate::index::{parse_note, Index};
use crate::packer::{default_section_weight, pack, Section};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

pub fn graph_freshness(dir: &Path, g: &Graph) -> String {
    let manifest_path = dir.join("graphify-out").join("manifest.json");
    if let Ok(manifest_text) = fs::read_to_string(&manifest_path) {
        if let Ok(val) = serde_json::from_str::<HashMap<String, Value>>(&manifest_text) {
            let mut changed = Vec::new();
            for (rel, info) in val {
                let target_file = dir.join(&rel);
                if let Ok(meta) = fs::metadata(&target_file) {
                    let dur = meta
                        .modified()
                        .unwrap_or(std::time::SystemTime::UNIX_EPOCH)
                        .duration_since(std::time::SystemTime::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs_f64();
                    let recorded_mtime = info.get("mtime").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    if (dur - recorded_mtime).abs() > 1e-3 {
                        changed.push(rel);
                    }
                } else {
                    changed.push(rel);
                }
            }
            if changed.is_empty() {
                let commit_short = if g.commit.len() >= 8 {
                    &g.commit[..8]
                } else {
                    &g.commit
                };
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
    let commit_short = if g.commit.len() >= 8 {
        &g.commit[..8]
    } else {
        &g.commit
    };
    format!("graph built at {}", commit_short)
}

pub fn tool_graph(
    idx: &mut Index,
    repo: &str,
    query: &str,
    limit: usize,
    concise: bool,
) -> Result<String, String> {
    let (d, g) = load_graph(repo)?;
    Ok(render_graph(idx, &d, &g, query, limit, concise))
}

/// The repo folder for `repo` and its parsed graphify graph.
fn load_graph(repo: &str) -> Result<(std::path::PathBuf, Graph), String> {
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
    let graph_str = fs::read_to_string(&graph_path).map_err(|e| e.to_string())?;
    Ok((d, Graph::from_json_str(&graph_str)?))
}

/// Context-pack code-graph section: the ranked neighbourhood for `task`, or one hint line when the graph is
/// missing or no symbol matches (the task is never echoed).
fn graph_section(
    idx: &mut Index,
    graph: Result<(std::path::PathBuf, Graph), String>,
    task: &str,
) -> String {
    match graph {
        Err(_) => {
            "code graph: none for this project (no repo with graphify-out/graph.json)".to_string()
        }
        Ok((_, g)) if g.seeds(task, 6).is_empty() => {
            "code graph: no symbol matches this task".to_string()
        }
        Ok((d, g)) => format!(
            "## code graph for this task\n{}",
            render_graph(idx, &d, &g, task, 12, false)
        ),
    }
}

fn render_graph(
    idx: &mut Index,
    d: &Path,
    g: &Graph,
    query: &str,
    limit: usize,
    concise: bool,
) -> String {
    let (ranked, edges) = g.query(query, limit);
    let freshness = graph_freshness(d, g);
    let repo_name = d.file_name().and_then(|f| f.to_str()).unwrap_or("repo");

    if ranked.is_empty() {
        return format!(
            "no symbols in {} match {:?}. {}",
            repo_name, query, freshness
        );
    }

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
        return lines.join("\n");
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
                .filter(|h| h.project == slug)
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

    lines.join("\n")
}

pub fn tool_context(
    idx: &mut Index,
    project: &str,
    task: &str,
    budget: usize,
    handoff: &str,
) -> Result<String, String> {
    let slug = validate_slug(project)?;
    if !handoff.is_empty() {
        // HAND-01: a receiving agent asked for one envelope; return only that
        let t0 = std::time::Instant::now();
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
    let active_part = if active_row.is_empty() {
        String::new()
    } else {
        format!("active-work: {}", active_row)
    };
    let adr_part = match idx.by_project(&slug, "adr") {
        Ok(adrs) if !adrs.is_empty() => {
            let adr_lines: Vec<String> = adrs
                .into_iter()
                .map(|(p, t, _, _)| adr_line(&p, &t))
                .collect();
            format!("## ADRs\n{}", adr_lines.join("\n"))
        }
        _ => String::new(),
    };

    // 2. Playbook Section
    let mut playbook_section = String::new();
    let mut scopes = vec!["global".to_string()];
    if slug != "global" {
        scopes.push(slug.clone());
    }
    let rows = crate::ace::select(
        &idx.vault,
        &crate::ledger::default_ledger_path(),
        &scopes,
        task,
        crate::ace::INJECT_LIMIT,
    );
    if !rows.is_empty() {
        let refs: Vec<String> = rows
            .iter()
            .map(|(s, _, b)| crate::ledger::scoped_ref(s, &b.id))
            .collect();
        let _ = crate::ledger::record(
            &crate::ledger::default_ledger_path(),
            "context",
            &slug,
            task,
            &[],
            &refs,
            0.0,
            None,
            None,
        );
        playbook_section = format!(
            "## Playbook (ACE; note ids you use, run skill hive-ace after substantial work)\n{}",
            crate::ace::format_rows(&rows)
        );
    }

    // 3. Task notes & code graph
    let mut task_notes_section = String::new();
    let mut code_graph_section = String::new();

    if !task.is_empty() {
        if let Ok(hits) = idx.search(task, &slug, 6, "project") {
            let filtered: Vec<_> = hits
                .into_iter()
                .filter(|h| {
                    !h.path.ends_with("/_memory.md")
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
                task_notes_section = format!("## notes for this task\n{}", note_lines.join("\n"));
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
            task,
        ),
        Err(e) => {
            eprintln!("hive: traces skipped: {e}");
            String::new()
        }
    };
    // CODEX-03: codex dead ends / open threads share the traces slice
    let codex_notes = crate::codex::context_section(&idx.vault, &slug, task);
    let traces_section = [traces_section, codex_notes]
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
            name: "task_notes",
            text: &task_notes_section,
            weight: default_section_weight("task_notes"),
        },
        Section {
            name: "traces",
            text: &traces_section,
            weight: default_section_weight("traces"),
        },
        Section {
            name: "code_graph",
            text: &code_graph_section,
            weight: default_section_weight("code_graph"),
        },
    ];

    // Memory goes first and is cut by whole H2 blocks, lowest priority first; the rest share what it leaves.
    let mem_rel = format!("projects/{}/_memory.md", slug);
    let memory_text = idx.note(&mem_rel);
    let join = |parts: &[&str]| {
        parts
            .iter()
            .filter(|p| !p.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("\n\n")
    };
    let memory_section = if memory_text.is_empty() {
        let none = format!(
            "## {}\n(none yet: create it from templates/project-memory.md)",
            mem_rel
        );
        join(&[&active_part, &none, &adr_part])
    } else {
        let (meta, _, body) = parse_note(&memory_text);
        let age = note_age(meta.get("updated").map(|s| s.as_str()).unwrap_or(""));
        let allow = crate::packer::memory_allowance(budget, &others);
        crate::packer::fit_blocks(&body, allow, |kept| {
            let framed = crate::common::frame_untrusted(&mem_rel, &meta, kept);
            let mem = format!("## {} ({})\n{}", mem_rel, age, framed);
            join(&[&active_part, &mem, &adr_part])
        })
    };
    let rest = pack(
        &others,
        budget.saturating_sub(crate::common::est_tokens(&memory_section)),
    );
    Ok(join(&[&memory_section, &rest]))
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
    let built = fs::read_to_string(d.join("graphify-out").join("graph.json"))
        .ok()
        .map(|s| {
            Graph::from_json_str(&s)
                .map(|g| g.commit)
                .unwrap_or_default()
        });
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
    "To install (audited): rerun the same hive skill command with --auto-install true in a terminal";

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
            let ctx = crate::skill::load_skill_context(p);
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
        if !candidates.is_empty() && auto_install {
            let top = &candidates[0];
            match crate::skill::install_skill(&top.package_name, None, false) {
                Ok(installed_path) => {
                    let ctx = crate::skill::load_skill_context(&installed_path);
                    let dur_ms = t0.elapsed().as_secs_f64() * 1000.0;
                    let _ = crate::ledger::record(
                        &crate::ledger::default_ledger_path(),
                        "skill",
                        &top.package_name,
                        task_str,
                        &[installed_path.display().to_string()],
                        &[],
                        dur_ms,
                        None,
                        None,
                    );
                    return Ok(format!(
                        "> [!NOTE] Automatically installed skill `{}` from registry\n\n{}",
                        top.package_name, ctx
                    ));
                }
                Err(err) => {
                    return Ok(format!(
                        "> [!WARNING] Auto-install failed for {}: {}",
                        top.package_name, err
                    ));
                }
            }
        } else if !candidates.is_empty() && !auto_install {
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
            return Ok(remote_candidates_text(&candidates));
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
    Ok(format!(
        "no local or remote skills found matching task: {:?}",
        task_str
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A throwaway indexed vault holding `files` (relative path, text).
    fn vault_with(tag: &str, files: &[(String, String)]) -> (Index, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("hive_tools_{tag}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for (rel, text) in files {
            let p = dir.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        let mut idx = Index::new(Some(dir.clone()), Some(dir.join("t.sqlite"))).unwrap();
        idx.refresh(true).unwrap();
        (idx, dir)
    }

    #[test]
    fn test_adr_line_does_not_repeat_id() {
        let p = "projects/x/adrs/0007-pick.md";
        assert_eq!(adr_line(p, "0007 - Pick gears"), "- 0007 Pick gears");
        assert_eq!(adr_line(p, "Pick gears"), "- 0007 Pick gears");
    }

    /// `hive status` reports each active-work repo's graph as current, stale vs HEAD or missing.
    #[test]
    fn test_graph_coverage_lines() {
        let aw = "# Active work\n\n| Project | Status |\n|---|---|\n| alpha | x |\n| [[projects/beta]] | y |\n| Gamma Repo | z |\n| vault-only | w |\n";
        let lines = graph_coverage(aw, |slug| match slug {
            "alpha" => Some(("Alpha".into(), Some("abc1234def".into()), "abc1234".into())),
            "beta" => Some(("beta".into(), Some("0000000".into()), "fff1111".into())),
            "gamma-repo" => Some(("Gamma Repo".into(), None, "1".into())),
            _ => None,
        });
        assert_eq!(
            lines,
            vec![
                "graph Alpha: current (built at abc1234d = HEAD)",
                "graph beta: STALE (built at 0000000, HEAD fff1111)",
                "graph Gamma Repo: missing (run `graphify update .` there)",
            ]
        );
    }

    /// Concise search rows point at the first body line holding a query content word.
    #[test]
    fn test_search_concise_rows_carry_path_line() {
        let text = "---\ntitle: kettle\n---\n# Brew\nnotes\nthe Kettles boil\nkettle again\n";
        assert_eq!(hit_line(text, "the kettle"), 6);
        assert_eq!(hit_line(text, "zebra"), 1);
        assert_eq!(hit_line("# Kettle\n", "kettle"), 1);
        let (mut idx, dir) = vault_with(
            "line",
            &[(
                "n.md".to_string(),
                "---\ntype: note\n---\n# Brew\nintro\nzebracache rule\n".to_string(),
            )],
        );
        let hits = idx.search("zebracache", "", 5, "").unwrap();
        assert_eq!(
            search_concise(&idx, &hits, "zebracache"),
            "- n.md:6 (note) Brew"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// The context pack's graph part is one hint line, never the task text, when no seed or no graph exists.
    #[test]
    fn test_graph_section_hint_when_no_seeds_or_graph() {
        let (mut idx, dir) = vault_with("graphsec", &[]);
        let g = || {
            Graph::from_json_str(
                r#"{"built_at_commit": "abc", "nodes": [
                {"id": "p", "label": "parse_tree", "file_type": "code", "source_file": "src/parser.rs"},
                {"id": "l", "label": "parser", "file_type": "code", "source_file": "Cargo.lock"}]}"#,
            )
            .map(|g| (dir.clone(), g))
        };
        let hint = graph_section(&mut idx, g(), "what is the lock for");
        assert_eq!(hint, "code graph: no symbol matches this task");
        let none = graph_section(&mut idx, Err("no repo".into()), "parser");
        assert!(
            none.starts_with("code graph: none") && !none.contains('\n'),
            "{none}"
        );
        let hit = graph_section(&mut idx, g(), "parser");
        assert!(hit.starts_with("## code graph for this task\n"), "{hit}");
        assert!(
            hit.contains("parse_tree") && !hit.contains("Cargo.lock"),
            "{hit}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    /// At the default budget a long _memory.md loses whole low-priority blocks, never its open problems,
    /// next steps or any ADR line.
    #[test]
    fn test_context_pack_keeps_priority_blocks_and_every_adr() {
        let slug = "packdemo-zq7";
        let fm = |t: &str| {
            format!("---\ntype: {t}\nproject: {slug}\nagent: claude\nstatus: active\nupdated: 2026-11-30\nsource: test\n---\n")
        };
        let history: String = (0..300)
            .map(|i| {
                format!("- step {i}: tuned the widget gearbox and logged the sprocket result\n")
            })
            .collect();
        let memory = format!(
            "{}# demo - project memory\n\n## What it is\nA widget.\n\n## History\n{history}\n## Current status\nGearbox works.\n\n## How to run and test\ncargo test\n\n## Key decisions\n- gearbox over belt\n\n## Open problems\n- OPENMARK sprocket slips\n\n## Next steps\n1. NEXTMARK fit a new sprocket\n",
            fm("project-memory")
        );
        let mut files = vec![(format!("projects/{slug}/_memory.md"), memory)];
        for i in 1..=12 {
            files.push((
                format!("projects/{slug}/adrs/{i:04}-choice-{i}.md"),
                format!("{}# Choice number {i}\n\nBody.\n", fm("adr")),
            ));
        }
        let (mut idx, dir) = vault_with("pack", &files);
        for task in ["", "sprocket gearbox choice"] {
            let out = tool_context(
                &mut idx,
                slug,
                task,
                crate::mcp::validate::DEFAULT_BUDGET,
                "",
            )
            .unwrap();
            assert_pack(&out);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    fn assert_pack(out: &str) {
        assert!(
            out.contains("OPENMARK") && out.contains("NEXTMARK"),
            "{out}"
        );
        for i in 1..=12 {
            assert!(
                out.contains(&format!("- {i:04} Choice number {i}\n"))
                    || out.ends_with(&format!("- {i:04} Choice number {i}")),
                "ADR {i}: {out}"
            );
        }
        assert!(
            out.contains("[dropped: ") && out.contains("History"),
            "{out}"
        );
        assert!(!out.contains("step 299"), "{out}");
        let at = |s: &str| out.find(s).unwrap();
        assert!(
            at("## Current status") < at("## Open problems")
                && at("## Open problems") < at("## Next steps")
        );
        assert!(at("## Next steps") < at("## Key decisions"));
        assert!(!out.contains("[truncated"), "{out}");
    }

    #[test]
    fn test_remote_hint_never_contains_task() {
        let c = crate::skill::RemoteSkillCandidate {
            package_name: "pkg".to_string(),
            description: "d".to_string(),
            author: String::new(),
            stars: 1,
            downloads: 0,
            source_url: String::new(),
        };
        let text = remote_candidates_text(&[c]);
        assert!(text.contains("`pkg` (1 stars): d"), "{text}");
        assert!(text.ends_with(REMOTE_INSTALL_HINT), "{text}");
        assert!(!REMOTE_INSTALL_HINT.contains('{'));
    }
}
