use crate::hygiene::{self, finding};
use crate::index::parse_note;
use chrono::NaiveDate;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

static INLINE_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`[^`\n]*`").unwrap());
static WIKILINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"!?\[\[([^\]]+)\]\]").unwrap());
static SYMBOL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"`([A-Za-z_][A-Za-z0-9_:]*)`").unwrap());

pub const ALLOWED_TYPE: &[&str] = &["project-memory", "adr", "journal", "note", "codex"];
pub const ALLOWED_STATUS: &[&str] = &["active", "superseded", "archived"];
pub const ALLOWED_AGENT: &[&str] = &["claude", "codex", "antigravity", "user"];
pub const REQUIRED_FIELDS: &[&str] = &["type", "project", "agent", "status", "updated"];
pub const EXEMPT_FRONTMATTER: &[&str] = &["AGENTS.md", "CLAUDE.md", "GEMINI.md"];
pub const MEMORY_CAP: usize = 150;
pub const STALE_DAYS: i64 = 30;
pub const CONVENTIONAL_NAMES: &[&str] = &["_memory", "playbook"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub severity: String,
    pub code: String,
    pub path: String,
    pub message: String,
}

/// What `lint --staged` checks: vault-relative path -> the bytes git would commit.
pub type Staged = HashMap<String, Vec<u8>>;

/// The staged notes and trust files of a vault, wherever it sits in its repo. An error when git cannot say.
pub fn staged_notes(vault: &Path) -> Result<Staged, String> {
    let checked = |path: &str| path.ends_with(".md") || path.ends_with(".jsonl");
    let files = crate::git_read::staged_files(vault, checked)?;
    Ok(files.into_iter().collect())
}

fn relative(vault: &Path, path: &Path) -> String {
    let rel = path.strip_prefix(vault).unwrap_or(path);
    rel.to_string_lossy().replace('\\', "/")
}

pub struct Resolver {
    pub by_name: HashMap<String, Vec<String>>,
    pub by_path: HashMap<String, String>,
}

impl Resolver {
    pub fn new(files: &[String]) -> Self {
        let mut by_name: HashMap<String, Vec<String>> = HashMap::new();
        let mut by_path: HashMap<String, String> = HashMap::new();

        for rel in files {
            let name = rel.rsplit('/').next().unwrap_or(rel).to_lowercase();
            by_name.entry(name.clone()).or_default().push(rel.clone());
            by_path.insert(rel.to_lowercase(), rel.clone());

            if name.ends_with(".md") {
                let stem = &name[..name.len() - 3];
                by_name
                    .entry(stem.to_string())
                    .or_default()
                    .push(rel.clone());
                by_path.insert(rel[..rel.len() - 3].to_lowercase(), rel.clone());
            }
        }

        Self { by_name, by_path }
    }

    pub fn resolve(&self, target: &str) -> Vec<String> {
        let key = target.to_lowercase().trim_start_matches('/').to_string();
        if key.contains('/') {
            if let Some(hit) = self.by_path.get(&key) {
                return vec![hit.clone()];
            }
            Vec::new()
        } else {
            self.by_name.get(&key).cloned().unwrap_or_default()
        }
    }
}

pub fn links_in(body: &str) -> Vec<String> {
    let mut clean_lines = Vec::new();
    let mut in_fence = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            continue;
        }
        if !in_fence {
            clean_lines.push(line);
        }
    }
    let text1 = clean_lines.join("\n");
    let text = INLINE_CODE.replace_all(&text1, "");

    let mut targets = Vec::new();

    for cap in WIKILINK.captures_iter(&text) {
        let raw = &cap[1];
        let unescaped = raw.replace(r"\|", "|");
        let pipe_part = unescaped.split('|').next().unwrap_or("");
        let hash_part = pipe_part.split('#').next().unwrap_or("");
        let clean = hash_part.trim();
        if !clean.is_empty() {
            targets.push(clean.to_string());
        }
    }

    targets
}

pub fn check_adr_staleness(rel: &str, text: &str, projects_root: &Path) -> Vec<Finding> {
    if !rel.starts_with("projects/") || !rel.contains("/adrs/") {
        return Vec::new();
    }
    let parts: Vec<&str> = rel.split('/').collect();
    if parts.len() < 3 {
        return Vec::new();
    }
    let slug = parts[1];
    let proj_dir = projects_root.join(slug);
    let graphify_out = proj_dir.join("graphify-out");
    let manifest_p = graphify_out.join("manifest.json");
    let graph_p = graphify_out.join("graph.json");

    let mut known_symbols = HashSet::new();
    let mut deleted_symbols = HashSet::new();

    if manifest_p.is_file() {
        if let Ok(content) = fs::read_to_string(&manifest_p) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(arr) = v.get("symbols").and_then(|s| s.as_array()) {
                    for sym in arr {
                        if let Some(s) = sym.as_str() {
                            known_symbols.insert(s.to_string());
                        }
                    }
                }
                if let Some(arr) = v.get("deleted_symbols").and_then(|s| s.as_array()) {
                    for sym in arr {
                        if let Some(s) = sym.as_str() {
                            deleted_symbols.insert(s.to_string());
                        }
                    }
                }
            }
        }
    } else if graph_p.is_file() {
        if let Ok(content) = fs::read_to_string(&graph_p) {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&content) {
                if let Some(nodes) = v.get("nodes").and_then(|n| n.as_array()) {
                    for node in nodes {
                        if let Some(name) = node.get("name").and_then(|n| n.as_str()) {
                            known_symbols.insert(name.to_string());
                        }
                        if let Some(label) = node.get("label").and_then(|n| n.as_str()) {
                            known_symbols.insert(label.to_string());
                        }
                    }
                }
            }
        }
    }

    if known_symbols.is_empty() && deleted_symbols.is_empty() {
        return Vec::new();
    }

    let mut findings = Vec::new();
    let stopwords: HashSet<&str> = [
        "true", "false", "null", "none", "str", "int", "dict", "bool", "json", "path", "self",
        "file",
    ]
    .into_iter()
    .collect();
    let mut checked = HashSet::new();

    for cap in SYMBOL.captures_iter(text) {
        if let Some(m) = cap.get(1) {
            let sym = m.as_str();
            if stopwords.contains(&sym.to_lowercase().as_str())
                || sym.len() < 3
                || checked.contains(sym)
            {
                continue;
            }
            checked.insert(sym.to_string());
            if deleted_symbols.contains(sym) {
                findings.push(Finding {
                    severity: "WARN".to_string(),
                    code: "adr-stale".to_string(),
                    path: rel.to_string(),
                    message: format!("ADR references deleted symbol `{}`", sym),
                });
            } else if !known_symbols.is_empty()
                && !known_symbols.contains(sym)
                && (sym.contains("::") || sym.chars().skip(1).any(|c| c.is_uppercase()))
            {
                findings.push(Finding {
                    severity: "WARN".to_string(),
                    code: "adr-stale".to_string(),
                    path: rel.to_string(),
                    message: format!(
                        "ADR references symbol `{}` not found in graphify manifest",
                        sym
                    ),
                });
            }
        }
    }

    findings
}

static JOURNAL_HEADER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^## \d{2}:\d{2} [a-z]+ - \S.*?( \| [a-z-]+)?$").unwrap());
static WHAT_IT_IS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?m)^## What it is\b").unwrap());

/// Shipped ratchet rules (RATCHET-02) and the secret scan, over the raw text.
fn check_text(rel: &str, content: &str, rules: &[crate::ratchet::Rule]) -> Vec<Finding> {
    let mut out: Vec<Finding> = crate::ratchet::check_text(rules, "vault", rel, content)
        .into_iter()
        .map(|(r, line)| {
            let why: String = r.message.chars().take(80).collect();
            let msg = format!("line {line}: `{}` is banned by {} ({why})", r.pattern, r.id);
            finding("ERROR", "ratchet-violation", rel, msg)
        })
        .collect();
    let mut lines: Vec<usize> = crate::secrets::find(content)
        .iter()
        .map(|secret| content[..secret.start].matches('\n').count() + 1)
        .collect();
    lines.dedup();
    out.extend(lines.iter().map(|line| {
        let msg = format!("line {line}: suspected secret or credential");
        finding("ERROR", "secret-detected", rel, msg)
    }));
    out
}

/// Required keys and allowed values. `intact_codex`: an unknown agent in an intact codex is INFO, since the
/// provenance hash covers `agent` and the value cannot be corrected without breaking the codex.
fn check_frontmatter(
    rel: &str,
    has_frontmatter: bool,
    meta: &HashMap<String, String>,
    intact_codex: bool,
) -> Vec<Finding> {
    if EXEMPT_FRONTMATTER.contains(&rel) {
        return Vec::new();
    }
    if !has_frontmatter {
        return vec![finding(
            "ERROR",
            "frontmatter-missing",
            rel,
            "no frontmatter block".into(),
        )];
    }
    let mut out = Vec::new();
    for &req in REQUIRED_FIELDS {
        if meta.get(req).is_none_or(|v| v.is_empty()) {
            out.push(finding(
                "ERROR",
                "frontmatter-missing",
                rel,
                format!("missing key {req:?}"),
            ));
        }
    }
    for (key, allowed) in [("type", ALLOWED_TYPE), ("status", ALLOWED_STATUS)] {
        if let Some(v) = meta.get(key).filter(|v| !allowed.contains(&v.as_str())) {
            out.push(finding(
                "ERROR",
                "bad-value",
                rel,
                format!("{key}: {v:?} not in {allowed:?}"),
            ));
        }
    }
    if let Some(a) = meta
        .get("agent")
        .filter(|a| !ALLOWED_AGENT.contains(&a.as_str()))
    {
        out.push(if intact_codex {
            let msg = format!(
                "agent: {a:?} in an immutable codex written before the agent check; nothing to fix"
            );
            finding("INFO", "codex-agent-unknown", rel, msg)
        } else {
            finding(
                "ERROR",
                "bad-value",
                rel,
                format!("agent: {a:?} not in {ALLOWED_AGENT:?}"),
            )
        });
    }
    out
}

/// Line caps of active-work and project memory, and memory's required section.
fn check_caps(rel: &str, content: &str, body: &str) -> Vec<Finding> {
    let cap = if rel == "_meta/active-work.md" {
        40
    } else if rel.ends_with("/_memory.md") {
        MEMORY_CAP
    } else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let line_count = content.lines().count();
    if line_count > cap {
        let msg = format!("{line_count} lines exceeds {cap}-line cap");
        out.push(finding("ERROR", "line-cap", rel, msg));
    }
    if cap == MEMORY_CAP && !WHAT_IT_IS.is_match(body) {
        let msg = "missing '## What it is' section".to_string();
        out.push(finding("ERROR", "memory-missing-what-it-is", rel, msg));
    }
    out
}

fn check_journal(rel: &str, body: &str) -> Vec<Finding> {
    let mut out = hygiene::check_journal_kind(rel, body);
    for (idx, line) in body.lines().enumerate() {
        if line.starts_with("## ") && !JOURNAL_HEADER.is_match(line) {
            let msg = format!(
                "line {}: header {line:?} does not match '## HH:MM agent - Task'",
                idx + 1
            );
            out.push(finding("WARN", "journal-header", rel, msg));
        }
    }
    out
}

/// Broken links, and links into a quarantine radius (GOV-02).
fn check_links(
    rel: &str,
    links: &[String],
    resolver: &Resolver,
    quarantined: &HashSet<String>,
) -> Vec<Finding> {
    let mut out = Vec::new();
    for link in links {
        let hits = resolver.resolve(link);
        if hits.is_empty() {
            out.push(finding(
                "WARN",
                "broken-link",
                rel,
                format!("unresolvable link [[{link}]]"),
            ));
        }
        for hit in hits.iter().filter(|h| quarantined.contains(h.as_str())) {
            let msg = format!("[[{link}]] points at quarantined {hit}");
            out.push(finding("WARN", "quarantined-link", rel, msg));
        }
    }
    out
}

/// Places the walk could not or would not read: links out of the vault, and folders it cannot list.
fn check_walk(vault: &Path, walk: &crate::vault_files::Walk) -> Vec<Finding> {
    let outside = walk.outside.iter().map(|p| {
        let msg = "links to a place outside the vault; hive does not read it".to_string();
        finding("WARN", "link-outside-vault", &relative(vault, p), msg)
    });
    let closed = walk.unreadable.iter().map(|p| {
        let msg = "this folder cannot be listed, so hive sees none of its notes".to_string();
        finding("ERROR", "unreadable", &relative(vault, p), msg)
    });
    outside.chain(closed).collect()
}

/// The files hive keeps its trust decisions in: damaged ones, lessons without a state record or with the id of another
/// lesson, and lines of a playbook that no agent sees.
fn check_trust_files(vault: &Path, all_files: &[String], staged: Option<&Staged>) -> Vec<Finding> {
    let damaged = |rel: &str, why: String| {
        let path = format!("{} ", vault.join(rel).display());
        let why = why.replacen(&path, "", 1); // the finding names the file already
        finding("ERROR", "trust-file-damaged", rel, why)
    };
    let read = |rel: &str| -> Result<(PathBuf, String), String> {
        let path = vault.join(rel);
        let text = match staged.and_then(|s| s.get(rel)) {
            None => crate::vault_files::read_optional(&path)?.unwrap_or_default(),
            Some(bytes) => crate::vault_files::note_text(bytes.clone()).ok_or("not UTF-8")?,
        };
        Ok((path, text))
    };
    let mut out = Vec::new();
    let quarantine = "_meta/quarantine.jsonl";
    if let Err(e) = read(quarantine).and_then(|(p, t)| crate::policy::parse_rules(&p, &t)) {
        out.push(damaged(quarantine, e));
    }
    let bans = "_meta/ratchet_rules.jsonl";
    if let Err(e) = read(bans).and_then(|(p, t)| crate::ratchet::parse_rules(&p, &t)) {
        out.push(damaged(bans, e));
    }
    for rel in all_files {
        let Some(folder) = rel.strip_suffix("/playbook.md") else {
            continue;
        };
        let scope = match folder.strip_prefix("projects/") {
            Some(slug) if !slug.contains('/') => slug,
            None if folder == "_meta" => "global",
            _ => continue,
        };
        let sidecar = format!("{folder}/playbook.meta.jsonl");
        let records = match read(&sidecar).and_then(|(p, t)| crate::quorum::parse(&p, &t)) {
            Ok(records) => records,
            Err(e) => {
                out.push(damaged(&sidecar, e));
                continue;
            }
        };
        let Ok((_, text)) = read(rel) else {
            continue; // reported as a note
        };
        let (mut seen, mut unknown) = (HashSet::new(), 0);
        for (i, (_, row)) in crate::ace::rows(&text).into_iter().enumerate() {
            match row {
                crate::ace::Row::Lesson(_, b) => {
                    unknown += records.get(&b.id).is_none_or(|m| m.unknown()) as usize;
                    if seen.contains(&b.id) {
                        let msg = format!(
                            "line {}: a second lesson with the id {}, so neither counts as verified; give this one an \
                             id that was never used",
                            i + 1,
                            b.id
                        );
                        out.push(finding("ERROR", "lesson-id-twice", rel, msg));
                    }
                    seen.insert(b.id);
                }
                crate::ace::Row::Unread => {
                    let msg = format!(
                        "line {}: not in the lesson format, so no agent sees it; add it with `hive ace apply {scope}`",
                        i + 1
                    );
                    out.push(finding("WARN", "lesson-unread", rel, msg));
                }
                crate::ace::Row::Other => {}
            }
        }
        if unknown > 0 {
            let msg = format!(
                "{unknown} lessons have no state record, so they count as unverified, and nobody sees them while a \
                 quarantine rule is active: restore playbook.meta.jsonl if it was lost, else see \
                 `hive ace approve {scope}`"
            );
            out.push(finding("WARN", "lesson-unrecorded", rel, msg));
        }
    }
    out
}

/// Every finding in the vault, or with `staged` those of the staged files, checked as they would be committed.
pub fn lint(vault: &Path, staged: Option<&Staged>) -> Vec<Finding> {
    let cfg = crate::common::load_config(Some(vault.to_path_buf()), None, None, None);
    let projects_root = cfg.projects;
    let walk = crate::vault_files::walk(vault);
    let mut all_files: Vec<String> = walk.files.iter().map(|f| relative(vault, &f.0)).collect();
    // a staged file can be gone from the folder again
    let on_disk: HashSet<String> = all_files.iter().cloned().collect();
    all_files.extend(
        staged
            .iter()
            .flat_map(|s| s.keys())
            .filter(|rel| !on_disk.contains(*rel))
            .cloned(),
    );
    let resolver = Resolver::new(&all_files);

    let mut findings = check_walk(vault, &walk);
    findings.extend(check_trust_files(vault, &all_files, staged));
    let today = chrono::Local::now().date_naive();
    // damaged rules are reported above
    let quarantined = crate::governance::load_rules(vault)
        .map(|rules| crate::governance::quarantined_paths(vault, &rules))
        .unwrap_or_default();

    let mut active_project_notes: HashMap<String, String> = HashMap::new();
    // superseded ADR -> its links
    let mut superseded: Vec<(String, Vec<String>)> = Vec::new();
    let mut stem_counts: HashMap<String, Vec<String>> = HashMap::new();
    let mut memories: HashMap<String, (String, String)> = HashMap::new();
    let mut ratchet_rules = crate::ratchet::load_rules(vault).unwrap_or_default();
    ratchet_rules.retain(|r| r.target == "vault");

    for rel in all_files.iter().filter(|r| r.ends_with(".md")) {
        let full_path = vault.join(rel);
        let bytes = match staged.and_then(|s| s.get(rel)) {
            Some(bytes) => Ok(bytes.clone()),
            None => fs::read(&full_path),
        };
        let content = match bytes.map(crate::vault_files::note_text) {
            Ok(Some(text)) => text,
            Ok(None) => {
                let msg = "not UTF-8, so hive cannot search or check it; save it as UTF-8";
                findings.push(finding("ERROR", "unreadable", rel, msg.into()));
                continue;
            }
            Err(e) => {
                findings.push(finding("ERROR", "unreadable", rel, e.to_string()));
                continue;
            }
        };
        let has_frontmatter = content.starts_with("---") || content.starts_with("\u{feff}---");
        let (meta, _title, body) = parse_note(&content);

        let stem = Path::new(rel)
            .file_stem()
            .and_then(|f| f.to_str())
            .unwrap_or("");
        if !CONVENTIONAL_NAMES.contains(&stem) && !rel.starts_with("journal/") {
            stem_counts
                .entry(stem.to_lowercase())
                .or_default()
                .push(rel.clone());
        }

        findings.extend(check_text(rel, &content, &ratchet_rules));

        // CODEX-04: codices are immutable; a body hash mismatch means someone edited one
        let mut intact_codex = false;
        if meta.get("type").map(String::as_str) == Some("codex") {
            match crate::codex::verify(&content) {
                Some(problem) => findings.push(finding("ERROR", "codex-tampered", rel, problem)),
                None => intact_codex = true,
            }
        }
        findings.extend(check_frontmatter(rel, has_frontmatter, &meta, intact_codex));

        // Sourced claim checks: every agent note; legacy ones WARN, recent ones ERROR
        findings.extend(hygiene::check_source(rel, &meta));
        if rel.starts_with("inbox/") {
            let mtime = hygiene::file_date(&full_path);
            findings.extend(hygiene::check_inbox_stale(rel, &meta, mtime, today));
        }
        findings.extend(hygiene::check_note_length(rel, &content));
        findings.extend(check_caps(rel, &content, &body));

        if rel.ends_with("/_memory.md") && meta.get("status").map(String::as_str) == Some("active")
        {
            if let Some(up) = meta.get("updated") {
                active_project_notes.insert(rel.clone(), up.clone());
            }
        }
        if let Some(slug) = rel
            .strip_prefix("projects/")
            .and_then(|r| r.strip_suffix("/_memory.md"))
            .filter(|s| !s.contains('/'))
        {
            let up = meta.get("updated").cloned().unwrap_or_default();
            memories.insert(slug.to_string(), (up, body.clone()));
        }

        if rel.starts_with("journal/") {
            findings.extend(check_journal(rel, &body));
        }

        let links = links_in(&body);
        if meta.get("type").map(String::as_str) == Some("adr") {
            findings.extend(check_adr_staleness(rel, &content, &projects_root));
            if meta.get("status").map(String::as_str) == Some("superseded") {
                superseded.push((rel.clone(), links.clone()));
            }
        }
        findings.extend(check_links(rel, &links, &resolver, &quarantined));
    }

    for (stem, paths) in stem_counts.into_iter().filter(|(_, p)| p.len() > 1) {
        for p in &paths {
            let msg = format!("basename {stem:?} also in {paths:?}");
            findings.push(finding("WARN", "duplicate-basename", p, msg));
        }
    }

    findings.extend(hygiene::check_runtime(vault));
    findings.extend(hygiene::check_projects_index(vault, &projects_root));
    if let Ok(aw) = fs::read_to_string(vault.join(hygiene::ACTIVE_WORK)) {
        findings.extend(hygiene::check_memory_drift(&aw, &memories));
    }

    for (rel, updated) in active_project_notes {
        let Ok(d) = NaiveDate::parse_from_str(&updated, "%Y-%m-%d") else {
            continue;
        };
        let days = (today - d).num_days();
        if days > STALE_DAYS {
            let msg =
                format!("updated {days} days ago ({updated}); active projects should be refreshed");
            findings.push(finding("WARN", "stale-memory", &rel, msg));
        }
    }

    for (path, links) in &superseded {
        let has_adr_link = links
            .iter()
            .any(|t| resolver.resolve(t).iter().any(|p| p.contains("/adrs/")));
        if !has_adr_link {
            let msg = "superseded ADR must link to its successor ADR".to_string();
            findings.push(finding("ERROR", "superseded-adr-missing-link", path, msg));
        }
    }

    if let Some(staged) = staged {
        findings.retain(|f| staged.contains_key(&f.path));
    }

    // ERROR, WARN, INFO; then path, code
    let sev_order = |s: &str| match s {
        "ERROR" => 0,
        "WARN" => 1,
        _ => 2,
    };
    findings.sort_by(|a, b| {
        sev_order(&a.severity)
            .cmp(&sev_order(&b.severity))
            .then_with(|| a.path.cmp(&b.path))
            .then_with(|| a.code.cmp(&b.code))
    });
    findings
}

pub fn format_report(findings: &[Finding]) -> String {
    let mut counts = [0usize; 3]; // ERROR (0), WARN (1), INFO (2)
    for f in findings {
        match f.severity.as_str() {
            "ERROR" => counts[0] += 1,
            "WARN" => counts[1] += 1,
            _ => counts[2] += 1,
        }
    }
    let head = format!(
        "lint: {} error, {} warn, {} info",
        counts[0], counts[1], counts[2]
    );
    if findings.is_empty() {
        return head;
    }
    let mut lines = vec![head];
    for f in findings {
        lines.push(format!(
            "{:5} {:20} {}: {}",
            f.severity, f.code, f.path, f.message
        ));
    }
    lines.join("\n")
}

/// DETAIL-01: the head line, every ERROR row verbatim, one `{SEV} {code} x{n}` line per WARN/INFO code.
/// Mirrors `lint.format_concise`: rows sort by severity then code (then path for ERROR rows).
pub fn format_concise(findings: &[Finding]) -> String {
    let report = format_report(findings);
    let head = report.lines().next().unwrap_or_default().to_string();
    let sev = |s: &str| match s {
        "ERROR" => 0,
        "WARN" => 1,
        _ => 2,
    };
    let mut errors: Vec<&Finding> = findings.iter().filter(|f| f.severity == "ERROR").collect();
    errors.sort_by(|a, b| a.code.cmp(&b.code).then_with(|| a.path.cmp(&b.path)));
    let mut counts: std::collections::BTreeMap<(u8, &str, &str), usize> = Default::default();
    for f in findings.iter().filter(|f| f.severity != "ERROR") {
        *counts
            .entry((sev(&f.severity), f.severity.as_str(), f.code.as_str()))
            .or_default() += 1;
    }
    let mut lines = vec![head];
    lines.extend(
        errors
            .iter()
            .map(|f| format!("{:5} {:20} {}: {}", f.severity, f.code, f.path, f.message)),
    );
    lines.extend(counts.iter().map(|((_, s, c), n)| format!("{s} {c} x{n}")));
    if !counts.is_empty() {
        lines.push("detail=\"detailed\" lists every finding".to_string());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_concise_collapses_warn_and_info() {
        let f = |s: &str, c: &str, p: &str| Finding {
            severity: s.into(),
            code: c.into(),
            path: p.into(),
            message: "m".into(),
        };
        let findings = vec![
            f("ERROR", "frontmatter-missing", "b.md"),
            f("WARN", "broken-link", "a.md"),
            f("INFO", "orphan", "a.md"),
            f("INFO", "orphan", "c.md"),
        ];
        assert_eq!(
            format_concise(&findings),
            "lint: 1 error, 1 warn, 2 info\nERROR frontmatter-missing  b.md: m\nWARN broken-link x1\nINFO orphan x2\ndetail=\"detailed\" lists every finding"
        );
        assert_eq!(format_concise(&[]), "lint: 0 error, 0 warn, 0 info");
    }

    #[test]
    fn test_secret_detection_in_lint() {
        let temp_dir = std::env::temp_dir().join(format!("hive_lint_test_{}", std::process::id()));
        let _ = fs::create_dir_all(&temp_dir);

        let file = temp_dir.join("secret_note.md");
        fs::write(&file, "---\ntype: note\nproject: proj\nstatus: active\nupdated: 2026-11-24\n---\napi_key = sk-ant-api03-123456789012345678901234").unwrap();

        let findings = lint(&temp_dir, None);
        assert!(findings
            .iter()
            .any(|f| f.code == "secret-detected" && f.severity == "ERROR"));

        let _ = fs::remove_dir_all(&temp_dir);
    }
}
