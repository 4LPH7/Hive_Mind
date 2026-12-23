use super::*;
use crate::ledger::{read_ledger, record};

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

/// `score-run` recorded a failing command for `session`.
fn failed(ledger: &Path, session: &str) -> bool {
    let rows = read_ledger(ledger, None, None).unwrap();
    let mut mine = rows.iter().filter(|e| e.session_id == session);
    mine.any(|e| trusted_outcome(e) && !is_pass(&e.query))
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
    let rows = read_ledger(&ledger, None, None).unwrap();
    assert!(
        !rows.iter().any(|e| e.event == "session_scored"),
        "no outcome row"
    );
    let git_cmd: Vec<String> = ["git", "no-such-cmd"].map(String::from).to_vec();
    let (code, res) = score_run(&ledger, &dir, Some("s-run"), &git_cmd, None, Some(&dir)).unwrap();
    assert_ne!(code, 0);
    assert!(res.scored, "{}", res.reason);
    assert!(failed(&ledger, "s-run"));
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
    assert!(failed(&ledger, "s-argv"));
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
    let helpful = |scope: &str| crate::ace::load(&vault, scope).unwrap()["strategies"][0].helpful;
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
    let helpful =
        |scope: &str, i: usize| crate::ace::load(&vault, scope).unwrap()["strategies"][i].helpful;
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
    let rows = read_ledger(&ledger, None, None).unwrap();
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
        let meta = crate::quorum::load(&vault.join("projects/demo/playbook.meta.jsonl")).unwrap();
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
    let head = repo_head_of(&read_ledger(&ledger, None, None).unwrap());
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
    let rows = read_ledger(&ledger, None, None).unwrap();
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

/// Ledgers written up to 2.15 hold `skill` rows, whose project is a skill's name, and credit for `skill:<name>`. They
/// must not change which project or lessons a session is credited for.
#[test]
fn test_old_skill_rows_do_not_change_credit() {
    let row = |event: &str, project: &str, query: &str, refs: &[&str]| -> LedgerEntry {
        serde_json::from_value(serde_json::json!({
            "ts": "2026-12-01T10:00:00Z", "session_id": "s", "agent": "claude", "project": project, "event": event,
            "query": query, "hits": [], "injected_bullets": refs, "duration_ms": 0.0
        }))
        .unwrap()
    };
    let rows = [
        row("skill", "deploy-helper", "deploy", &[]),
        row("context", "demo", "", &["demo:pit-00001"]),
        row("cite", "demo", "", &["demo:pit-00001"]),
        row(
            "credit",
            "demo",
            "exit_code=0;reward=1",
            &["skill:deploy-helper"],
        ),
    ];
    let plan = session_plan(&rows, "s", None, &books());
    assert_eq!(plan.scope, "demo");
    let todo = pending_credit(&rows, "s", "", true, &eligible(&plan));
    assert_eq!(todo, [("demo:pit-00001".to_string(), None)]);
}
