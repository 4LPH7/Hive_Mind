use crate::common::validate_slug;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

mod delta;
mod lock;
mod playbook;
mod select;
mod source;
pub use delta::*;
pub use lock::*;
pub use playbook::*;
pub use select::*;
use source::*;

pub const SECTIONS: &[(&str, &str)] = &[
    ("strategies", "str"),
    ("pitfalls", "pit"),
    ("commands", "cmd"),
    ("conventions", "con"),
];

pub const MAX_BULLET_CHARS: usize = 300;
pub const MAX_ADDS_PER_APPLY: usize = 5;
pub const MAX_BULLETS: usize = 80;
pub const DUP_JACCARD: f64 = 0.75;
pub const PRUNE_MARGIN: i64 = 3;
pub const INJECT_LIMIT: usize = 12;

pub use crate::secrets::{is_secret, scrub_secrets};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bullet {
    pub id: String,
    #[serde(default)]
    pub seen: i64,
    #[serde(default)]
    pub updated: Option<String>,
    #[serde(default)]
    pub explicit_updated: Option<String>,
    pub helpful: i64,
    pub harmful: i64,
    pub content: String,
}

pub fn bullet_decay(b: &Bullet, today: chrono::NaiveDate) -> i64 {
    if b.helpful > 0 || b.seen < 10 {
        return 0;
    }
    if let Some(up_str) = &b.updated {
        if let Ok(b_date) = chrono::NaiveDate::parse_from_str(up_str, "%Y-%m-%d") {
            let days = (today - b_date).num_days();
            if days > 30 {
                return std::cmp::max(3, (days - 30) / 10 + 1);
            }
        }
    }
    0
}

/// Lowercased words of any script, without single Latin letters but with every number.
fn claim_words(text: &str) -> HashSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 1 || w.contains(|c: char| c.is_ascii_digit()))
        .map(str::to_lowercase)
        .collect()
}

/// `quorum::polarity` plus the plain negations it leaves out.
fn negated(text: &str) -> bool {
    static NEGATION: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:not|no|nor|without)\b|n['\u{2019}]t\b").unwrap()
    });
    crate::quorum::polarity(text) || NEGATION.is_match(text)
}

/// One lesson has every word of the other and at most a quarter more. A swapped word ("never" for "always", another
/// port, crate or environment) makes it a different lesson, not one more vote for this one.
fn near_duplicate(a: &str, b: &str) -> bool {
    let (mut small, mut large) = (claim_words(a), claim_words(b));
    if small.len() > large.len() {
        std::mem::swap(&mut small, &mut large);
    }
    !small.is_empty()
        && small.is_subset(&large)
        && small.len() as f64 >= DUP_JACCARD * large.len() as f64
        && negated(a) == negated(b)
}

/// Each names a number the other lacks: "port 5432" and "port 6432" are two claims.
fn numbers_disagree(a: &str, b: &str) -> bool {
    let numbers = |s: &str| -> HashSet<String> {
        let mut words = claim_words(s);
        words.retain(|w| w.contains(|c: char| c.is_ascii_digit()));
        words
    };
    let (a, b) = (numbers(a), numbers(b));
    !a.is_subset(&b) && !b.is_subset(&a)
}

pub fn scope_path(vault: &Path, scope: &str) -> Result<PathBuf, String> {
    let s = validate_slug(scope)?;
    if s == "global" {
        Ok(vault.join("_meta").join("playbook.md"))
    } else {
        Ok(vault.join("projects").join(&s).join("playbook.md"))
    }
}

pub fn apply(sections: &mut HashMap<String, Vec<Bullet>>, ops: &DeltaOps) -> Result<usize, String> {
    apply_reserving(
        sections,
        ops,
        &crate::quorum::MetaMap::new(),
        &mut Vec::new(),
        &mut std::collections::BTreeMap::new(),
    )
}

/// ADR 0011 decision 8: when a playbook is over MAX_BULLETS, keep the most valuable ones and drop the rest,
/// lines kept in place. Value, highest first: quorum state (canonical > quorum > scout), evidence score, net
/// counters (helpful - harmful; what a legacy bullet without evidence has), age (newer, by origin_ts, then
/// by id number). Ids in `fresh` (this apply's ADDs) are never dropped by the apply that added them, so a
/// full playbook still takes a new lesson in place of its least valuable one.
fn enforce_cap(
    sections: &mut HashMap<String, Vec<Bullet>>,
    meta: &crate::quorum::MetaMap,
    fresh: &HashSet<String>,
) {
    let total: usize = sections.values().map(Vec::len).sum();
    if total <= MAX_BULLETS {
        return;
    }
    let rank = |state: &str| match state {
        "canonical" => 3,
        "quorum" => 2,
        "scout" => 1,
        _ => 0,
    };
    let mut ranked: Vec<(u8, f64, i64, i64, &str)> = sections
        .values()
        .flatten()
        .filter(|b| !fresh.contains(&b.id))
        .map(|b| {
            let rec = meta.get(&b.id);
            (
                rank(crate::quorum::state_of(meta, &b.id)),
                rec.map(crate::quorum::score).unwrap_or(0.0),
                b.helpful - b.harmful,
                rec.map(|r| r.origin_ts).unwrap_or(0),
                b.id.as_str(),
            )
        })
        .collect();
    // highest value first; f64 by total_cmp, ids by their number then text, so ties never depend on order
    let num = |id: &str| id.rsplit('-').next().and_then(|n| n.parse::<u64>().ok());
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(b.1.total_cmp(&a.1))
            .then((b.2, b.3).cmp(&(a.2, a.3)))
            .then_with(|| (num(b.4), b.4).cmp(&(num(a.4), a.4)))
    });
    let room = MAX_BULLETS.saturating_sub(total - ranked.len());
    let drop: HashSet<String> = ranked.iter().skip(room).map(|r| r.4.to_string()).collect();
    for bullets in sections.values_mut() {
        bullets.retain(|b| !drop.contains(&b.id));
    }
}

/// `apply`, but new ids also skip every id in `meta` (retired ids from the quorum sidecar are never
/// reissued), and ids an ADD reinforced as a near-duplicate are pushed to `reinforced` (QUOR-03
/// confirmations). `refs` gets each added id's format-checked failure_ref ("" when none) and each reinforced id's
/// ref when one was given (RATCHET-01). The source check is not here: `apply_with_lock` runs `check_adds` first,
/// which refuses every ADD, near-duplicates included, whose ref is not a strict source. `meta` also ranks
/// bullets for the cap (`enforce_cap`).
pub fn apply_reserving(
    sections: &mut HashMap<String, Vec<Bullet>>,
    ops: &DeltaOps,
    meta: &crate::quorum::MetaMap,
    reinforced: &mut Vec<String>,
    refs: &mut std::collections::BTreeMap<String, String>,
) -> Result<usize, String> {
    let mut changed = 0usize;
    let mut fresh: HashSet<String> = HashSet::new();

    // 1. Process TAG
    if let Some(tags) = &ops.tag {
        for t in tags {
            let mut found = false;
            for bullets in sections.values_mut() {
                if let Some(b) = bullets.iter_mut().find(|b| b.id == t.id) {
                    found = true;
                    let sign = if t.undo { -1 } else { 1 };
                    if let Some(h) = t.helpful {
                        b.helpful = (b.helpful + sign * h).max(0); // small: see MAX_COUNT
                        b.seen = b.seen.max(b.helpful + b.harmful);
                        changed += 1;
                    }
                    if let Some(h) = t.harmful {
                        b.harmful = (b.harmful + sign * h).max(0);
                        b.seen = b.seen.max(b.helpful + b.harmful);
                        changed += 1;
                    }
                }
            }
            if !found && !t.undo && t.id.starts_with("skill:") {
                let tag_str = if t.helpful.unwrap_or(0) > 0 {
                    "helpful"
                } else {
                    "harmful"
                };
                let skill_name = &t.id[6..];
                let _ = crate::ledger::record(
                    &crate::ledger::default_ledger_path(),
                    "skill_feedback",
                    skill_name,
                    tag_str,
                    &[],
                    &[],
                    0.0,
                    None,
                    None,
                );
                changed += 1;
            }
        }
    }

    // 2. Process REMOVE
    if let Some(removes) = &ops.remove {
        let remove_set: HashSet<&str> = removes.iter().map(|s| s.as_str()).collect();
        for bullets in sections.values_mut() {
            let before = bullets.len();
            bullets.retain(|b| !remove_set.contains(b.id.as_str()));
            changed += before - bullets.len();
        }
    }

    // 3. Process ADD
    if let Some(adds) = &ops.add {
        let add_slice = if adds.len() > MAX_ADDS_PER_APPLY {
            &adds[..MAX_ADDS_PER_APPLY]
        } else {
            adds.as_slice()
        };

        for a in add_slice {
            let sec_name = a.section.to_lowercase();
            let content = a.content.trim();
            if add_problem(&sec_name, content).is_some() {
                continue; // `check_adds` has refused the delta with the reason
            }

            let bullets = sections.get_mut(&sec_name).unwrap();

            // Near-duplicate: reinforce seen counter, NOT helpful
            if let Some(existing) = bullets
                .iter_mut()
                .find(|b| near_duplicate(&b.content, content))
            {
                existing.seen += 1;
                reinforced.push(existing.id.clone());
                let r = crate::quorum::valid_failure_ref(a.failure_ref.as_deref().unwrap_or(""));
                if !r.is_empty() {
                    refs.insert(existing.id.clone(), r);
                }
                changed += 1;
                continue;
            }

            // Generate new ID
            let prefix = SECTIONS.iter().find(|&&(s, _)| s == sec_name).unwrap().1;
            let mut next_num = 1;
            for id in bullets.iter().map(|b| &b.id).chain(meta.keys()) {
                if let Some(num_str) = id.strip_prefix(&format!("{}-", prefix)) {
                    if let Ok(num) = num_str.parse::<usize>() {
                        if num >= next_num {
                            next_num = num + 1;
                        }
                    }
                }
            }
            let new_id = format!("{}-{:05}", prefix, next_num);
            let today_str = chrono::Local::now().format("%Y-%m-%d").to_string();
            refs.insert(
                new_id.clone(),
                crate::quorum::valid_failure_ref(a.failure_ref.as_deref().unwrap_or("")),
            );
            fresh.insert(new_id.clone());
            bullets.push(Bullet {
                id: new_id,
                seen: 1,
                updated: Some(today_str),
                explicit_updated: None,
                helpful: 0,
                harmful: 0,
                content: content.to_string(),
            });
            changed += 1;
        }
    }

    // 4. Prune harmful bullets. ADR 0011 decision 6 replaced pruning by decay (gated on `seen`, which
    // injection never moves): an unhelpful canonical bullet now drops to quorum by exposure (`demote_exposed`)
    for bullets in sections.values_mut() {
        bullets.retain(|b| b.harmful < b.helpful + PRUNE_MARGIN);
    }

    // 5. Enforce MAX_BULLETS cap (ADR 0011 decision 8)
    enforce_cap(sections, meta, &fresh);

    Ok(changed)
}

/// Why an ADD cannot be stored; None when it can.
fn add_problem(section: &str, content: &str) -> Option<String> {
    let length = content.chars().count();
    if !SECTIONS.iter().any(|&(s, _)| s == section) {
        let known: Vec<&str> = SECTIONS.iter().map(|&(s, _)| s).collect();
        Some(format!("unknown section; use {}", known.join(", ")))
    } else if content.is_empty() {
        Some("empty lesson".into())
    } else if content.contains(crate::common::LINE_BREAKS) {
        Some("a lesson is one line; remove the line breaks".into())
    } else if length > MAX_BULLET_CHARS {
        Some(format!("{length} characters; max {MAX_BULLET_CHARS}"))
    } else if is_secret(content) {
        Some("looks like it holds a secret; name where the secret lives instead".into())
    } else {
        None
    }
}

fn snippet(content: &str) -> String {
    let s: String = content.trim().chars().take(60).collect();
    if s.len() < content.trim().len() {
        format!("{s}...")
    } else {
        s
    }
}

/// ADR 0011 decision 9: the first bullet in any section (SECTIONS order, then playbook order) with the same
/// polarity as `content`, no contradicting number and >= MIN_SHARED_ANCHORS shared anchors, as (section, id,
/// shared anchors).
fn duplicate_of(
    sections: &HashMap<String, Vec<Bullet>>,
    content: &str,
) -> Option<(&'static str, String, Vec<String>)> {
    let mine = crate::quorum::anchors(content);
    if mine.len() < crate::quorum::MIN_SHARED_ANCHORS {
        return None;
    }
    let neg = negated(content);
    SECTIONS.iter().find_map(|&(name, _)| {
        sections.get(name).into_iter().flatten().find_map(|b| {
            let shared: Vec<String> = crate::quorum::anchors(&b.content)
                .intersection(&mine)
                .cloned()
                .collect();
            (shared.len() >= crate::quorum::MIN_SHARED_ANCHORS
                && negated(&b.content) == neg
                && !numbers_disagree(&b.content, content))
            .then(|| (name, b.id.clone(), shared))
        })
    })
}

/// Opening of hive's own per-ADD rejection and of the line every rejected apply ends with, written by `check_adds`.
const ADD_REJECTED: &str = "ADD rejected (";
const NOTHING_APPLIED: &str = "ace: nothing was applied";
/// The refusal of every failure_ref that is not a commit sha (`err:`, `session:`, `PR#8`, empty, any other token).
const SOURCE_REFUSED: &str = "only a commit sha is accepted as a lesson source (commit:<7-40 hex>, in the vault or the scope's project repo); to record a failing run, use hive ledger score-run, which counts as credit only";

/// ADR 0011 decisions 7 and 9: every ADD must be storable (`add_problem`) and cite its failure, a new lesson and a
/// near-duplicate that would reinforce a bullet alike; a new lesson must not restate a bullet of any section. The
/// only accepted source is a commit sha that exists in the vault's own repo or the scope's project repo. All
/// problems are reported at once and nothing is applied.
///
/// Threat model: this stops an honest agent from adding an unsourced lesson by mistake. It authenticates
/// nothing: a local agent with shell access can forge a commit or any ledger row. Failing runs are credit only
/// (`hive ledger score-run` records them as outcomes) and never source a lesson. Residual: a commit proves only
/// that it exists, not that it relates to the lesson.
fn check_adds(
    vault: &Path,
    projects: &Path,
    scope: &str,
    sections: &HashMap<String, Vec<Bullet>>,
    ops: &DeltaOps,
) -> Result<(), String> {
    // ADDs run after the delta's REMOVEs (`apply_reserving`): check them against the playbook as they see it
    let mut view = sections.clone();
    for bullets in view.values_mut() {
        bullets.retain(|b| !ops.remove.iter().flatten().any(|r| *r == b.id));
    }
    let sections = &view;
    let adds = ops.add.as_deref().unwrap_or_default();
    let mut errors = Vec::new();
    if adds.len() > MAX_ADDS_PER_APPLY {
        errors.push(format!(
            "ace: {} ADDs in one delta; max {MAX_ADDS_PER_APPLY}",
            adds.len()
        ));
    }
    // every ADD is checked, near-duplicates included (they reinforce, but must cite a source too)
    for a in adds {
        let (sec, content) = (a.section.to_lowercase(), a.content.trim());
        let what = format!(
            "{ADD_REJECTED}{sec}: {:?})",
            snippet(&scrub_secrets(content))
        );
        if let Some(why) = add_problem(&sec, content) {
            errors.push(format!("{what}: {why}"));
            continue;
        }
        let r = a.failure_ref.as_deref().unwrap_or("").trim();
        // a near-duplicate is not a restated lesson (it reinforces): only a new ADD gets the duplicate check
        let reinforces = sections[&sec]
            .iter()
            .any(|b| near_duplicate(&b.content, content));
        if let Some((dsec, id, shared)) = duplicate_of(sections, content).filter(|_| !reinforces) {
            let shared = shared
                .iter()
                .map(|s| format!("`{s}`"))
                .collect::<Vec<_>>()
                .join(", ");
            errors.push(format!(
                "{what}: duplicates {id} ({dsec}), same polarity, shares {shared}; \
                 TAG {id} helpful instead of adding a second lesson"
            ));
            continue;
        }
        if !crate::quorum::strict_source(r) {
            errors.push(format!("{what}: failure_ref {r:?}: {SOURCE_REFUSED}"));
            continue;
        }
        if let Some(sha) = crate::quorum::commit_sha(r) {
            if let Err(why) = commit_found(vault, projects, scope, sha) {
                errors.push(format!("{what}: failure_ref {r:?}: {why}"));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{}\n{NOTHING_APPLIED}; fix the rejected ADDs (or drop them) and apply again",
            errors.join("\n")
        ))
    }
}

/// ADR 0011 decision 6, run by every apply under the playbook lock: canonical bullets of `scope` shown to
/// STALE_EXPOSURES sessions since their last evidence drop to quorum. Counts start at the ledger's deploy
/// marker (written by the first apply that finds none, which then demotes nothing). Only sessions that
/// produced an outcome (`session_scored`) count: without outcomes flowing no bullet could earn evidence, so
/// nothing demotes. At least INJECT_LIMIT canonical bullets stay (`quorum::demote_stale` floor).
fn demote_exposed(
    vault: &Path,
    ledger: &Path,
    scope: &str,
    meta: &crate::quorum::MetaMap,
    live: &HashSet<String>,
) -> (crate::quorum::MetaMap, Vec<String>) {
    let text = match crate::ledger::read_text(ledger) {
        Ok(text) => text,
        Err(e) => {
            eprintln!("ace: {scope}: staleness not checked: {e}");
            return (meta.clone(), Vec::new());
        }
    };
    let Some(epoch) = crate::exposure::epoch(&text) else {
        crate::ledger::record(
            ledger,
            crate::exposure::EPOCH_EVENT,
            "",
            "ADR 0011 decision 6: exposure staleness counts from here",
            &[],
            &[],
            0.0,
            None,
            None,
        );
        return (meta.clone(), Vec::new());
    };
    let slug = crate::common::slugify(scope);
    let mut scopes = vec!["global".to_string()];
    if slug != "global" {
        scopes.push(slug.clone());
    }
    let books = crate::scoring::load_books(vault, &scopes);
    let scored = crate::scoring::outcome_sessions(&crate::exposure::scored_rows(&text));
    let mut rows = crate::exposure::rows_in(&text, &epoch);
    rows.retain(|r| scored.contains(r.session_id.as_ref()));
    let shown = crate::exposure::exposures(&rows, &books);
    let live: Vec<String> = live.iter().cloned().collect();
    crate::quorum::demote_stale(meta, &live, &epoch, INJECT_LIMIT, |id, since| {
        crate::exposure::shown_since(&shown, &slug, id, since)
    })
}

/// Merge `ops` into `scope` under the playbook lock and keep the quorum sidecar in step. `ledger` is read
/// for the ADR 0011 staleness counts; a missing ledger is an empty one.
pub fn apply_with_lock(
    vault: &Path,
    ledger: &Path,
    scope: &str,
    ops: &DeltaOps,
) -> Result<usize, String> {
    let path = scope_path(vault, scope)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let _lock = PlaybookLock::acquire(&path, std::time::Duration::from_secs(30))?;
    let mut sections = load(vault, scope)?;
    let projects = crate::common::load_config(None, None, None, None).projects;
    check_adds(vault, &projects, scope, &sections, ops)?;
    let ids = |s: &HashMap<String, Vec<Bullet>>| -> std::collections::HashSet<String> {
        s.values().flatten().map(|b| b.id.clone()).collect()
    };
    let before = ids(&sections);
    let meta_file = crate::quorum::meta_path(&path);
    let loaded = crate::quorum::load(&meta_file)?;
    // an undone (replaced) green credit takes its `test_pass` evidence with it; trusted-only fields, so a
    // delta from an agent never drops evidence
    let drops: Vec<crate::quorum::EvidenceDrop> = ops
        .tag
        .iter()
        .flatten()
        .filter(|t| t.undo)
        .filter_map(|t| {
            Some((
                t.id.clone(),
                t.session.clone()?,
                t.evidence.clone()?,
                t.head.clone()?,
            ))
        })
        .collect();
    let meta = crate::quorum::drop_evidence(&loaded, &drops);
    let dropped = meta != loaded;
    let mut reinforced = Vec::new();
    let mut refs = std::collections::BTreeMap::new();
    let changed = apply_reserving(&mut sections, ops, &meta, &mut reinforced, &mut refs)?;
    save(vault, scope, &sections, None)?;
    let mut removed: Vec<String> = ops.remove.iter().flatten().cloned().collect();
    removed.retain(|id| before.contains(id));
    if let (Some(why), false) = (&ops.reason, removed.is_empty()) {
        let slug = crate::common::slugify(scope);
        let refs: Vec<String> = removed
            .iter()
            .map(|id| crate::ledger::scoped_ref(&slug, id))
            .collect();
        crate::ledger::record(ledger, "remove", &slug, why, &[], &refs, 0.0, None, None);
    }
    // QUOR-01/PROV-04: state + origin sidecar, written under the same lock
    let after = ids(&sections);
    let mut added: Vec<String> = after.difference(&before).cloned().collect();
    let mut pruned: Vec<String> = before.difference(&after).cloned().collect();
    let (session, agent) = (
        crate::ledger::resolve_session(None),
        crate::ledger::resolve_agent(None),
    );
    // QUOR-02 evidence: helpful tags on live bullets
    let evidence: Vec<crate::quorum::Tag> = ops
        .tag
        .iter()
        .flatten()
        .filter(|t| !t.undo && t.helpful.unwrap_or(0) > 0 && after.contains(&t.id))
        .map(|t| crate::quorum::Tag {
            id: t.id.clone(),
            session: t.session.clone().unwrap_or_else(|| session.clone()),
            agent: agent.clone(),
            hint: t.evidence.clone().unwrap_or_default(),
            ts: t.ts,
            head: t.head.clone(),
        })
        // QUOR-03: another session independently proposing the same lesson is a confirmation
        .chain(
            reinforced
                .iter()
                .filter(|id| after.contains(*id))
                .map(|id| crate::quorum::Tag {
                    id: id.clone(),
                    session: session.clone(),
                    agent: agent.clone(),
                    hint: String::new(),
                    ts: None,
                    head: None,
                }),
        )
        .collect();
    // QUOR-04: conflicts inside this playbook gate promotion and are reported; lines are never touched
    let bullets: Vec<(String, String)> = sections
        .values()
        .flatten()
        .map(|b| (b.id.clone(), b.content.clone()))
        .collect();
    let pairs = crate::quorum::conflicts(&bullets);
    let mut meta = meta;
    let touched = !added.is_empty() || !pruned.is_empty() || !evidence.is_empty();
    if touched {
        added.sort();
        pruned.sort();
        let now = chrono::Utc::now().timestamp();
        let base = crate::quorum::cite(
            &crate::quorum::reconcile(&meta, &added, &pruned, &session, &agent, now),
            &refs,
            &added,
        );
        let gates = crate::quorum::gates(&base, &pairs);
        meta = crate::quorum::displace(
            &base,
            &crate::quorum::add_evidence(&base, &evidence, &gates),
            &pairs,
        );
    }
    let (meta, demoted) = demote_exposed(vault, ledger, scope, &meta, &after);
    if !demoted.is_empty() {
        eprintln!(
            "ace: {scope}: {demoted:?} shown to >= {} sessions since their last evidence: now quorum (kept; \
             new evidence promotes them again)",
            crate::quorum::STALE_EXPOSURES
        );
    }
    if touched || dropped || !demoted.is_empty() {
        crate::quorum::save(&meta_file, &meta)?;
    }
    if let Err(e) = refresh_report(vault, scope, &pairs, &meta) {
        eprintln!("ace: {scope}: lessons saved, but not the list of conflicts: {e}");
    }
    Ok(changed)
}

fn refresh_report(
    vault: &Path,
    scope: &str,
    pairs: &[crate::quorum::Conflict],
    meta: &crate::quorum::MetaMap,
) -> Result<(), String> {
    crate::quorum::write_report(
        &vault.join("_meta").join("_conflicts.md"),
        &crate::common::slugify(scope),
        pairs,
        meta,
        &chrono::Local::now().format("%Y-%m-%d").to_string(),
    )
}

/// The bullets of `scope` of unknown origin, in playbook order: written by hand or before 2.7, or their record was
/// lost. With `accept` they become canonical on the word of whoever runs it: nothing else vouches for them.
pub fn approve_with_lock(vault: &Path, scope: &str, accept: bool) -> Result<Vec<Bullet>, String> {
    let path = scope_path(vault, scope)?;
    let _lock = PlaybookLock::acquire(&path, std::time::Duration::from_secs(30))?;
    let sections = load(vault, scope)?;
    let meta_file = crate::quorum::meta_path(&path);
    let mut meta = crate::quorum::load(&meta_file)?;
    let mut found: Vec<Bullet> = SECTIONS
        .iter()
        .flat_map(|(name, _)| sections[*name].clone())
        .collect();
    found.retain(|b| meta.get(&b.id).is_none_or(|m| m.unknown()));
    if accept && !found.is_empty() {
        for b in &found {
            let blank = || crate::quorum::Meta::unrecorded(&b.id);
            let rec = meta.entry(b.id.clone()).or_insert_with(blank);
            rec.state = "canonical".into();
        }
        crate::quorum::save(&meta_file, &meta)?;
    }
    Ok(found)
}

/// QUOR-06: record a cross-agent verification of `bullet_id` backed by an artifact sha256. Counts as `verify`
/// (1.5) only from a different agent and session than the lesson's author, else as the plain kind. Same lock,
/// conflict gates and displacement as `apply_with_lock`. Returns the bullet's updated record.
pub fn verify_with_lock(
    vault: &Path,
    scope: &str,
    bullet_id: &str,
    artifact_sha: &str,
) -> Result<crate::quorum::Meta, String> {
    let path = scope_path(vault, scope)?;
    let _lock = PlaybookLock::acquire(&path, std::time::Duration::from_secs(30))?;
    let sections = load(vault, scope)?;
    let bullets: Vec<(String, String)> = sections
        .values()
        .flatten()
        .map(|b| (b.id.clone(), b.content.clone()))
        .collect();
    if !bullets.iter().any(|(id, _)| id == bullet_id) {
        return Err(format!("verify: no bullet {bullet_id} in {scope}"));
    }
    let meta_file = crate::quorum::meta_path(&path);
    let meta = crate::quorum::load(&meta_file)?;
    let pairs = crate::quorum::conflicts(&bullets);
    if meta.get(bullet_id).is_some_and(|rec| {
        rec.evidence
            .iter()
            .any(|e| e.kind == "verify" && e.artifact.as_deref() == Some(artifact_sha))
    }) {
        refresh_report(vault, scope, &pairs, &meta)?;
        return Err(format!(
            "verify: artifact already verified for {bullet_id}. Supply fresh evidence."
        ));
    }
    let tag = crate::quorum::Tag {
        id: bullet_id.to_string(),
        session: crate::ledger::resolve_session(None),
        agent: crate::ledger::resolve_agent(None),
        hint: format!("verify:{artifact_sha}"),
        ts: None,
        head: None,
    };
    let gates = crate::quorum::gates(&meta, &pairs);
    let updated = crate::quorum::add_evidence(&meta, &[tag], &gates);
    let previous = meta.get(bullet_id).map_or(0, |r| r.evidence.len());
    if updated[bullet_id].evidence.len() == previous {
        refresh_report(vault, scope, &pairs, &meta)?;
        return Err(format!(
            "verify: session already recorded this evidence kind for {bullet_id}; no credit added"
        ));
    }
    let meta = crate::quorum::displace(&meta, &updated, &pairs);
    crate::quorum::save(&meta_file, &meta)?;
    if let Err(e) = refresh_report(vault, scope, &pairs, &meta) {
        eprintln!("warning: verification saved, conflict report refresh failed: {e}. Retry to refresh without extra credit.");
    }
    meta.get(bullet_id)
        .cloned()
        .ok_or_else(|| format!("verify: {bullet_id} has no record"))
}

/// Applies a delta under the playbook lock and records what it did: the ids it added (for provenance) and the
/// playbook's content sha. Returns the number of changes. The CLI and any other caller use this one path.
pub fn apply_recorded(
    vault: &Path,
    ledger: &Path,
    scope: &str,
    ops: &DeltaOps,
) -> Result<usize, String> {
    let ids = |v: &Path| -> HashSet<String> {
        load(v, scope)
            .map(|s| s.values().flatten().map(|b| b.id.clone()).collect())
            .unwrap_or_default()
    };
    let before = ids(vault);
    let changed = apply_with_lock(vault, ledger, scope, ops)?;
    let mut added: Vec<String> = ids(vault).difference(&before).cloned().collect();
    added.sort();
    let content_sha = scope_path(vault, scope)
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .map(|b| crate::common::sha256(&b))
        .unwrap_or_default();
    let cwd = std::env::current_dir().unwrap_or_default();
    crate::ledger::record_ace_apply(
        ledger,
        scope,
        &added,
        &content_sha,
        &crate::ledger::repo_head(&cwd),
    );
    Ok(changed)
}

#[cfg(test)]
#[path = "ace_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "ace_source_tests.rs"]
mod source_tests;
