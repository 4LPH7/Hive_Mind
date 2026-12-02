//! Outcome scoring (`hive ledger score`): credits or penalises the playbook lessons and skills a session used,
//! from its test exit code. Lives outside `ledger` so the ledger stays a leaf module (it only records and reads).

use crate::ledger::{read_ledger, record, LedgerEntry};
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
}

pub fn session_plan(entries: &[LedgerEntry], session: &str, project: Option<&str>) -> SessionPlan {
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
        for b in &e.injected_bullets {
            if !plan.bullets.contains(b) {
                plan.bullets.push(b.clone());
            }
        }
        if e.event == "skill" && !e.project.is_empty() && !plan.skills.contains(&e.project) {
            plan.skills.push(e.project.clone());
        }
    }
    plan.scope = session_project.unwrap_or_else(|| "global".to_string());
    plan
}

/// (scope, id) pairs a plan credits: each bullet in the session scope and in global, where it exists.
pub fn targets(plan: &SessionPlan, books: &Books) -> Vec<(String, String)> {
    let mut scopes = vec![plan.scope.clone()];
    if plan.scope != "global" {
        scopes.push("global".to_string());
    }
    let mut out = Vec::new();
    for b in &plan.bullets {
        for s in &scopes {
            if books.get(s).is_some_and(|ids| ids.contains(b)) {
                out.push((s.clone(), b.clone()));
            }
        }
    }
    out
}

/// (scope, id) pairs a ledger bullet ref names: a bare id in a row of `row_project` names that project's
/// bullet and the global one, where each exists.
pub fn resolve_refs(raw: &str, row_project: &str, books: &Books) -> Vec<(String, String)> {
    let mut scopes = vec!["global"];
    if !matches!(row_project, "" | "all" | "global") {
        scopes.insert(0, row_project);
    }
    scopes
        .into_iter()
        .filter(|s| books.get(*s).is_some_and(|ids| ids.contains(raw)))
        .map(|s| (s.to_string(), raw.to_string()))
        .collect()
}

fn not_scored(session: &str, exit: i32, project: Option<&str>) -> ScoredSessionResult {
    ScoredSessionResult {
        session_id: session.to_string(),
        scored: false,
        reward: 0,
        test_exit_code: exit,
        bullets: Vec::new(),
        skills: Vec::new(),
        scope: project.unwrap_or("global").to_string(),
        changes: 0,
    }
}

pub fn score_session(
    ledger_path: &Path,
    vault_path: &Path,
    session_id: Option<&str>,
    test_exit_code: i32,
    project: Option<&str>,
    _repo_dir: Option<&Path>,
) -> Result<ScoredSessionResult, String> {
    let entries = read_ledger(ledger_path, None, None);
    let target_session_id = match session_id {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => entries
            .iter()
            .rev()
            .find(|e| !e.session_id.is_empty())
            .map(|e| e.session_id.clone())
            .unwrap_or_default(),
    };
    if target_session_id.is_empty() || !entries.iter().any(|e| e.session_id == target_session_id) {
        return Ok(not_scored(&target_session_id, test_exit_code, project));
    }

    let plan = session_plan(&entries, &target_session_id, project);
    let (scope, bullets, skills) = (
        plan.scope.clone(),
        plan.bullets.clone(),
        plan.skills.clone(),
    );
    let is_success = test_exit_code == 0;
    let reward: i64 = if is_success { 1 } else { -1 };

    let mut tag_ops = Vec::new();
    for b in &bullets {
        tag_ops.push(crate::ace::TagOp {
            id: b.clone(),
            helpful: if is_success { Some(1) } else { None },
            harmful: if !is_success { Some(1) } else { None },
            session: Some(target_session_id.clone()),
            // QUOR-02: a passing test run in the bullet's session is the strongest evidence
            evidence: is_success.then(|| "test_pass".to_string()),
        });
    }
    for s in &skills {
        tag_ops.push(crate::ace::TagOp {
            id: format!("skill:{}", s),
            helpful: if is_success { Some(1) } else { None },
            harmful: if !is_success { Some(1) } else { None },
            session: None,
            evidence: None,
        });
    }

    let mut changes = 0;
    if !tag_ops.is_empty() {
        let delta_ops = crate::ace::DeltaOps {
            add: None,
            tag: Some(tag_ops.clone()),
            remove: None,
        };
        if let Ok(ch) = crate::ace::apply_with_lock(vault_path, &scope, &delta_ops) {
            changes += ch;
        }
        if scope != "global" {
            let _ = crate::ace::apply_with_lock(vault_path, "global", &delta_ops)
                .map(|ch| changes += ch);
        }
    }

    record(
        ledger_path,
        "session_scored",
        &scope,
        &format!("exit_code={};reward={}", test_exit_code, reward),
        &skills,
        &bullets,
        0.0,
        None,
        Some(&target_session_id),
    );

    Ok(ScoredSessionResult {
        session_id: target_session_id,
        scored: true,
        reward,
        test_exit_code,
        bullets,
        skills,
        scope,
        changes,
    })
}
