//! Outcome scoring (`hive ledger score`): credits or penalises the playbook lessons and skills a session used,
//! from its test exit code. Lives outside `ledger` so the ledger stays a leaf module (it only records and reads).

use crate::ledger::{read_ledger, record, scoped_ref, split_ref, LedgerEntry};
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
        if e.event == "skill" && !e.project.is_empty() && !plan.skills.contains(&e.project) {
            plan.skills.push(e.project.clone());
        }
    }
    plan.scope = session_project.unwrap_or_else(|| "global".to_string());
    plan
}

/// (scope, id) pairs a plan credits.
pub fn targets(plan: &SessionPlan) -> Vec<(String, String)> {
    plan.bullets
        .iter()
        .filter_map(|r| split_ref(r).map(|(s, id)| (s.to_string(), id.to_string())))
        .collect()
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

/// Tag each (scope, id) target once in its own playbook; skills in `skill_scope`. Returns the change count.
pub fn apply_credit(
    vault: &Path,
    session: &str,
    success: bool,
    targets: &[(String, String)],
    skills: &[String],
    skill_scope: &str,
) -> usize {
    let tag = |id: String, session: Option<String>, evidence| crate::ace::TagOp {
        id,
        helpful: success.then_some(1),
        harmful: (!success).then_some(1),
        session,
        evidence,
    };
    let mut by_scope: BTreeMap<String, Vec<crate::ace::TagOp>> = BTreeMap::new();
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
        match crate::ace::apply_with_lock(vault, &scope, &ops) {
            Ok(ch) => changes += ch,
            Err(e) => eprintln!("ledger score: {scope} not credited: {e}"),
        }
    }
    changes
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

    let books = load_books(
        vault_path,
        &ledger_scopes(&entries, &target_session_id, project),
    );
    let plan = session_plan(&entries, &target_session_id, project, &books);
    let (scope, bullets, skills) = (
        plan.scope.clone(),
        plan.bullets.clone(),
        plan.skills.clone(),
    );
    let is_success = test_exit_code == 0;
    let reward: i64 = if is_success { 1 } else { -1 };
    let changes = apply_credit(
        vault_path,
        &target_session_id,
        is_success,
        &targets(&plan),
        &skills,
        &scope,
    );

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

#[cfg(test)]
mod tests {
    use super::*;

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
        let res = score_session(&ledger, &vault, Some("sess-route-1"), 0, None, None).unwrap();
        assert_eq!(res.bullets, vec!["demo:str-00001".to_string()]);
        let helpful =
            |scope: &str| crate::ace::load(&vault, scope).unwrap()["strategies"][0].helpful;
        assert_eq!((helpful("demo"), helpful("global")), (1, 0));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
