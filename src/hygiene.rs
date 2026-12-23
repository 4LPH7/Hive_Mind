//! Vault hygiene checks behind `hive lint` (Phase 4). Every check here is a pure helper over the paths and
//! text it needs, so tests run on a synthetic vault. New checks start as WARN; they move to ERROR after triage.

use crate::lint::Finding;
use chrono::NaiveDate;
use regex::Regex;
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

/// Agent notes updated on or after this date without `source:` are ERROR; older ones are WARN (legacy).
pub const SOURCE_ERROR_FROM: &str = "2026-11-23";
pub const SOURCED_PREFIXES: &[&str] = &["projects/", "inbox/"];
pub const INBOX_STALE_DAYS: i64 = 14;
/// hive's own inbox proposals; the user triages them on their own schedule.
pub const INBOX_OWN_PREFIXES: &[&str] = &["inbox/ratchet-", "inbox/retire-"];
pub const NOTE_CAP: usize = 150;
/// Paths with their own length rules (or none): journals, templates, codices, playbooks, capped files.
const NOTE_CAP_EXEMPT_DIRS: &[&str] = &["journal/", "templates/", "codices/"];
const NOTE_CAP_EXEMPT_FILES: &[&str] = &["playbook.md", "_memory.md", "active-work.md"];
/// A top-level vault dir holding one of these is a runtime install, not notes.
const RUNTIME_MARKERS: &[&str] = &["python.exe", "pythonw.exe", "node_modules"];

pub const PROJECTS_INDEX: &str = "_meta/projects-index.md";
/// Folders under the projects root that are not projects.
const INDEX_SKIP: &[&str] = &["_ext", "skills", "files"];

/// projects-index: WARN project-unindexed for each project folder (slugified; dot dirs, _ext, skills and
/// files skipped) missing from the `_meta/projects-index.md` table; one INFO when the index does not exist.
pub fn check_projects_index(vault: &Path, projects_root: &Path) -> Vec<Finding> {
    use crate::common::slugify;
    let Ok(text) = fs::read_to_string(vault.join(PROJECTS_INDEX)) else {
        return vec![finding(
            "INFO",
            "projects-index-missing",
            PROJECTS_INDEX,
            format!(
                "no {PROJECTS_INDEX}; create it (slug, path, tracked) to check {}",
                projects_root.display()
            ),
        )];
    };
    let mut indexed = std::collections::HashSet::new();
    for cell in text.lines().filter_map(table_cells).flatten() {
        let inner = cell.trim_start_matches("[[").trim_end_matches("]]");
        for part in inner.split('|') {
            let part = part.trim().trim_matches('`').trim_end_matches(['/', '\\']);
            indexed.insert(slugify(part));
            indexed.insert(slugify(part.rsplit(['/', '\\']).next().unwrap_or(part)));
        }
    }
    let Ok(dirs) = fs::read_dir(projects_root) else {
        return Vec::new();
    };
    let mut out: Vec<Finding> = dirs
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| !n.starts_with('.') && !INDEX_SKIP.contains(&n.to_lowercase().as_str()))
        .filter(|n| !indexed.contains(&slugify(n)))
        .map(|n| {
            finding(
                "WARN",
                "project-unindexed",
                PROJECTS_INDEX,
                format!("{n} (slug {}) is not in the index table", slugify(&n)),
            )
        })
        .collect();
    out.sort_by(|a, b| a.message.cmp(&b.message));
    out
}

/// WARN inbox-stale: an inbox note older than INBOX_STALE_DAYS by `updated:`, else by file mtime.
pub fn check_inbox_stale(
    rel: &str,
    meta: &HashMap<String, String>,
    mtime: Option<NaiveDate>,
    today: NaiveDate,
) -> Option<Finding> {
    if !rel.starts_with("inbox/") || INBOX_OWN_PREFIXES.iter().any(|p| rel.starts_with(p)) {
        return None;
    }
    let date = meta
        .get("updated")
        .and_then(|u| NaiveDate::parse_from_str(u.trim(), "%Y-%m-%d").ok())
        .or(mtime)?;
    let days = (today - date).num_days();
    (days > INBOX_STALE_DAYS).then(|| {
        finding(
            "WARN",
            "inbox-stale",
            rel,
            format!("{days} days untriaged (since {date}); file it or archive it"),
        )
    })
}

/// Journal files dated on or after this need ` | kind` on every entry header.
pub const JOURNAL_KIND_FROM: &str = "2026-12-02";
pub const JOURNAL_KINDS: &[&str] = &["build", "fix", "decision", "research", "setup", "review"];
pub const ACTIVE_WORK: &str = "_meta/active-work.md";
static JOURNAL_ENTRY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^## \d{2}:\d{2} ").unwrap());

/// WARN journal-kind-missing / bad-kind on entry headers of journals dated >= JOURNAL_KIND_FROM.
pub fn check_journal_kind(rel: &str, body: &str) -> Vec<Finding> {
    let Some(stem) = rel
        .strip_prefix("journal/")
        .and_then(|s| s.strip_suffix(".md"))
    else {
        return Vec::new();
    };
    if NaiveDate::parse_from_str(stem, "%Y-%m-%d").is_err() || stem < JOURNAL_KIND_FROM {
        return Vec::new();
    }
    let mut out = Vec::new();
    for (idx, line) in body.lines().enumerate() {
        if !JOURNAL_ENTRY.is_match(line) {
            continue;
        }
        let kind = line.rsplit_once(" | ").map(|(_, k)| k.trim());
        let problem = match kind {
            None => Some(("journal-kind-missing", "no ` | kind`".to_string())),
            Some(k) if !JOURNAL_KINDS.contains(&k) => {
                Some(("bad-kind", format!("kind {k:?} not in {JOURNAL_KINDS:?}")))
            }
            Some(_) => None,
        };
        if let Some((code, why)) = problem {
            out.push(finding(
                "WARN",
                code,
                rel,
                format!("line {}: {line:?}: {why}", idx + 1),
            ));
        }
    }
    out
}

/// Cells of a markdown table row; an escaped `\|` (wikilink alias) stays inside its cell.
pub fn table_cells(line: &str) -> Option<Vec<String>> {
    let t = line.trim();
    if !t.starts_with('|') {
        return None;
    }
    let cells = t
        .replace(r"\|", "\u{0}")
        .trim_matches('|')
        .split('|')
        .map(|c| c.replace('\u{0}', "|").trim().to_string())
        .collect();
    Some(cells)
}

/// Project slug of an active-work Project cell: `[[projects/<slug>/_memory|alias]]` or plain text.
fn row_slug(cell: &str) -> String {
    let inner = cell.trim().trim_start_matches("[[").trim_end_matches("]]");
    let (target, alias) = inner.split_once('|').unwrap_or((inner, inner));
    match target.strip_prefix("projects/") {
        Some(rest) => crate::common::slugify(rest.split('/').next().unwrap_or(rest)),
        None => crate::common::slugify(alias),
    }
}

/// WARN memory-drift when an active-work row's Updated date is newer than that project's `_memory.md`
/// `updated:`, and memory-sha-missing when a row cites a commit sha absent from the `_memory.md` body.
/// `memories` maps slug to (updated, body). Reads text only; never spawns git.
pub fn check_memory_drift(
    active_work: &str,
    memories: &HashMap<String, (String, String)>,
) -> Vec<Finding> {
    let mut rows = active_work.lines().filter_map(table_cells);
    let Some(header) = rows.next() else {
        return Vec::new();
    };
    let col = header
        .iter()
        .position(|c| c.eq_ignore_ascii_case("updated"));
    let mut out = Vec::new();
    for cells in rows {
        if cells.iter().all(|c| c.chars().all(|ch| "-: ".contains(ch))) {
            continue;
        }
        let slug = row_slug(&cells[0]);
        let Some((mem_updated, body)) = memories.get(&slug) else {
            continue;
        };
        let row_updated = col.and_then(|c| cells.get(c)).map(|s| s.trim());
        if let Some(d) = row_updated.filter(|d| NaiveDate::parse_from_str(d, "%Y-%m-%d").is_ok()) {
            if d > mem_updated.trim() {
                out.push(finding(
                    "WARN",
                    "memory-drift",
                    ACTIVE_WORK,
                    format!("{slug}: row updated {d} but _memory.md updated {mem_updated}; refresh _memory.md"),
                ));
            }
        }
        let body = body.to_lowercase();
        for sha in shas_in(&cells[1..].join(" ")) {
            if !body.contains(&sha) {
                out.push(finding(
                    "WARN",
                    "memory-sha-missing",
                    ACTIVE_WORK,
                    format!("{slug}: row cites {sha}, which _memory.md never mentions"),
                ));
            }
        }
    }
    out
}

/// Local date of a file's mtime.
pub fn file_date(path: &Path) -> Option<NaiveDate> {
    let t = fs::metadata(path).and_then(|m| m.modified()).ok()?;
    Some(chrono::DateTime::<chrono::Local>::from(t).date_naive())
}

/// WARN note-too-long: more than NOTE_CAP lines in an ordinary note (one idea per note).
pub fn check_note_length(rel: &str, content: &str) -> Option<Finding> {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    if NOTE_CAP_EXEMPT_DIRS.iter().any(|d| rel.starts_with(d))
        || NOTE_CAP_EXEMPT_FILES.contains(&name)
    {
        return None;
    }
    let n = content.lines().count();
    (n > NOTE_CAP).then(|| {
        finding(
            "WARN",
            "note-too-long",
            rel,
            format!("{n} lines > {NOTE_CAP}; split it into smaller notes"),
        )
    })
}

/// WARN runtime-in-vault: a top-level dir with python.exe, pythonw.exe, node_modules or a pythoncore-* dir.
/// Reads only the direct children of each top-level dir (a runtime can be 100+ MB).
pub fn check_runtime(vault: &Path) -> Vec<Finding> {
    let Ok(top) = fs::read_dir(vault) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for dir in top.flatten().filter(|e| e.path().is_dir()) {
        let name = dir.file_name().to_string_lossy().to_string();
        if name == ".git" {
            continue;
        }
        let own = name
            .eq_ignore_ascii_case("node_modules")
            .then(|| name.clone());
        let hit = own.or_else(|| first_marker(&dir.path()));
        if let Some(marker) = hit {
            out.push(finding(
                "WARN",
                "runtime-in-vault",
                &format!("{name}/"),
                format!(
                    "holds {marker}: a runtime does not belong in the vault; delete or move it"
                ),
            ));
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn first_marker(dir: &Path) -> Option<String> {
    fs::read_dir(dir).ok()?.flatten().find_map(|k| {
        let name = k.file_name().to_string_lossy().to_string();
        let low = name.to_lowercase();
        let hit = RUNTIME_MARKERS.contains(&low.as_str())
            || (low.starts_with("pythoncore-") && k.path().is_dir());
        hit.then_some(name)
    })
}

static SHA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b[0-9a-f]{7,40}\b").unwrap());
static TRACEABLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix) https?:// | \[\[ | [\w.-]+[/\\][\w.-]
        | \b[\w-]+\.(md|rs|py|ts|js|json|jsonl|toml|ya?ml|txt|cs|ps1)\b
        | \b(session|run)[\s:=\#-]*[\w-]{4,}
        | \b(commit|sha)[\s:=\#@-]*[0-9a-f]{7,40}\b
        | \b[0-9a-f]{8}-[0-9a-f]{4}-",
    )
    .unwrap()
});

pub fn finding(severity: &str, code: &str, path: &str, message: String) -> Finding {
    Finding {
        severity: severity.to_string(),
        code: code.to_string(),
        path: path.to_string(),
        message,
    }
}

/// Commit shas cited in `text`: 7-40 hex chars with at least one a-f letter (so `1234567` is not a sha).
pub fn shas_in(text: &str) -> Vec<String> {
    SHA.find_iter(text)
        .map(|m| m.as_str().to_lowercase())
        .filter(|s| s.chars().any(|c| c.is_ascii_alphabetic()))
        .collect()
}

/// True when a `source:` value can be traced: a commit sha, a URL, a vault or repo path, a session or run id,
/// or the honest `unknown-legacy`.
pub fn source_verifiable(source: &str) -> bool {
    let s = source.trim();
    s == "unknown-legacy" || !shas_in(s).is_empty() || TRACEABLE.is_match(s)
}

/// `source:` rule for agent notes under projects/ and inbox/ (playbooks are exempt).
pub fn check_source(rel: &str, meta: &HashMap<String, String>) -> Vec<Finding> {
    let by_agent = meta
        .get("agent")
        .is_some_and(|a| !a.is_empty() && a != "user");
    if !by_agent
        || !SOURCED_PREFIXES.iter().any(|p| rel.starts_with(p))
        || crate::policy::is_playbook(rel)
    {
        return Vec::new();
    }
    let source = meta.get("source").map(|s| s.trim()).unwrap_or("");
    if source.is_empty() {
        let updated = meta.get("updated").map(String::as_str).unwrap_or("");
        let (sev, why) = if updated >= SOURCE_ERROR_FROM {
            (
                "ERROR",
                format!("updated {updated}, on or after {SOURCE_ERROR_FROM}"),
            )
        } else {
            (
                "WARN",
                format!("legacy note (updated {updated:?}); backfill a source or `unknown-legacy`"),
            )
        };
        return vec![finding(
            sev,
            "source-missing",
            rel,
            format!("source: required on agent notes: {why}"),
        )];
    }
    if !source_verifiable(source) {
        return vec![finding(
            "WARN",
            "source-unverifiable",
            rel,
            format!("source {source:?} has no sha, URL, path, session/run id or `unknown-legacy`"),
        )];
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn codes(f: &[Finding]) -> Vec<(String, String)> {
        f.iter()
            .map(|f| (f.severity.clone(), f.code.clone()))
            .collect()
    }

    /// A fresh, empty temp dir unique to one test (tests in one binary share the pid).
    pub(crate) fn temp_vault(test: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("hive-hygiene-{}-{test}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn day(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn test_inbox_stale_uses_updated_then_mtime_and_skips_own_proposals() {
        let today = day("2026-12-02");
        let old = meta(&[("updated", "2026-11-01")]);
        let fresh = meta(&[("updated", "2026-11-25")]);
        let none = meta(&[]);
        let hit = check_inbox_stale("inbox/idea.md", &old, None, today).unwrap();
        assert_eq!(
            (hit.severity.as_str(), hit.code.as_str()),
            ("WARN", "inbox-stale")
        );
        assert!(check_inbox_stale("inbox/idea.md", &fresh, None, today).is_none());
        assert!(check_inbox_stale("inbox/ratchet-01.md", &old, None, today).is_none());
        assert!(check_inbox_stale("inbox/retire-02.md", &old, None, today).is_none());
        assert!(check_inbox_stale("projects/x/a.md", &old, None, today).is_none());
        // mtime fallback, from a real file whose mtime is set back 30 days
        let dir = temp_vault("inbox");
        let f = dir.join("n.md");
        fs::write(&f, "x").unwrap();
        let back = std::time::SystemTime::now() - std::time::Duration::from_secs(30 * 86400);
        fs::File::options()
            .write(true)
            .open(&f)
            .unwrap()
            .set_modified(back)
            .unwrap();
        let mtime = file_date(&f);
        let now = chrono::Local::now().date_naive();
        assert!(check_inbox_stale("inbox/n.md", &none, mtime, now).is_some());
        assert!(check_inbox_stale("inbox/n.md", &none, None, now).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_note_too_long_exemptions() {
        let long = "x\n".repeat(NOTE_CAP + 1);
        let ok = "x\n".repeat(NOTE_CAP);
        assert_eq!(
            check_note_length("projects/a/notes.md", &long).map(|f| f.code),
            Some("note-too-long".to_string())
        );
        assert!(check_note_length("projects/a/notes.md", &ok).is_none());
        for exempt in [
            "journal/2026-12-01.md",
            "templates/t.md",
            "codices/c.md",
            "_meta/playbook.md",
            "projects/a/playbook.md",
            "projects/a/_memory.md",
            "_meta/active-work.md",
        ] {
            assert!(check_note_length(exempt, &long).is_none(), "{exempt}");
        }
    }

    #[test]
    fn test_runtime_in_vault_top_level_only() {
        let v = temp_vault("runtime");
        fs::create_dir_all(v.join("Python/pythoncore-3.15-64")).unwrap();
        fs::create_dir_all(v.join("tools/node_modules")).unwrap();
        fs::create_dir_all(v.join("bin")).unwrap();
        fs::write(v.join("bin/python.exe"), "").unwrap();
        fs::create_dir_all(v.join("projects/a/deep/node_modules")).unwrap();
        fs::write(v.join("pythoncore-x"), "").unwrap();
        let got: Vec<String> = check_runtime(&v).into_iter().map(|f| f.path).collect();
        assert_eq!(got, vec!["Python/", "bin/", "tools/"]);
        let _ = fs::remove_dir_all(&v);
    }

    #[test]
    fn test_projects_index_slug_normalised() {
        let v = temp_vault("pindex-vault");
        let root = temp_vault("pindex-root");
        for d in [
            "Demo App",
            "Tracked",
            "Missing One",
            "_ext",
            "skills",
            ".hidden",
        ] {
            fs::create_dir_all(root.join(d)).unwrap();
        }
        fs::write(root.join("loose.json"), "{}").unwrap();
        let missing = check_projects_index(&v, &root);
        assert_eq!(
            missing
                .iter()
                .map(|f| (f.severity.as_str(), f.code.as_str()))
                .collect::<Vec<_>>(),
            vec![("INFO", "projects-index-missing")]
        );
        fs::create_dir_all(v.join("_meta")).unwrap();
        fs::write(
            v.join(PROJECTS_INDEX),
            "| Slug | Path | Tracked |\n|---|---|---|\n| [[projects/demo-app/_memory\\|demo-app]] | D:/P/Demo App | yes |\n| tracked | `D:/P/Tracked/` | no |\n",
        )
        .unwrap();
        let got: Vec<String> = check_projects_index(&v, &root)
            .into_iter()
            .map(|f| format!("{} {}", f.code, f.message))
            .collect();
        assert_eq!(
            got,
            vec!["project-unindexed Missing One (slug missing-one) is not in the index table"]
        );
        let _ = fs::remove_dir_all(&v);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn test_journal_kind_only_on_new_files() {
        let body = "# day\n\n## 10:00 claude - demo | fix\nx\n## 11:00 codex - demo\ny\n## 12:00 claude - demo | chore\n## Notes\n";
        let got: Vec<String> = check_journal_kind("journal/2026-12-02.md", body)
            .into_iter()
            .map(|f| format!("{} {}", f.code, f.message.split(':').next().unwrap()))
            .collect();
        assert_eq!(got, vec!["journal-kind-missing line 5", "bad-kind line 7"]);
        assert!(check_journal_kind("journal/2026-12-01.md", body).is_empty());
        assert!(check_journal_kind("journal/notes.md", body).is_empty());
    }

    #[test]
    fn test_memory_drift_dates_and_shas() {
        let aw = "# Active work\n\n| Project | Status | Updated |\n|---|---|---|\n\
            | [[projects/alpha/_memory\\|Alpha]] | shipped at abc1234 | 2026-11-30 |\n\
            | [[projects/beta/_memory\\|beta]] | merged at def5678 | 2026-11-20 |\n\
            | gamma | build 1234567 | 2026-11-30 |\n\
            | [[projects/nomem/_memory\\|nomem]] | x | 2026-12-01 |\n";
        let mut mem = HashMap::new();
        mem.insert(
            "alpha".to_string(),
            ("2026-11-25".to_string(), "released ABC1234".to_string()),
        );
        mem.insert(
            "beta".to_string(),
            ("2026-11-20".to_string(), "no sha".to_string()),
        );
        mem.insert(
            "gamma".to_string(),
            ("2026-11-30".to_string(), String::new()),
        );
        let got: Vec<(String, String)> = check_memory_drift(aw, &mem)
            .into_iter()
            .map(|f| (f.code, f.message.split(':').next().unwrap().to_string()))
            .collect();
        assert_eq!(
            got,
            vec![
                ("memory-drift".to_string(), "alpha".to_string()),
                ("memory-sha-missing".to_string(), "beta".to_string()),
            ]
        );
        assert!(check_memory_drift("", &mem).is_empty());
    }

    #[test]
    fn test_source_rule_severity_and_format() {
        let p = "projects/demo/adrs/0001-x.md";
        let new = meta(&[("agent", "claude"), ("updated", "2026-11-30")]);
        let old = meta(&[("agent", "claude"), ("updated", "2026-10-01")]);
        let undated = meta(&[("agent", "codex")]);
        let user = meta(&[("agent", "user"), ("updated", "2026-11-30")]);
        let err = vec![("ERROR".to_string(), "source-missing".to_string())];
        let warn = vec![("WARN".to_string(), "source-missing".to_string())];
        assert_eq!(codes(&check_source(p, &new)), err);
        assert_eq!(codes(&check_source(p, &old)), warn);
        assert_eq!(codes(&check_source(p, &undated)), warn);
        assert!(check_source(p, &user).is_empty());
        assert!(check_source("projects/demo/playbook.md", &new).is_empty());
        assert!(check_source("journal/2026-11-30.md", &new).is_empty());

        for good in [
            "commit 9cca895",
            "ai-hive commit 1171449 (all-digit sha, named as a commit)",
            "https://example.com/x",
            "src/lint.rs",
            "[[some-note]]",
            "session 3b57783b",
            "unknown-legacy",
            "README.md",
        ] {
            let m = meta(&[
                ("agent", "claude"),
                ("updated", "2026-11-30"),
                ("source", good),
            ]);
            assert!(check_source(p, &m).is_empty(), "{good}");
        }
        for bad in ["memory", "1234567", "the user told me"] {
            let m = meta(&[
                ("agent", "claude"),
                ("updated", "2026-11-30"),
                ("source", bad),
            ]);
            assert_eq!(
                codes(&check_source(p, &m)),
                vec![("WARN".to_string(), "source-unverifiable".to_string())],
                "{bad}"
            );
        }
    }
}
