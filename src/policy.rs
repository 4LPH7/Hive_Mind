//! Quarantine rules and read-path filters (GOV-01/02). Storage and matching only: no audit or write logic,
//! so ace, index, trace and codex can filter without depending on governance.

use crate::quorum::{earned, Meta, MetaMap, PROMOTE_SCORE, STATES};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Field order is the wire order; preserve it for governance record compatibility.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rule {
    pub id: String,
    #[serde(default)]
    pub session: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub since: i64,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub created: i64,
}

pub fn rules_path(vault: &Path) -> PathBuf {
    vault.join("_meta").join("quarantine.jsonl")
}

/// Epoch seconds from "", digits, YYYY-MM-DD (UTC midnight) or an RFC 3339 datetime.
pub fn parse_since(value: &str) -> Result<i64, String> {
    let s = value.trim();
    if s.is_empty() {
        return Ok(0);
    }
    if s.chars().all(|c| c.is_ascii_digit()) {
        return s.parse().map_err(|e| format!("bad --since {s:?}: {e}"));
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d") {
        return Ok(d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp());
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(s) {
        return Ok(dt.timestamp());
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S") {
        return Ok(dt.and_utc().timestamp());
    }
    Err(format!(
        "bad --since {s:?}: use YYYY-MM-DD, an ISO datetime or epoch seconds"
    ))
}

pub fn date_ts(updated: &str) -> i64 {
    parse_since(updated.get(..10).unwrap_or(updated)).unwrap_or(0)
}

/// `q-` and 8 hex digits of what a rule matches, so the same rule always gets the same id.
pub fn rule_id(session: &str, agent: &str, since: i64) -> String {
    let hash = crate::common::sha256(format!("{session}|{agent}|{since}").as_bytes());
    format!("q-{}", &hash[..8])
}

/// The active rules. An error when the file is damaged: nobody can tell then what is quarantined, so callers show
/// nothing instead of everything.
pub fn load_rules(vault: &Path) -> Result<Vec<Rule>, String> {
    let path = rules_path(vault);
    let text = crate::vault_files::read_optional(&path)?;
    parse_rules(&path, &text.unwrap_or_default())
}

/// The rules in `text`. An id that hive made must still fit its rule, which catches a changed letter too.
pub fn parse_rules(path: &Path, text: &str) -> Result<Vec<Rule>, String> {
    static ID: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[\w-]{1,40}$").unwrap());
    static MADE: LazyLock<Regex> = LazyLock::new(|| Regex::new("^q-[0-9a-f]{8}$").unwrap());
    crate::vault_files::rows(path, text, |r: &Rule| {
        if !ID.is_match(&r.id) || (r.session.is_empty() && r.agent.is_empty()) {
            Some("a rule needs an id and a session or an agent")
        } else if MADE.is_match(&r.id) && r.id != rule_id(&r.session, &r.agent, r.since) {
            Some("the id does not belong to this session, agent and time")
        } else {
            None
        }
    })
}

pub fn save(vault: &Path, rules: &[Rule]) -> Result<(), String> {
    let path = rules_path(vault);
    if rules.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                Err(format!("cannot remove {}: {e}", path.display()))
            }
            _ => Ok(()),
        };
    }
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let mut out = String::new();
    for r in rules {
        out.push_str(&serde_json::to_string(r).map_err(|e| e.to_string())?);
        out.push('\n');
    }
    let tmp = path.with_extension("jsonl.tmp");
    std::fs::write(&tmp, out).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

pub fn rule_matches(rule: &Rule, session: &str, agent: &str, ts: i64) -> bool {
    (rule.session.is_empty() || rule.session == session)
        && (rule.agent.is_empty() || rule.agent == agent)
        && ts >= rule.since
}

pub fn is_quarantined(rules: &[Rule], session: &str, agent: &str, ts: i64) -> bool {
    rules.iter().any(|r| rule_matches(r, session, agent, ts))
}

/// One of the files that hold lessons. A note elsewhere may have the same name, and is a note like any other.
pub fn is_playbook(rel: &str) -> bool {
    let project = |folder: &str| {
        folder
            .strip_prefix("projects/")
            .is_some_and(|p| !p.contains('/'))
    };
    rel.strip_suffix("/playbook.md")
        .is_some_and(|folder| folder == "_meta" || project(folder))
}

/// The notes a rule can quarantine, with their kind: `inbox`, `codices` or, for all others, `notes`. A playbook is
/// not one of them: its header names no author, and its lessons are judged one by one (`bullet_hidden`).
pub fn note_files(vault: &Path) -> Vec<(&'static str, PathBuf)> {
    let files = crate::vault_files::walk(vault).files.into_iter();
    files
        .filter_map(|(path, _)| {
            let rel = path.strip_prefix(vault).unwrap_or(&path).to_string_lossy();
            let rel = rel.replace('\\', "/");
            if !rel.ends_with(".md") || is_playbook(&rel) {
                return None;
            }
            let kind = match rel.split('/').next() {
                Some("inbox") => "inbox",
                Some("codices") => "codices",
                _ => "notes",
            };
            Some((kind, path))
        })
        .collect()
}

pub fn source_session(source: &str) -> String {
    static SESSION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bsession\s+(\S+)").unwrap());
    SESSION
        .captures(source)
        .map(|c| c[1].to_string())
        .unwrap_or_default()
}

/// (session, agent, ts) of a note from its frontmatter: who wrote it last, by its own word.
pub fn note_origin(text: &str) -> (String, String, i64) {
    let (meta, _, _) = crate::note::parse_note(text);
    let get = |k: &str| meta.get(k).cloned().unwrap_or_default();
    (
        source_session(&get("source")),
        get("agent"),
        date_ts(&get("updated")),
    )
}

// ---------------------------------------------------------------- GOV-02 read-path filters

/// Vault-relative posix paths of the notes that an active rule matches.
pub fn quarantined_paths(vault: &Path, rules: &[Rule]) -> std::collections::HashSet<String> {
    if rules.is_empty() {
        return Default::default();
    }
    note_files(vault)
        .into_iter()
        .filter(|(_, p)| {
            std::fs::read_to_string(p).is_ok_and(|t| {
                let (s, a, ts) = note_origin(&t);
                is_quarantined(rules, &s, &a, ts)
            })
        })
        .filter_map(|(_, p)| {
            p.strip_prefix(vault)
                .ok()
                .map(|r| r.to_string_lossy().replace('\\', "/"))
        })
        .collect()
}

/// The active rule that hides a note with this header; playbooks as in `note_files`.
pub fn hiding_rule<'a>(
    rules: &'a [Rule],
    rel_path: &str,
    source: &str,
    agent: &str,
    updated: &str,
) -> Option<&'a Rule> {
    let (session, ts) = (source_session(source), date_ts(updated));
    let mut covers = rules.iter().filter(|_| !is_playbook(rel_path));
    covers.find(|r| rule_matches(r, &session, agent, ts))
}

/// An indexed note whose origin an active rule matches (from index columns).
pub fn note_hidden(
    rules: &[Rule],
    rel_path: &str,
    source: &str,
    agent: &str,
    updated: &str,
) -> bool {
    hiding_rule(rules, rel_path, source, agent, updated).is_some()
}

/// The record of each of the `lessons` in `playbook`, as readers go by it. A lesson without one has proven nothing, nor
/// have two lessons that share an id. Votes of quarantined sessions do not count: a lesson they had proven is as
/// unproven as the rest of its evidence leaves it. The file keeps those votes, so lifting the rule brings them back.
/// ponytail: a lesson that needed a higher score than PROMOTE_SCORE (it had a canonical rival) is judged by the usual
/// one here; pass the conflict gates in if such a lesson ever has to fall back too.
pub fn lesson_states(
    rules: &[Rule],
    playbook: &Path,
    lessons: &HashMap<String, Vec<crate::ace::Bullet>>,
) -> Result<MetaMap, String> {
    let rank = |state: &str| STATES.iter().position(|s| *s == state);
    let mut records = crate::quorum::load(&crate::quorum::meta_path(playbook))?;
    let mut states = MetaMap::new();
    for b in lessons.values().flatten() {
        // taken out: a second lesson with this id finds none
        let mut m = records
            .remove(&b.id)
            .unwrap_or_else(|| Meta::unrecorded(&b.id));
        if !rules.is_empty() && m.state != "retired" {
            let with = earned(&m, PROMOTE_SCORE);
            m.evidence
                .retain(|e| !is_quarantined(rules, &e.session, &e.agent, e.ts.unwrap_or(0)));
            let without = earned(&m, PROMOTE_SCORE);
            // a state the votes never earned (approved by hand) does not hang on them
            if rank(without) < rank(with) && rank(without) < rank(&m.state) {
                m.state = without.into();
            }
        }
        states.insert(b.id.clone(), m);
    }
    Ok(states)
}

/// A playbook.md that still holds a quarantined bullet. Search quotes the file, so the whole file is hidden; its
/// other lessons still reach agents through lesson selection.
pub fn playbook_hidden(vault: &Path, rules: &[Rule], rel_path: &str) -> bool {
    if rules.is_empty() || !is_playbook(rel_path) {
        return false;
    }
    let path = vault.join(rel_path);
    let states = std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|text| lesson_states(rules, &path, &crate::ace::parse(&text)));
    states.map_or(true, |m| m.values().any(|m| bullet_hidden(rules, Some(m))))
}

/// A scout/quorum bullet whose origin an active rule matches. One of unknown origin may be just the lesson a rule was
/// made for, so it stays hidden as well while there is a rule.
pub fn bullet_hidden(rules: &[Rule], rec: Option<&crate::quorum::Meta>) -> bool {
    rec.is_some_and(|m| {
        !rules.is_empty()
            && matches!(m.state.as_str(), "scout" | "quorum")
            && (m.unknown()
                || is_quarantined(rules, &m.origin_session, &m.origin_agent, m.origin_ts))
    })
}
