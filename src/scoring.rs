//! Outcome scoring (`hive ledger score`): credits or penalises the playbook lessons and skills a session used,
//! from its test exit code. Lives outside `ledger` so the ledger stays a leaf module (it only records and reads).

use crate::ledger::{read_ledger, scoped_ref, split_ref, LedgerEntry};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScoredSessionResult {
    pub session_id: String,
    pub scored: bool,
    pub reward: i64,
    pub test_exit_code: i32,
    pub bullets: Vec<String>,
    pub skills: Vec<String>,
    pub scope: String,
    pub changes: usize,
    /// why a session was not scored; empty when it was
    #[serde(default)]
    pub reason: String,
}

/// Bullet ids per playbook scope, loaded once per caller.
pub type Books = BTreeMap<String, BTreeSet<String>>;

/// Every bullet id (any state) in each scope's playbook.
pub fn load_books(vault: &Path, scopes: &[String]) -> Books {
    scopes
        .iter()
        .map(|s| {
            let ids = crate::ace::load(vault, s)
                .map(|secs| secs.values().flatten().map(|b| b.id.clone()).collect())
                .unwrap_or_default();
            (s.clone(), ids)
        })
        .collect()
}

/// What a session used: its project scope, the bullet refs it was shown and the skills it loaded.
#[derive(Debug, Clone, Default)]
pub struct SessionPlan {
    pub scope: String,
    pub bullets: Vec<String>,
    pub skills: Vec<String>,
    /// `scope:id` refs the agent cited in its own text (`cite` rows)
    pub cited: BTreeSet<String>,
}

/// The bullets (`scope:id`, resolved) a session was shown by inject/context rows, its project scope and the
/// skills it loaded.
pub fn session_plan(
    entries: &[LedgerEntry],
    session: &str,
    project: Option<&str>,
    books: &Books,
) -> SessionPlan {
    let mut plan = SessionPlan::default();
    let mut session_project: Option<String> = project.map(|s| s.to_string());
    for e in entries.iter().filter(|e| e.session_id == session) {
        if session_project.is_none()
            && !e.project.is_empty()
            && e.project != "all"
            && e.project != "global"
            && e.event != "skill"
        {
            session_project = Some(e.project.clone());
        }
        if matches!(e.event.as_str(), "inject" | "context") {
            for (s, id) in e
                .injected_bullets
                .iter()
                .flat_map(|r| resolve_refs(r, &e.project, books))
            {
                let r = scoped_ref(&s, &id);
                if !plan.bullets.contains(&r) {
                    plan.bullets.push(r);
                }
            }
        }
        if e.event == "cite" {
            plan.cited.extend(e.injected_bullets.iter().cloned());
        }
        if e.event == "skill" && !e.project.is_empty() && !plan.skills.contains(&e.project) {
            plan.skills.push(e.project.clone());
        }
    }
    plan.scope = session_project.unwrap_or_else(|| "global".to_string());
    plan
}

/// (scope, id) pairs a plan credits: ADR 0011 decision 4, only bullets it was shown AND cited.
pub fn targets(plan: &SessionPlan) -> Vec<(String, String)> {
    plan.bullets
        .iter()
        .filter(|r| plan.cited.contains(*r))
        .filter_map(|r| split_ref(r).map(|(s, id)| (s.to_string(), id.to_string())))
        .collect()
}

/// ADR 0011 decision 4 (Stop hook): bare ids the agent wrote that name a bullet this session was shown and
/// has not cited yet are recorded as one `cite` row; then the latest outcome per HEAD is credited, replacing
/// an earlier outcome's credit at that HEAD (tests run before the agent's final text, so this is where
/// credit lands; `credit_session`). An id shown in two scopes is skipped as
/// ambiguous. Returns the refs newly cited.
pub fn record_cites(
    ledger_path: &Path,
    vault_path: &Path,
    session: &str,
    ids: &BTreeSet<String>,
) -> Vec<String> {
    if crate::ledger::is_anonymous(session) {
        return Vec::new();
    }
    let entries = read_ledger(ledger_path, None, None);
    let books = load_books(vault_path, &ledger_scopes(&entries, session, None));
    let plan = session_plan(&entries, session, None, &books);
    let mut new = Vec::new();
    for id in ids {
        let shown: Vec<&String> = plan
            .bullets
            .iter()
            .filter(|r| split_ref(r).is_some_and(|(_, b)| b == id))
            .collect();
        if let [r] = shown[..] {
            if !plan.cited.contains(r) {
                new.push(r.clone());
            }
        }
    }
    if !new.is_empty() {
        crate::ledger::record(
            ledger_path,
            "cite",
            &plan.scope,
            "hook-stop",
            &[],
            &new,
            0.0,
            None,
            Some(session),
        );
    }
    credit_session(ledger_path, vault_path, session, None);
    new
}

/// The bullet a ledger ref names, if it still exists: `scope:id` names exactly that one. A legacy bare id in a
/// row of `row_project` names the one of {that project, global} that holds the id; when both hold it, the
/// row cannot say which was meant and nothing is returned (ids are scope-local).
pub fn resolve_refs(raw: &str, row_project: &str, books: &Books) -> Vec<(String, String)> {
    let has = |s: &str, id: &str| books.get(s).is_some_and(|ids| ids.contains(id));
    if let Some((s, id)) = split_ref(raw) {
        return if has(s, id) {
            vec![(s.to_string(), id.to_string())]
        } else {
            Vec::new()
        };
    }
    let mut scopes = vec!["global"];
    if !matches!(row_project, "" | "all" | "global") {
        scopes.insert(0, row_project);
    }
    let found: Vec<(String, String)> = scopes
        .into_iter()
        .filter(|s| has(s, raw))
        .map(|s| (s.to_string(), raw.to_string()))
        .collect();
    if found.len() == 1 {
        found
    } else {
        Vec::new()
    }
}

/// True for a legacy bare id that both the row's project and global hold.
pub fn is_ambiguous(raw: &str, row_project: &str, books: &Books) -> bool {
    split_ref(raw).is_none()
        && !matches!(row_project, "" | "all" | "global")
        && [row_project, "global"]
            .iter()
            .all(|s| books.get(*s).is_some_and(|ids| ids.contains(raw)))
}

/// `global`, the explicit project and every project a session's rows name: the playbooks its refs can be in.
fn ledger_scopes(entries: &[LedgerEntry], session: &str, project: Option<&str>) -> Vec<String> {
    let mut scopes: BTreeSet<String> = BTreeSet::from(["global".to_string()]);
    scopes.extend(project.map(str::to_string));
    for e in entries.iter().filter(|e| e.session_id == session) {
        if crate::common::validate_slug(&e.project).is_ok() && e.project != "all" {
            scopes.insert(e.project.clone());
        }
        scopes.extend(
            e.injected_bullets
                .iter()
                .filter_map(|r| split_ref(r).map(|(s, _)| s.to_string())),
        );
    }
    scopes.into_iter().collect()
}

/// Tag each (scope, id) target once in its own playbook with `outcome` (a `session_scored` row); skills in
/// `skill_scope`. Each `replaced` (scope, id, head) target first has the other polarity's earlier credit undone
/// (never below 0); a head names the HEAD of the replaced green credit, whose `test_pass` evidence (this
/// session, that head) leaves the sidecar too. Evidence is stamped with the outcome row's ts, so the same
/// ledger gives the same sidecar bytes. Returns the change count.
pub fn apply_credit(
    vault: &Path,
    ledger: &Path,
    outcome: &LedgerEntry,
    targets: &[(String, String)],
    skills: &[String],
    skill_scope: &str,
    replaced: &[(String, String, Option<String>)],
) -> usize {
    let (session, success) = (outcome.session_id.as_str(), is_pass(&outcome.query));
    let ts = crate::ledger::row_unix_ts(outcome);
    let head = outcome.repo_sha.clone();
    let tag = |id: String, session: Option<String>, evidence| crate::ace::TagOp {
        id,
        helpful: success.then_some(1),
        harmful: (!success).then_some(1),
        session,
        evidence,
        undo: false,
        ts,
        head: Some(head.clone()),
    };
    let mut by_scope: BTreeMap<String, Vec<crate::ace::TagOp>> = BTreeMap::new();
    for (s, id, green_head) in replaced {
        by_scope
            .entry(s.clone())
            .or_default()
            .push(crate::ace::TagOp {
                id: id.clone(),
                helpful: (!success).then_some(1),
                harmful: success.then_some(1),
                session: green_head.as_ref().map(|_| session.to_string()),
                evidence: green_head.as_ref().map(|_| "test_pass".to_string()),
                undo: true,
                ts,
                head: green_head.clone(),
            });
    }
    for (s, id) in targets {
        // QUOR-02: a passing test run in the bullet's session is the strongest evidence
        let evidence = success.then(|| "test_pass".to_string());
        by_scope.entry(s.clone()).or_default().push(tag(
            id.clone(),
            Some(session.to_string()),
            evidence,
        ));
    }
    for s in skills {
        by_scope
            .entry(skill_scope.to_string())
            .or_default()
            .push(tag(format!("skill:{s}"), None, None));
    }
    let mut changes = 0;
    for (scope, tags) in by_scope {
        let ops = crate::ace::DeltaOps {
            add: None,
            tag: Some(tags),
            remove: None,
        };
        match crate::ace::apply_with_lock(vault, ledger, &scope, &ops) {
            Ok(ch) => changes += ch,
            Err(e) => eprintln!("ledger score: {scope} not credited: {e}"),
        }
    }
    changes
}

fn not_scored(
    session: &str,
    exit: i32,
    project: Option<&str>,
    reason: String,
) -> ScoredSessionResult {
    ScoredSessionResult {
        session_id: session.to_string(),
        scored: false,
        reward: 0,
        test_exit_code: exit,
        bullets: Vec::new(),
        skills: Vec::new(),
        scope: project.unwrap_or("global").to_string(),
        changes: 0,
        reason,
    }
}

/// ADR 0011 decision 3: record a test outcome for (session, HEAD). The session is the explicit one, else this
/// process's agent session; an anonymous per-process id is never scored. A repeat of the latest outcome at
/// the same (session, HEAD) is ignored; a changed one (red, then green) is recorded and the latest wins.
/// Nothing is credited here: the Stop hook credits the latest outcome per HEAD once the agent's cites are
/// in (`record_cites`); when a Stop already credited an earlier outcome at that HEAD (red, Stop, green), the
/// next Stop replaces that credit. `bullets` lists exactly what that next Stop changes for this outcome.
/// `via` (one of VIAS) says who ran the tests; a `manual` row is recorded and credited but is not an outcome
/// for decisions 6 and 7 (`trusted_outcome`). The CLI passes only `manual`: trusted rows come from code
/// paths that ran the tests themselves (pre-commit, `score_run`).
pub fn score_session(
    ledger_path: &Path,
    vault_path: &Path,
    session_id: Option<&str>,
    test_exit_code: i32,
    project: Option<&str>,
    repo_dir: Option<&Path>,
    via: &str,
) -> Result<ScoredSessionResult, String> {
    let args = (session_id, test_exit_code, project, repo_dir);
    record_score(ledger_path, vault_path, args, via, "")
}

/// ADR 0011 decision 7 (`hive ledger score-run -- <cmd...>`): run `cmd` here, with inherited stdio, and record
/// its real exit code as a trusted (`testcache`) outcome with the command string, so a failing outcome needs a
/// command that actually failed. A command that cannot start records nothing (Err, no outcome). A command with
/// a hive launcher in any argument (`is_hive_launcher`: `hive ...`, `python -I ace.py apply`, `cmd /c hive`) is
/// refused before it runs: hive's own commands are not tests and score no credit.
/// Returns the exit code
/// (1 when killed by a signal) and the score result.
///
/// Threat model: this keeps an honest agent from scoring hive's own runs as credit; it is not authentication,
/// and it is not a source boundary. Lesson sources are commit shas only (ADR 0011 decision 7), so a failing run
/// never sources a lesson whatever command it ran. Residual risk, all deliberate forgery by a local agent: a
/// renamed copy of the hive binary, a shell or interpreter wrapper that gets hive inside one string
/// (`sh -c "hive ..."`, `cmd /c "hive ..."`, `powershell -Command "hive ..."`), a failing command run on purpose,
/// or a forged row appended to the plain JSONL ledger. Each of these can add credit at most, never a source.
pub fn score_run(
    ledger_path: &Path,
    vault_path: &Path,
    session_id: Option<&str>,
    cmd: &[String],
    project: Option<&str>,
    repo_dir: Option<&Path>,
) -> Result<(i32, ScoredSessionResult), String> {
    let (prog, args) = cmd
        .split_first()
        .ok_or("ledger score-run: no command given after --")?;
    if cmd.iter().any(|a| is_hive_launcher(a)) {
        return Err("hive commands cannot be recorded as outcomes".to_string());
    }
    let status = std::process::Command::new(prog)
        .args(args)
        .status()
        .map_err(|e| {
            format!("ledger score-run: cannot run {prog:?}: {e}; no outcome was recorded")
        })?;
    let code = status.code().unwrap_or(1);
    let res = record_score(
        ledger_path,
        vault_path,
        (session_id, code, project, repo_dir),
        "testcache",
        &cmd.join(" "),
    )?;
    Ok((code, res))
}

/// Whether one argv element names hive: its file name without extension is `hive` or `ace` (`hive`, `hive.exe`,
/// `hive.py`, `D:/x/ace.py`, `hive.cmd`), case-insensitively. A longer name (`hive-notes.txt`, `archive.py`) is
/// not hive. One string holding a whole command (`sh -c "hive ace apply"`) is not split (a known residual).
/// This guard only keeps hive from scoring its own runs as credit. It is NOT a source boundary: lesson
/// sources are commit shas only, whatever this returns.
fn is_hive_launcher(prog: &str) -> bool {
    // Windows opens `ace.py.` or `hive.exe ` as the name without the trailing dots and spaces.
    let name = prog.trim_end_matches(['.', ' ']);
    Path::new(name).file_stem().is_some_and(|stem| {
        matches!(
            stem.to_string_lossy().to_ascii_lowercase().as_str(),
            "hive" | "ace"
        )
    })
}

/// (session, test exit code, project, repo dir) of one outcome to record.
type ScoreArgs<'a> = (Option<&'a str>, i32, Option<&'a str>, Option<&'a Path>);

fn record_score(
    ledger_path: &Path,
    vault_path: &Path,
    (session_id, test_exit_code, project, repo_dir): ScoreArgs,
    via: &str,
    command: &str,
) -> Result<ScoredSessionResult, String> {
    if !VIAS.contains(&via) {
        return Err(format!(
            "ledger score: --via {via:?} is not one of {VIAS:?}"
        ));
    }
    let session = crate::ledger::resolve_session(session_id);
    if crate::ledger::is_anonymous(&session) {
        let why = format!("anonymous session {session}: pass --session or run inside an agent");
        return Ok(not_scored(&session, test_exit_code, project, why));
    }
    let entries = read_ledger(ledger_path, None, None);
    if !entries.iter().any(|e| e.session_id == session) {
        let why = "no ledger rows for this session".to_string();
        return Ok(not_scored(&session, test_exit_code, project, why));
    }
    let cwd = std::env::current_dir().unwrap_or_default();
    let head = crate::ledger::repo_head(repo_dir.unwrap_or(&cwd));
    let reward: i64 = if test_exit_code == 0 { 1 } else { -1 };
    let query = format!("exit_code={test_exit_code};reward={reward}");
    let latest = outcomes(&entries, &session)
        .into_iter()
        .find(|o| o.repo_sha == head);
    // a manual row never overrides a trusted one (`outcomes` would ignore it); say so instead
    if let Some(o) = latest.filter(|o| via == "manual" && trusted_outcome(o)) {
        let why = format!(
            "a trusted outcome ({}, via {}) is recorded at HEAD {head:?}; a hand-run score does not replace it",
            o.query, o.via
        );
        return Ok(not_scored(&session, test_exit_code, project, why));
    }
    // a trusted row is still recorded after a manual one with the same result
    if latest.is_some_and(|o| o.query == query && (trusted_outcome(o) || via == "manual")) {
        let why = format!("already scored at HEAD {head:?}");
        return Ok(not_scored(&session, test_exit_code, project, why));
    }
    let books = load_books(vault_path, &ledger_scopes(&entries, &session, project));
    let plan = session_plan(&entries, &session, project, &books);
    crate::ledger::record_outcome(
        ledger_path,
        &plan.scope,
        &query,
        &session,
        &head,
        via,
        command,
    );
    // what the next Stop credits for this outcome (skills are reported separately)
    let bullets = pending_credit(&entries, &session, &head, reward > 0, &eligible(&plan))
        .into_iter()
        .map(|(r, _)| r)
        .filter(|r| !r.starts_with("skill:"))
        .collect();
    Ok(ScoredSessionResult {
        session_id: session,
        scored: true,
        reward,
        test_exit_code,
        bullets,
        skills: plan.skills,
        scope: plan.scope,
        changes: 0,
        reason: String::new(),
    })
}

/// Who recorded a `session_scored` row; only the first three are trusted. `hook` is reserved for hook code
/// paths, `testcache` is `score_run` (what scripts/testcache.py calls), `pre-commit` is `hive pre-commit`;
/// the CLI flag `ledger score --via` accepts only `manual`.
pub const VIAS: [&str; 4] = ["hook", "testcache", "pre-commit", "manual"];

/// A `session_scored` row recorded by a hook, testcache or pre-commit. A hand-run `ledger score` (`manual`)
/// and rows from before `via` existed are not: an agent could otherwise mint the outcome it cites.
/// (Rows written by the old `--via hook|testcache` flag before it was narrowed stay trusted; the ledger is
/// append-only and those rows carry nothing that tells them apart.)
pub fn trusted_outcome(e: &LedgerEntry) -> bool {
    e.event == "session_scored" && VIAS[..3].contains(&e.via.as_str())
}

/// Sessions with at least one failing (`exit_code` != 0) `testcache` row: a command `hive ledger score-run` ran
/// and recorded with its real exit code. Such a run is credit only (ADR 0011 decision 7): it never sources a
/// lesson, because only a commit sha does. Hook and pre-commit failures are not counted here either.
pub fn failing_sessions(entries: &[LedgerEntry]) -> BTreeSet<String> {
    entries
        .iter()
        .filter(|e| {
            trusted_outcome(e)
                && e.via == "testcache"
                && e.query.starts_with("exit_code=")
                && !e.query.starts_with("exit_code=0;")
        })
        .map(|e| e.session_id.clone())
        .collect()
}

/// Sessions with at least one trusted `session_scored` row: ADR 0011 decision 6 counts only their exposures
/// toward staleness, since without an outcome a session could never have produced evidence.
pub fn outcome_sessions<'a>(
    entries: impl IntoIterator<Item = &'a LedgerEntry>,
) -> BTreeSet<String> {
    entries
        .into_iter()
        .filter(|e| trusted_outcome(e))
        .map(|e| e.session_id.clone())
        .collect()
}

/// A session's latest `session_scored` row per HEAD (ordered by HEAD). `manual` rows are ignored at a HEAD
/// that has a trusted row: a hand-run score can never replace an outcome hive ran itself.
fn outcomes<'a>(entries: &'a [LedgerEntry], session: &str) -> Vec<&'a LedgerEntry> {
    let mut latest: BTreeMap<&str, &LedgerEntry> = BTreeMap::new();
    for e in entries
        .iter()
        .filter(|e| e.event == "session_scored" && e.session_id == session)
    {
        let slot = latest.entry(e.repo_sha.as_str()).or_insert(e);
        if trusted_outcome(e) || !trusted_outcome(slot) {
            *slot = e;
        }
    }
    latest.into_values().collect()
}

fn is_pass(query: &str) -> bool {
    query.starts_with("exit_code=0;")
}

/// Bullet refs (`scope:id`) a plan may credit, then its skills (`skill:<name>`).
fn eligible(plan: &SessionPlan) -> Vec<String> {
    targets(plan)
        .iter()
        .map(|(s, id)| scoped_ref(s, id))
        .chain(plan.skills.iter().map(|s| format!("skill:{s}")))
        .collect()
}

/// What crediting an outcome (`success`) at `head` would change: each eligible ref whose effective credit at
/// that HEAD (the latest `credit` row naming it) is missing or has the other polarity, with that replaced
/// polarity. Skill feedback rows cannot be undone, so a skill keeps its first credit.
pub fn pending_credit(
    entries: &[LedgerEntry],
    session: &str,
    head: &str,
    success: bool,
    eligible: &[String],
) -> Vec<(String, Option<bool>)> {
    let mut effective: BTreeMap<&str, bool> = BTreeMap::new();
    for e in entries
        .iter()
        .filter(|e| e.event == "credit" && e.session_id == session && e.repo_sha == head)
    {
        for r in &e.injected_bullets {
            effective.insert(r, is_pass(&e.query));
        }
    }
    eligible
        .iter()
        .filter_map(|r| {
            let prev = effective.get(r.as_str()).copied();
            let skill_done = prev.is_some() && r.starts_with("skill:");
            (prev != Some(success) && !skill_done).then(|| (r.clone(), prev))
        })
        .collect()
}

/// Credit the latest outcome of `session` per HEAD: refs it may credit and that have no credit at that HEAD
/// are tagged; refs credited by an earlier outcome of the other polarity (red, Stop, then green) have that
/// tag undone and the new one applied, so counters reflect only the latest outcome. `credit` rows are written
/// before the playbook changes. Returns (refs credited now, playbook changes).
pub fn credit_session(
    ledger_path: &Path,
    vault_path: &Path,
    session: &str,
    project: Option<&str>,
) -> (Vec<String>, usize) {
    let entries = read_ledger(ledger_path, None, None);
    let books = load_books(vault_path, &ledger_scopes(&entries, session, project));
    let plan = session_plan(&entries, session, project, &books);
    let eligible = eligible(&plan);
    let (mut credited, mut changes) = (Vec::new(), 0);
    for o in outcomes(&entries, session) {
        let success = is_pass(&o.query);
        let todo = pending_credit(&entries, session, &o.repo_sha, success, &eligible);
        if todo.is_empty() {
            continue;
        }
        let new: Vec<String> = todo.iter().map(|(r, _)| r.clone()).collect();
        // ponytail: one session green at two HEADs, then red at the first: the undo drops only the first HEAD's
        // test_pass, so the green at the second still counts as this session's evidence for the bullet. If
        // per-session revocation is wanted, credit per session rather than per (session, HEAD).
        let replaced: Vec<(String, String, Option<String>)> = todo
            .iter()
            .filter_map(|(r, prev)| {
                let (s, id) = split_ref(r).filter(|_| prev.is_some())?;
                // only a replaced green credit wrote evidence, and it was earned at this same HEAD
                let head = (*prev == Some(true)).then(|| o.repo_sha.clone());
                Some((s.to_string(), id.to_string(), head))
            })
            .collect();
        crate::ledger::record_at_head(
            ledger_path,
            "credit",
            &plan.scope,
            &o.query,
            &new,
            session,
            &o.repo_sha,
        );
        let skills: Vec<String> = new
            .iter()
            .filter_map(|r| r.strip_prefix("skill:").map(str::to_string))
            .collect();
        let bullets: Vec<(String, String)> = new
            .iter()
            .filter_map(|r| split_ref(r).map(|(s, id)| (s.to_string(), id.to_string())))
            .collect();
        changes += apply_credit(
            vault_path,
            ledger_path,
            o,
            &bullets,
            &skills,
            &plan.scope,
            &replaced,
        );
        for r in new {
            if !credited.contains(&r) {
                credited.push(r);
            }
        }
    }
    (credited, changes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::record;

    fn books() -> Books {
        Books::from([
            (
                "global".to_string(),
                BTreeSet::from(["str-00001".to_string(), "str-00002".to_string()]),
            ),
            (
                "demo".to_string(),
                BTreeSet::from(["str-00001".to_string(), "pit-00001".to_string()]),
            ),
        ])
    }

    /// A command that cannot start records no outcome and says so.
    #[test]
    fn test_score_run_cannot_start_says_nothing_is_recorded() {
        let dir = std::env::temp_dir().join(format!("hive-score-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ledger = dir.join("ledger.jsonl");
        let cmd = ["no-such-binary-xyz-q".to_string()];
        let Err(err) = score_run(&ledger, &dir, Some("s-run"), &cmd, None, None) else {
            panic!("a program that cannot start must not score");
        };
        assert!(err.contains("no outcome was recorded"), "{err}");
        assert!(!ledger.exists(), "nothing written to the ledger");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A hive launcher is not a test run: `score-run -- hive ...` is refused before anything runs, so it records no
    /// testcache row and no session it ran can be cited. Any other failing command still records its outcome.
    #[test]
    fn test_score_run_refuses_hive_commands_and_records_other_failures() {
        let dir = std::env::temp_dir().join(format!("hive-score-hive-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ledger = dir.join("ledger.jsonl");
        record(
            &ledger,
            "inject",
            "global",
            "",
            &[],
            &[],
            0.0,
            None,
            Some("s-run"),
        );
        let hive_cmd: Vec<String> = ["hive", "ace", "apply", "global", "no-such-delta.json"]
            .map(String::from)
            .to_vec();
        let Err(err) = score_run(&ledger, &dir, Some("s-run"), &hive_cmd, None, Some(&dir)) else {
            panic!("a hive command must not be recorded as an outcome");
        };
        assert_eq!(err, "hive commands cannot be recorded as outcomes");
        let rows = read_ledger(&ledger, None, None);
        assert!(
            !rows.iter().any(|e| e.event == "session_scored"),
            "no outcome row"
        );
        assert!(
            !failing_sessions(&rows).contains("s-run"),
            "nothing to cite"
        );
        let git_cmd: Vec<String> = ["git", "no-such-cmd"].map(String::from).to_vec();
        let (code, res) =
            score_run(&ledger, &dir, Some("s-run"), &git_cmd, None, Some(&dir)).unwrap();
        assert_ne!(code, 0);
        assert!(res.scored, "{}", res.reason);
        assert!(failing_sessions(&read_ledger(&ledger, None, None)).contains("s-run"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// hive given as any argument, not only as the program, is refused before anything runs: an interpreter
    /// (`python -I ace.py apply`, `python hive.py`) or a wrapper that takes hive as its own argument
    /// (`cmd /c hive`). An argument that merely contains the word (`hive-notes.txt`, `archive.py`) is not hive:
    /// that command runs and its failure is recorded.
    #[test]
    fn test_score_run_refuses_hive_in_any_argument() {
        let dir = std::env::temp_dir().join(format!("hive-score-argv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ledger = dir.join("ledger.jsonl");
        let argv = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<String>>();
        for cmd in [
            argv(&["python", "-I", "D:/x/ace.py", "apply"]),
            argv(&["python", "hive.py"]),
            argv(&["cmd", "/c", "hive", "x"]),
        ] {
            let Err(err) = score_run(&ledger, &dir, Some("s-argv"), &cmd, None, Some(&dir)) else {
                panic!("{cmd:?} runs hive and must not be recorded");
            };
            assert_eq!(
                err, "hive commands cannot be recorded as outcomes",
                "{cmd:?}"
            );
        }
        assert!(!ledger.exists(), "nothing written to the ledger");
        record(
            &ledger,
            "inject",
            "global",
            "",
            &[],
            &[],
            0.0,
            None,
            Some("s-argv"),
        );
        let cmd = argv(&["git", "no-such-cmd", "hive-notes.txt", "archive.py"]);
        let (code, res) = score_run(&ledger, &dir, Some("s-argv"), &cmd, None, Some(&dir)).unwrap();
        assert_ne!(code, 0);
        assert!(res.scored, "{}", res.reason);
        assert!(failing_sessions(&read_ledger(&ledger, None, None)).contains("s-argv"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_hive_launcher_forms_are_refused_and_other_programs_are_not() {
        for prog in [
            "hive",
            "HIVE.EXE",
            "D:/PROJECTS/ai-hive-p3/target/debug/hive.exe",
            "/usr/local/bin/hive",
            "hive.py",
            "ace.py",
            "D:/x/ace.py",
            "hive.cmd",
            "ace.py.",
            "hive.exe.",
        ] {
            assert!(is_hive_launcher(prog), "{prog}");
        }
        // a hive command inside one string argument is not split (sh -c "hive ...", a known residual)
        for prog in [
            "git",
            "cargo",
            "hive-tool",
            "archive",
            "archive.py",
            "hive-notes.txt",
            "hive-notes.txt.",
            "hive ace apply",
        ] {
            assert!(!is_hive_launcher(prog), "{prog}");
        }
    }

    #[test]
    fn test_resolve_refs_scoped_bare_and_ambiguous() {
        let b = books();
        let one = |s: &str, id: &str| vec![(s.to_string(), id.to_string())];
        assert_eq!(
            resolve_refs("demo:str-00001", "global", &b),
            one("demo", "str-00001")
        );
        assert_eq!(
            resolve_refs("global:str-00001", "demo", &b),
            one("global", "str-00001")
        );
        assert_eq!(
            resolve_refs("str-00002", "demo", &b),
            one("global", "str-00002")
        );
        assert_eq!(
            resolve_refs("pit-00001", "demo", &b),
            one("demo", "pit-00001")
        );
        assert!(
            resolve_refs("str-00001", "demo", &b).is_empty(),
            "both scopes hold it"
        );
        assert!(is_ambiguous("str-00001", "demo", &b));
        assert_eq!(
            resolve_refs("str-00001", "global", &b),
            one("global", "str-00001")
        );
        assert!(
            resolve_refs("demo:str-00009", "demo", &b).is_empty(),
            "gone"
        );
        assert_eq!(split_ref("skill:tdd"), None, "skill refs are not scopes");
    }

    /// A scoped inject row credits only the bullet it names, though global holds the same id.
    #[test]
    fn test_score_routes_scoped_ids_to_their_playbook() {
        let tmp = std::env::temp_dir().join(format!("hive-score-route-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        std::fs::create_dir_all(vault.join("_meta")).unwrap();
        std::fs::create_dir_all(vault.join("projects").join("demo")).unwrap();
        let line = "## strategies\n- [str-00001] seen=0 helpful=0 harmful=0 :: lesson\n";
        std::fs::write(vault.join("_meta").join("playbook.md"), line).unwrap();
        std::fs::write(vault.join("projects/demo/playbook.md"), line).unwrap();
        let ledger = tmp.join("ledger.jsonl");
        record(
            &ledger,
            "inject",
            "demo",
            "hook-start",
            &[],
            &["demo:str-00001".to_string()],
            0.0,
            Some("claude"),
            Some("sess-route-1"),
        );
        score_session(&ledger, &vault, Some("sess-route-1"), 0, None, None, "hook").unwrap();
        let cited = BTreeSet::from(["str-00001".to_string()]);
        assert_eq!(
            record_cites(&ledger, &vault, "sess-route-1", &cited),
            vec!["demo:str-00001".to_string()]
        );
        let helpful =
            |scope: &str| crate::ace::load(&vault, scope).unwrap()["strategies"][0].helpful;
        assert_eq!((helpful("demo"), helpful("global")), (1, 0));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// ADR 0011 decision 4: an outcome credits only shown AND cited bullets; cites recorded after the test run
    /// (at Stop) credit that outcome then, once; an id shown in two scopes is not taken as a cite.
    #[test]
    fn test_cite_gates_credit_and_late_cites_credit_once() {
        let tmp = std::env::temp_dir().join(format!("hive-score-cite-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        std::fs::create_dir_all(vault.join("_meta")).unwrap();
        std::fs::create_dir_all(vault.join("projects").join("demo")).unwrap();
        let two = "## strategies\n- [str-00001] seen=0 helpful=0 harmful=0 :: one\n- [str-00002] seen=0 helpful=0 harmful=0 :: two\n";
        std::fs::write(vault.join("projects/demo/playbook.md"), two).unwrap();
        std::fs::write(vault.join("_meta/playbook.md"), two).unwrap();
        let ledger = tmp.join("ledger.jsonl");
        let refs = |r: &[&str]| r.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let inject = |s: &str, r: &[&str]| {
            record(
                &ledger,
                "inject",
                "demo",
                "",
                &[],
                &refs(r),
                0.0,
                None,
                Some(s),
            );
        };
        inject("sess-cite-1", &["demo:str-00001", "demo:str-00002"]);
        let res = score_session(
            &ledger,
            &vault,
            Some("sess-cite-1"),
            0,
            None,
            Some(&tmp),
            "hook",
        )
        .unwrap();
        assert!(res.scored && res.bullets.is_empty(), "no cite, no credit");
        let helpful = |scope: &str, i: usize| {
            crate::ace::load(&vault, scope).unwrap()["strategies"][i].helpful
        };
        assert_eq!((helpful("demo", 0), helpful("demo", 1)), (0, 0));
        let ids = BTreeSet::from(["str-00001".to_string(), "pit-09999".to_string()]);
        assert_eq!(
            record_cites(&ledger, &vault, "sess-cite-1", &ids),
            refs(&["demo:str-00001"])
        );
        assert_eq!((helpful("demo", 0), helpful("demo", 1)), (1, 0));
        assert!(record_cites(&ledger, &vault, "sess-cite-1", &ids).is_empty());
        assert_eq!(
            helpful("demo", 0),
            1,
            "a repeated stop credits nothing twice"
        );
        assert_eq!(helpful("global", 0), 0);

        inject("sess-cite-2", &["demo:str-00001", "global:str-00001"]);
        let one = BTreeSet::from(["str-00001".to_string()]);
        assert!(
            record_cites(&ledger, &vault, "sess-cite-2", &one).is_empty(),
            "ambiguous"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// TDD order: red then green at the same HEAD, cite at Stop. The latest outcome wins: helpful, not harmful.
    #[test]
    fn test_red_then_green_at_same_head_credits_green() {
        let tmp = std::env::temp_dir().join(format!("hive-score-tdd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        std::fs::create_dir_all(vault.join("projects").join("demo")).unwrap();
        std::fs::write(
            vault.join("projects/demo/playbook.md"),
            "## strategies\n- [str-00001] seen=0 helpful=0 harmful=0 :: lesson\n",
        )
        .unwrap();
        let ledger = tmp.join("ledger.jsonl");
        let refs = ["demo:str-00001".to_string()];
        record(
            &ledger,
            "inject",
            "demo",
            "",
            &[],
            &refs,
            0.0,
            None,
            Some("sess-tdd"),
        );
        let score = |code| {
            score_session(
                &ledger,
                &vault,
                Some("sess-tdd"),
                code,
                None,
                Some(&tmp),
                "hook",
            )
        };
        assert!(score(1).unwrap().scored);
        assert!(
            score(0).unwrap().scored,
            "a changed outcome at the same HEAD is recorded"
        );
        let cited = BTreeSet::from(["str-00001".to_string()]);
        record_cites(&ledger, &vault, "sess-tdd", &cited);
        let b = &crate::ace::load(&vault, "demo").unwrap()["strategies"][0];
        assert_eq!((b.helpful, b.harmful), (1, 0));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// TDD across turns: red, Stop (credits red), green, Stop at the same HEAD. The later outcome replaces
    /// the earlier credit: helpful=1 harmful=0, one effective credit, and `ledger score` reports what the next
    /// Stop credits.
    #[test]
    fn test_stop_between_red_and_green_replaces_the_red_credit() {
        let tmp = std::env::temp_dir().join(format!("hive-score-tdd2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        std::fs::create_dir_all(vault.join("projects").join("demo")).unwrap();
        std::fs::write(
            vault.join("projects/demo/playbook.md"),
            "## strategies\n- [str-00001] seen=0 helpful=0 harmful=0 :: lesson\n",
        )
        .unwrap();
        let ledger = tmp.join("ledger.jsonl");
        let refs = ["demo:str-00001".to_string()];
        record(
            &ledger,
            "inject",
            "demo",
            "",
            &[],
            &refs,
            0.0,
            None,
            Some("sess-tdd2"),
        );
        let score = |code| {
            score_session(
                &ledger,
                &vault,
                Some("sess-tdd2"),
                code,
                None,
                Some(&tmp),
                "hook",
            )
        };
        let cited = BTreeSet::from(["str-00001".to_string()]);
        let counters = || {
            let b = &crate::ace::load(&vault, "demo").unwrap()["strategies"][0];
            (b.helpful, b.harmful)
        };
        assert!(score(1).unwrap().bullets.is_empty(), "not cited yet");
        record_cites(&ledger, &vault, "sess-tdd2", &cited);
        assert_eq!(counters(), (0, 1), "stop 1 credits the red run");
        let green = score(0).unwrap();
        assert_eq!(green.bullets, refs.to_vec(), "the next Stop replaces it");
        record_cites(&ledger, &vault, "sess-tdd2", &cited);
        assert_eq!(
            counters(),
            (1, 0),
            "the latest outcome replaced the red credit"
        );
        record_cites(&ledger, &vault, "sess-tdd2", &cited);
        assert_eq!(counters(), (1, 0), "a third Stop changes nothing");
        let rows = read_ledger(&ledger, None, None);
        let pending = pending_credit(&rows, "sess-tdd2", &repo_head_of(&rows), true, &refs);
        assert!(pending.is_empty(), "one effective credit, green");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// green, Stop, red, Stop at one HEAD: the red outcome replaces the green credit, and the `test_pass`
    /// evidence that credit wrote leaves the sidecar with it (stale_since falls back to what remains); a
    /// later green, Stop writes it again.
    #[test]
    fn test_replaced_green_credit_takes_its_evidence_with_it() {
        let tmp = std::env::temp_dir().join(format!("hive-score-undo-ev-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        std::fs::create_dir_all(vault.join("projects").join("demo")).unwrap();
        std::fs::write(
            vault.join("projects/demo/playbook.md"),
            "## strategies\n- [str-00001] seen=0 helpful=0 harmful=0 :: lesson\n",
        )
        .unwrap();
        let ledger = tmp.join("ledger.jsonl");
        let refs = ["demo:str-00001".to_string()];
        record(
            &ledger,
            "inject",
            "demo",
            "",
            &[],
            &refs,
            0.0,
            None,
            Some("sess-undo"),
        );
        let cited = BTreeSet::from(["str-00001".to_string()]);
        let score_stop = |code| {
            let s = score_session(
                &ledger,
                &vault,
                Some("sess-undo"),
                code,
                None,
                Some(&tmp),
                "hook",
            );
            assert!(s.unwrap().scored);
            record_cites(&ledger, &vault, "sess-undo", &cited);
        };
        let state = || {
            let b = &crate::ace::load(&vault, "demo").unwrap()["strategies"][0];
            let meta = crate::quorum::load(&vault.join("projects/demo/playbook.meta.jsonl"));
            let passes = meta.get("str-00001").map_or(0, |m| {
                m.evidence.iter().filter(|e| e.kind == "test_pass").count()
            });
            (b.helpful, b.harmful, passes)
        };
        score_stop(0);
        assert_eq!(state(), (1, 0, 1), "green credit with its evidence");
        score_stop(1);
        assert_eq!(state(), (0, 1, 0), "no test_pass evidence left");
        score_stop(0);
        assert_eq!(state(), (1, 0, 1), "green again: evidence again");
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// A hand-run (`manual`) outcome never overrides a trusted one at the same (session, HEAD): `ledger score`
    /// refuses it, and a manual row that is in the ledger anyway is ignored by the next Stop. Without a
    /// trusted row a manual one still counts.
    #[test]
    fn test_manual_outcome_never_overrides_a_trusted_one() {
        let tmp = std::env::temp_dir().join(format!("hive-score-manual-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        std::fs::create_dir_all(vault.join("projects").join("demo")).unwrap();
        std::fs::write(
            vault.join("projects/demo/playbook.md"),
            "## strategies\n- [str-00001] seen=0 helpful=0 harmful=0 :: lesson\n",
        )
        .unwrap();
        let ledger = tmp.join("ledger.jsonl");
        let refs = ["demo:str-00001".to_string()];
        let cited = BTreeSet::from(["str-00001".to_string()]);
        let counters = || {
            let b = &crate::ace::load(&vault, "demo").unwrap()["strategies"][0];
            (b.helpful, b.harmful)
        };
        let score = |s: &str, code, via| {
            score_session(&ledger, &vault, Some(s), code, None, Some(&tmp), via).unwrap()
        };
        record(
            &ledger,
            "inject",
            "demo",
            "",
            &[],
            &refs,
            0.0,
            None,
            Some("s-man"),
        );
        assert!(score("s-man", 0, "testcache").scored);
        record_cites(&ledger, &vault, "s-man", &cited);
        assert_eq!(counters(), (1, 0));
        let red = score("s-man", 1, "manual");
        assert!(
            !red.scored && red.reason.contains("trusted"),
            "{}",
            red.reason
        );
        let head = repo_head_of(&read_ledger(&ledger, None, None));
        let q = "exit_code=1;reward=-1";
        crate::ledger::record_outcome(&ledger, "demo", q, "s-man", &head, "manual", "");
        record_cites(&ledger, &vault, "s-man", &cited);
        assert_eq!(counters(), (1, 0), "the trusted green still stands");

        record(
            &ledger,
            "inject",
            "demo",
            "",
            &[],
            &refs,
            0.0,
            None,
            Some("s-man2"),
        );
        assert!(
            score("s-man2", 1, "manual").scored,
            "no trusted row: manual counts"
        );
        record_cites(&ledger, &vault, "s-man2", &cited);
        assert_eq!(counters(), (1, 1));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    /// Evidence from a credit carries the outcome row's ts: the same ledger credited at two wall-clock times
    /// writes the same sidecar bytes.
    #[test]
    fn test_credit_evidence_ts_comes_from_the_ledger_row() {
        let tmp = std::env::temp_dir().join(format!("hive-score-ts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let row = |event: &str, query: &str, refs: &[&str]| {
            serde_json::json!({"ts": "2026-11-20T10:00:00+00:00", "session_id": "sess-ts", "agent": "claude",
                "project": "demo", "event": event, "query": query, "hits": [], "injected_bullets": refs,
                "duration_ms": 0.0, "repo_sha": "abc1234", "via": "hook"})
            .to_string()
        };
        let ledger_text = [
            row("inject", "", &["demo:str-00001"]),
            row("cite", "", &["demo:str-00001"]),
            row("session_scored", "exit_code=0;reward=1", &[]),
        ]
        .join("\n")
            + "\n";
        let sidecar = |name: &str| {
            let dir = tmp.join(name);
            let vault = dir.join("vault");
            std::fs::create_dir_all(vault.join("projects").join("demo")).unwrap();
            std::fs::write(
                vault.join("projects/demo/playbook.md"),
                "## strategies\n- [str-00001] seen=0 helpful=0 harmful=0 :: lesson\n",
            )
            .unwrap();
            let ledger = dir.join("ledger.jsonl");
            std::fs::write(&ledger, &ledger_text).unwrap();
            let (credited, _) = credit_session(&ledger, &vault, "sess-ts", None);
            assert_eq!(credited, ["demo:str-00001"]);
            std::fs::read(vault.join("projects/demo/playbook.meta.jsonl")).unwrap()
        };
        let a = sidecar("a");
        std::thread::sleep(std::time::Duration::from_millis(1100));
        let b = sidecar("b");
        assert_eq!(String::from_utf8_lossy(&a), String::from_utf8_lossy(&b));
        let rec: crate::quorum::Meta = serde_json::from_slice(&a[..a.len() - 1]).unwrap();
        assert_eq!(
            rec.evidence[0].ts,
            Some(1_795_168_800),
            "2026-11-20T10:00:00Z"
        );
        let _ = std::fs::remove_dir_all(&tmp);
    }

    fn repo_head_of(rows: &[LedgerEntry]) -> String {
        rows.iter()
            .find(|e| e.event == "session_scored")
            .map(|e| e.repo_sha.clone())
            .unwrap_or_default()
    }

    /// ADR 0011 decision 3: one outcome per (session, HEAD) never adds counters twice; an anonymous
    /// per-process session is never scored (it would credit whatever session ran last).
    #[test]
    fn test_score_is_idempotent_per_session_and_head() {
        let tmp = std::env::temp_dir().join(format!("hive-score-idem-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let vault = tmp.join("vault");
        std::fs::create_dir_all(vault.join("projects").join("demo")).unwrap();
        std::fs::write(
            vault.join("projects/demo/playbook.md"),
            "## strategies\n- [str-00001] seen=0 helpful=0 harmful=0 :: lesson\n",
        )
        .unwrap();
        let ledger = tmp.join("ledger.jsonl");
        let refs = ["demo:str-00001".to_string()];
        record(
            &ledger,
            "inject",
            "demo",
            "",
            &[],
            &refs,
            0.0,
            None,
            Some("sess-idem-1"),
        );
        record(
            &ledger,
            "cite",
            "demo",
            "",
            &[],
            &refs,
            0.0,
            None,
            Some("sess-idem-1"),
        );
        let score =
            |s: &str| score_session(&ledger, &vault, Some(s), 0, None, Some(&tmp), "hook").unwrap();
        let first = score("sess-idem-1");
        assert!(first.scored, "{}", first.reason);
        let again = score("sess-idem-1");
        assert!(
            !again.scored && again.reason.contains("already scored"),
            "{}",
            again.reason
        );
        let anon = score("proc-1-20260101T000000");
        assert!(
            !anon.scored && anon.reason.contains("anonymous"),
            "{}",
            anon.reason
        );
        for _ in 0..2 {
            record_cites(&ledger, &vault, "sess-idem-1", &BTreeSet::new()); // two Stops
        }
        let helpful = crate::ace::load(&vault, "demo").unwrap()["strategies"][0].helpful;
        assert_eq!(helpful, 1);
        let rows = read_ledger(&ledger, None, None);
        let scored: Vec<_> = rows
            .iter()
            .filter(|e| e.event == "session_scored")
            .collect();
        assert_eq!(scored.len(), 1);
        let credits: Vec<_> = rows.iter().filter(|e| e.event == "credit").collect();
        assert_eq!(credits.len(), 1);
        assert_eq!(credits[0].injected_bullets, refs.to_vec());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
