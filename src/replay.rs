//! `hive replay` (ADR 0011 decision 1): replays a ledger and a vault through select, credit and staleness and
//! prints the ADR targets. Read-only: credit is simulated on in-memory sidecars, nothing is written. Run it on
//! copies anyway. Deterministic: `today` defaults to the last ledger day, never the wall clock.

use crate::ledger::{read_ledger, LedgerEntry};
use crate::scoring::{is_ambiguous, load_books, resolve_refs, session_plan, targets, Books};
use chrono::NaiveDate;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::exposure::STALE_EXPOSURES;

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub rows: usize,
    pub first_day: NaiveDate,
    pub last_day: NaiveDate,
    pub window_start: NaiveDate,
    pub today: NaiveDate,
    pub days: i64,
    pub inject_sessions: usize,
    pub scored_sessions: usize,
    pub injected_raw: usize,
    pub injected_injectable: usize,
    pub injectable: usize,
    pub ambiguous_bare: usize,
    pub selected: usize,
    /// distinct bullets the selection reaches when every inject session of the window is replayed through it
    pub reached: usize,
    pub promotions: usize,
    pub stale_canonical: usize,
    /// decision 6 on this ledger: demotions an apply makes now, with the deploy marker (the ledger's, else
    /// written now), and what counting legacy history from zero would have demoted
    pub demoted_at_deploy: usize,
    pub demoted_from_zero: usize,
    pub render_identical: bool,
    pub select_identical: bool,
}

fn ratio(n: usize, d: usize) -> f64 {
    if d == 0 {
        0.0
    } else {
        n as f64 / d as f64
    }
}

impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let weeks = self.days as f64 / 7.0;
        writeln!(
            f,
            "replay: {} ledger rows spanning {}..{}; window {}..{} ({} days)",
            self.rows, self.first_day, self.last_day, self.window_start, self.today, self.days
        )?;
        writeln!(
            f,
            "observed   session_scored/inject sessions   {}/{} = {:.2}  (target >= 0.5)",
            self.scored_sessions,
            self.inject_sessions,
            ratio(self.scored_sessions, self.inject_sessions)
        )?;
        writeln!(
            f,
            "observed   distinct injected/injectable     {}/{} = {:.2}  (target >= 0.8; {} raw ids, {} ambiguous bare)",
            self.injected_injectable,
            self.injectable,
            ratio(self.injected_injectable, self.injectable),
            self.injected_raw,
            self.ambiguous_bare
        )?;
        writeln!(
            f,
            "simulated  empty-task selection reach       {}/{} = {:.2}",
            self.selected,
            self.injectable,
            ratio(self.selected, self.injectable)
        )?;
        writeln!(
            f,
            "simulated  reach over {} inject sessions      {}/{} = {:.2}  (target >= 0.8)",
            self.inject_sessions,
            self.reached,
            self.injectable,
            ratio(self.reached, self.injectable)
        )?;
        writeln!(
            f,
            "simulated  promotions to canonical          {} = {:.2}/week  (target >= 1)",
            self.promotions,
            ratio(self.promotions, 1) / weeks.max(1.0 / 7.0)
        )?;
        writeln!(
            f,
            "simulated  stale canonical (>= {} shown, no evidence) {}  (target 0)",
            STALE_EXPOSURES, self.stale_canonical
        )?;
        writeln!(
            f,
            "simulated  demoted by the next apply        {}  (deploy marker; {} if legacy counted from zero)",
            self.demoted_at_deploy, self.demoted_from_zero
        )?;
        write!(
            f,
            "determinism render x2 identical: {}; select x2 identical: {}",
            self.render_identical, self.select_identical
        )
    }
}

fn day(e: &LedgerEntry) -> Option<NaiveDate> {
    chrono::DateTime::parse_from_rfc3339(&e.ts)
        .ok()
        .map(|d| d.date_naive())
}

/// `global` plus every project with a playbook, sorted.
pub fn vault_scopes(vault: &Path) -> Vec<String> {
    let mut projects: Vec<String> = std::fs::read_dir(vault.join("projects"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().join("playbook.md").is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    projects.sort();
    std::iter::once("global".to_string())
        .chain(projects)
        .collect()
}

fn is_exposure(e: &LedgerEntry) -> bool {
    matches!(e.event.as_str(), "inject" | "context") && !e.injected_bullets.is_empty()
}

pub fn run(
    ledger: &Path,
    vault: &Path,
    days: i64,
    today: Option<NaiveDate>,
) -> Result<Report, String> {
    let entries = read_ledger(ledger, None, None)?;
    let dated: Vec<(NaiveDate, &LedgerEntry)> = entries
        .iter()
        .filter_map(|e| day(e).map(|d| (d, e)))
        .collect();
    let (Some(first_day), Some(last_day)) = (
        dated.iter().map(|(d, _)| *d).min(),
        dated.iter().map(|(d, _)| *d).max(),
    ) else {
        return Err(format!("replay: no dated rows in {}", ledger.display()));
    };
    let today = today.unwrap_or(last_day);
    let window_start = today - chrono::Duration::days(days.max(1) - 1);
    let window: Vec<&LedgerEntry> = dated
        .iter()
        .filter(|(d, _)| *d >= window_start && *d <= today)
        .map(|(_, e)| *e)
        .collect();

    let scopes = vault_scopes(vault);
    let books: Books = load_books(vault, &scopes);
    let mut injectable: BTreeSet<(String, String)> = BTreeSet::new();
    for s in &scopes {
        for b in crate::ace::load_injectable(vault, s)?.values().flatten() {
            injectable.insert((s.clone(), b.id.clone()));
        }
    }

    // observed exposure
    let mut inject_sessions = BTreeSet::new();
    let mut raw = BTreeSet::new();
    let mut shown = BTreeSet::new();
    let mut ambiguous = BTreeSet::new();
    for e in window.iter().filter(|e| is_exposure(e)) {
        inject_sessions.insert(e.session_id.clone());
        for r in &e.injected_bullets {
            raw.insert(r.clone());
            if is_ambiguous(r, &e.project, &books) {
                ambiguous.insert(r.clone());
            }
            shown.extend(resolve_refs(r, &e.project, &books));
        }
    }
    let scored_sessions: BTreeSet<&String> = window
        .iter()
        .filter(|e| e.event == "session_scored")
        .map(|e| &e.session_id)
        .collect();

    // simulated selection with an empty task, per scope as the SessionStart hook does
    let start_scopes = |s: &str| {
        let mut sc = vec!["global".to_string()];
        if s != "global" && scopes.iter().any(|x| x == s) {
            sc.push(s.to_string());
        }
        sc
    };
    let none = crate::exposure::Counts::new();
    let pick = || -> BTreeSet<(String, String)> {
        scopes
            .iter()
            .flat_map(|s| {
                crate::ace::select_at(
                    vault,
                    &start_scopes(s),
                    "",
                    crate::ace::INJECT_LIMIT,
                    today,
                    &none,
                )
            })
            .map(|(s, _, b)| (s, b.id))
            .collect()
    };
    let selected = pick();
    let select_identical = selected == pick();

    // each inject session of the window, in ledger order, gets the new selection; its picks become exposures
    let mut sim_shown = crate::exposure::Counts::new();
    let mut reached = BTreeSet::new();
    let mut done = BTreeSet::new();
    for e in window.iter().filter(|e| e.event == "inject") {
        if !done.insert(&e.session_id) {
            continue;
        }
        for (s, _, b) in crate::ace::select_at(
            vault,
            &start_scopes(&e.project),
            "",
            crate::ace::INJECT_LIMIT,
            today,
            &sim_shown,
        ) {
            *sim_shown.entry((s.clone(), b.id.clone())).or_default() += 1;
            reached.insert((s, b.id));
        }
    }

    let promotions = simulate_credit(vault, &scopes, &books, &entries, &window)?;
    let stale_canonical = stale(vault, &scopes, &books, &entries, &injectable)?;
    // no marker in the ledger: the next apply writes one at its own time, after every row here
    let marker = entries
        .iter()
        .find(|e| e.event == crate::exposure::EPOCH_EVENT)
        .map(|e| e.ts.get(..19).unwrap_or(&e.ts).to_string())
        .unwrap_or_else(|| "9999-12-31T23:59:59".to_string());
    let demoted_at_deploy = demotions(vault, &scopes, &books, &entries, &marker)?;
    let demoted_from_zero = demotions(vault, &scopes, &books, &entries, "0000-00-00T00:00:00")?;

    let mut render_identical = true;
    for s in &scopes {
        let a = crate::ace::render(s, &crate::ace::load(vault, s)?, &today.to_string());
        let b = crate::ace::render(s, &crate::ace::load(vault, s)?, &today.to_string());
        render_identical &= a == b;
    }

    Ok(Report {
        rows: entries.len(),
        first_day,
        last_day,
        window_start,
        today,
        days: days.max(1),
        inject_sessions: inject_sessions.len(),
        scored_sessions: scored_sessions.len(),
        injected_raw: raw.len(),
        injected_injectable: shown.intersection(&injectable).count(),
        injectable: injectable.len(),
        ambiguous_bare: ambiguous.len(),
        selected: selected.len(),
        reached: reached.intersection(&injectable).count(),
        promotions,
        stale_canonical,
        demoted_at_deploy,
        demoted_from_zero,
        render_identical,
        select_identical,
    })
}

type Sidecars = BTreeMap<String, crate::quorum::MetaMap>;

fn sidecars(vault: &Path, scopes: &[String]) -> Result<Sidecars, String> {
    scopes
        .iter()
        .map(|s| {
            let p = crate::quorum::meta_path(&crate::ace::scope_path(vault, s)?);
            Ok((s.clone(), crate::quorum::load(&p)?))
        })
        .collect()
}

/// Each passing `session_scored` row in the window credits what scoring would credit, as `test_pass`
/// evidence on in-memory sidecars; returns how many bullets reached canonical.
fn simulate_credit(
    vault: &Path,
    scopes: &[String],
    books: &Books,
    entries: &[LedgerEntry],
    window: &[&LedgerEntry],
) -> Result<usize, String> {
    let mut meta = sidecars(vault, scopes)?;
    let mut pairs = BTreeMap::new();
    for s in scopes {
        let bullets: Vec<(String, String)> = crate::ace::load(vault, s)?
            .values()
            .flatten()
            .map(|b| (b.id.clone(), b.content.clone()))
            .collect();
        pairs.insert(s.clone(), crate::quorum::conflicts(&bullets));
    }
    let mut promoted = 0;
    for e in window.iter().filter(|e| e.event == "session_scored") {
        if !e.query.starts_with("exit_code=0;") {
            continue;
        }
        let plan = session_plan(entries, &e.session_id, None, books);
        let mut by_scope: BTreeMap<String, Vec<crate::quorum::Tag>> = BTreeMap::new();
        for (s, id) in targets(&plan) {
            by_scope.entry(s).or_default().push(crate::quorum::Tag {
                id,
                session: e.session_id.clone(),
                agent: e.agent.clone(),
                hint: "test_pass".into(),
                ts: crate::ledger::row_unix_ts(e),
                head: Some(e.repo_sha.clone()),
            });
        }
        for (s, tags) in by_scope {
            let (Some(m), Some(p)) = (meta.get(&s), pairs.get(&s)) else {
                continue;
            };
            let after = crate::quorum::displace(
                m,
                &crate::quorum::add_evidence(m, &tags, &crate::quorum::gates(m, p)),
                p,
            );
            promoted += tags
                .iter()
                .filter(|t| {
                    crate::quorum::state_of(m, &t.id) != "canonical"
                        && crate::quorum::state_of(&after, &t.id) == "canonical"
                })
                .count();
            meta.insert(s, after);
        }
    }
    Ok(promoted)
}

/// Injectable canonical bullets with no sidecar evidence that the whole ledger shows >= STALE_EXPOSURES times.
// ponytail: evidence has no timestamp, so "since its last evidence" is approximated as "has none at all".
fn stale(
    vault: &Path,
    scopes: &[String],
    books: &Books,
    entries: &[LedgerEntry],
    injectable: &BTreeSet<(String, String)>,
) -> Result<usize, String> {
    let meta = sidecars(vault, scopes)?;
    let mut shown: BTreeMap<(String, String), usize> = BTreeMap::new();
    for e in entries.iter().filter(|e| is_exposure(e)) {
        for r in &e.injected_bullets {
            for key in resolve_refs(r, &e.project, books) {
                *shown.entry(key).or_default() += 1;
            }
        }
    }
    Ok(injectable
        .iter()
        .filter(|(s, id)| {
            let m = &meta[s];
            crate::quorum::state_of(m, id) == "canonical"
                && m.get(id).is_none_or(|r| r.evidence.is_empty())
                && shown.get(&(s.clone(), id.clone())).copied().unwrap_or(0) >= STALE_EXPOSURES
        })
        .count())
}

/// How many bullets `quorum::demote_stale` would demote across `scopes` with exposure counted from `epoch`
/// (as `ace::demote_exposed`: only sessions with an outcome count, INJECT_LIMIT canonical bullets stay).
fn demotions(
    vault: &Path,
    scopes: &[String],
    books: &Books,
    entries: &[LedgerEntry],
    epoch: &str,
) -> Result<usize, String> {
    use std::borrow::Cow;
    let scored = crate::scoring::outcome_sessions(entries);
    let rows: Vec<crate::exposure::Row> = entries
        .iter()
        .filter(|e| is_exposure(e) && scored.contains(&e.session_id))
        .map(|e| crate::exposure::Row {
            ts: Cow::Borrowed(&e.ts),
            session_id: Cow::Borrowed(&e.session_id),
            project: Cow::Borrowed(&e.project),
            injected_bullets: e
                .injected_bullets
                .iter()
                .map(|r| Cow::Borrowed(r.as_str()))
                .collect(),
        })
        .collect();
    let shown = crate::exposure::exposures(&rows, books);
    let meta = sidecars(vault, scopes)?;
    let mut n = 0;
    for s in scopes {
        let live: Vec<String> = books.get(s).into_iter().flatten().cloned().collect();
        let floor = crate::ace::INJECT_LIMIT;
        let (_, demoted) =
            crate::quorum::demote_stale(&meta[s], &live, epoch, floor, |id, since| {
                crate::exposure::shown_since(&shown, s, id, since)
            });
        n += demoted.len();
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(session: &str, event: &str, project: &str, ids: &[&str], query: &str) -> String {
        serde_json::json!({"ts": "2026-11-20T10:00:00+00:00", "session_id": session, "agent": "claude",
            "project": project, "event": event, "query": query, "hits": [],
            "injected_bullets": ids, "duration_ms": 0.0})
        .to_string()
    }

    /// Synthetic vault + ledger: exposure, reach, staleness and determinism are counted as the ADR defines.
    #[test]
    fn test_replay_counts_targets_on_synthetic_ledger() {
        let tmp = std::env::temp_dir().join(format!("hive-replay-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        std::fs::create_dir_all(vault.join("_meta")).unwrap();
        std::fs::create_dir_all(vault.join("projects").join("demo")).unwrap();
        std::fs::write(
            vault.join("_meta").join("playbook.md"),
            "## strategies\n- [str-00001] seen=1 helpful=1 harmful=0 :: alpha lesson\n- [str-00002] seen=0 helpful=0 harmful=0 :: beta lesson\n",
        )
        .unwrap();
        std::fs::write(
            vault.join("projects").join("demo").join("playbook.md"),
            "## pitfalls\n- [pit-00001] seen=0 helpful=0 harmful=0 :: gamma lesson\n",
        )
        .unwrap();
        for scope in ["global", "demo"] {
            crate::ace::approve_with_lock(&vault, scope, true).unwrap();
        }
        let mut lines: Vec<String> = (0..10)
            .map(|i| {
                row(
                    &format!("s{i}"),
                    "inject",
                    "global",
                    &["str-00001"],
                    "hook-start",
                )
            })
            .collect();
        lines.push(row(
            "s1",
            "session_scored",
            "global",
            &[],
            "exit_code=0;reward=1",
        ));
        let ledger = tmp.join("ledger.jsonl");
        std::fs::write(&ledger, lines.join("\n") + "\n").unwrap();

        let r = run(&ledger, &vault, 14, None).unwrap();
        assert_eq!((r.inject_sessions, r.scored_sessions), (10, 1));
        assert_eq!((r.injected_injectable, r.injectable), (1, 3));
        assert_eq!(
            r.selected, 3,
            "empty task reaches every bullet of this tiny vault"
        );
        assert_eq!(
            r.stale_canonical, 1,
            "str-00001: shown 10 times, no evidence"
        );
        assert_eq!(
            (r.demoted_at_deploy, r.demoted_from_zero),
            (0, 0),
            "no deploy marker: nothing demoted; from zero only s1 has an outcome, and the floor keeps \
             INJECT_LIMIT canonical bullets"
        );
        assert_eq!(
            r.reached, 2,
            "10 global sessions reach both global bullets, never demo's"
        );
        assert!(r.render_identical && r.select_identical);
        assert_eq!(r.today.to_string(), "2026-11-20");
        assert!(r
            .to_string()
            .contains("session_scored/inject sessions   1/10 = 0.10"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
