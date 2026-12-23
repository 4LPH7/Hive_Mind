use crate::quorum::*;
use std::collections::BTreeMap;

/// `dir` made a git repo with one empty commit; returns `commit:<short sha>`, a ref ADR 0011 decision 7
/// accepts for a vault at `dir`.
pub(crate) fn commit_ref_in(dir: &std::path::Path) -> String {
    std::fs::create_dir_all(dir).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };
    git(&["init", "-q"]);
    git(&[
        "-c",
        "user.name=hive",
        "-c",
        "user.email=hive@test",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "init",
    ]);
    format!("commit:{}", git(&["rev-parse", "--short", "HEAD"]))
}

/// A task filters out bullets that share no content word with it ("the" does not count); the two
/// highest-net global bullets stay pinned.
#[test]
fn test_select_drops_unrelated_bullets_keeps_two_pins() {
    let vault = std::env::temp_dir().join(format!("hive_ace_select_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&vault);
    std::fs::create_dir_all(vault.join("_meta")).unwrap();
    std::fs::write(
        vault.join("_meta").join("playbook.md"),
        "## strategies\n- [str-00003] seen=5 helpful=5 harmful=0 :: Hive ranking of the search results uses a coverage boost\n\
         ## pitfalls\n- [pit-00004] seen=1 helpful=1 harmful=0 :: Caption timing drifts when the subtitle offset is wrong\n\
         ## commands\n- [cmd-00001] seen=9 helpful=9 harmful=0 :: Write scripts to files before running them\n\
         ## conventions\n- [con-00002] seen=8 helpful=8 harmful=0 :: Keep commits small and conventional\n\
         - [con-00005] seen=8 helpful=8 harmful=0 :: Prefer early returns over nesting\n\
         - [con-00006] seen=1 helpful=1 harmful=0 :: 設定の変更は必ず記録する\n",
    )
    .unwrap();
    super::approve_with_lock(&vault, "global", true).unwrap();
    let ids = |task: &str| {
        super::select(
            &vault,
            &vault.join("no-ledger.jsonl"),
            &["global".to_string()],
            task,
            super::INJECT_LIMIT,
        )
        .into_iter()
        .map(|(_, _, b)| b.id)
        .collect::<Vec<_>>()
    };
    assert_eq!(
        ids("fix the caption timing"),
        vec!["cmd-00001", "con-00002", "pit-00004"]
    );
    assert_eq!(
        ids("設定を変更したい"),
        vec!["cmd-00001", "con-00002", "con-00006"]
    );
    assert_eq!(ids("").len(), 6, "no task, no filter");
    let _ = std::fs::remove_dir_all(&vault);
}

/// ADR 0011 decision 5: 9 exploit slots by net, 3 explore slots by UCB over exposures. Sourced scouts and
/// quorum bullets are explorable, unsourced scouts never; rarely shown bullets rotate in.
#[test]
fn test_select_explores_scouts_and_quorum_by_ucb() {
    let vault = std::env::temp_dir().join(format!("hive_ace_explore_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&vault);
    std::fs::create_dir_all(vault.join("_meta")).unwrap();
    let mut md = String::from("## commands\n");
    for i in 1..=12 {
        md += &format!(
            "- [cmd-{i:05}] seen={h} helpful={h} harmful=0 :: command lesson {i}\n",
            h = 20 - i
        );
    }
    md += "## pitfalls\n- [pit-00001] seen=1 helpful=0 harmful=0 :: sourced scout\n\
           - [pit-00002] seen=1 helpful=0 harmful=0 :: unsourced scout\n\
           - [pit-00003] seen=1 helpful=0 harmful=0 :: quorum lesson\n";
    std::fs::write(vault.join("_meta").join("playbook.md"), md).unwrap();
    let ev = r#"[{"session":"sa","agent":"a","kind":"confirm"},{"session":"sb","agent":"a","kind":"self_tag"}]"#;
    std::fs::write(
        vault.join("_meta").join("playbook.meta.jsonl"),
        [
            r#"{"id":"pit-00001","state":"scout","origin_session":"s","origin_agent":"a","origin_ts":1,"failure_ref":"commit:abc1234","evidence":[]}"#.to_string(),
            r#"{"id":"pit-00002","state":"scout","origin_session":"s","origin_agent":"a","origin_ts":1,"failure_ref":"","evidence":[]}"#.to_string(),
            format!(r#"{{"id":"pit-00003","state":"quorum","origin_session":"s","origin_agent":"a","origin_ts":1,"evidence":{ev}}}"#),
        ]
        .join("\n")
            + "\n",
    )
    .unwrap();
    super::approve_with_lock(&vault, "global", true).unwrap(); // the 12 without a record
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let pick = |shown: &crate::exposure::Counts| {
        super::select_at(&vault, &["global".to_string()], "", 12, today, shown)
            .into_iter()
            .map(|(_, _, b)| b.id)
            .collect::<Vec<_>>()
    };
    let none = crate::exposure::Counts::new();
    let first = pick(&none);
    assert_eq!(first.len(), 12);
    assert_eq!(
        &first[..9],
        (1..=9).map(|i| format!("cmd-{i:05}")).collect::<Vec<_>>()
    );
    assert_eq!(
        &first[9..],
        ["pit-00003", "cmd-00010", "cmd-00011"],
        "no exposures: evidence score, then id"
    );
    assert_eq!(first, pick(&none), "deterministic");
    let key = |id: &str| ("global".to_string(), id.to_string());
    let shown = crate::exposure::Counts::from([
        (key("cmd-00010"), 5),
        (key("cmd-00011"), 5),
        (key("cmd-00012"), 5),
        (key("pit-00003"), 3),
    ]);
    assert_eq!(
        &pick(&shown)[9..],
        ["pit-00001", "pit-00003", "cmd-00010"],
        "never-shown sourced scout first; the unsourced one never"
    );
    let _ = std::fs::remove_dir_all(&vault);
}

/// Few canonical bullets (after demotions): the slots they leave are filled by explorable quorum bullets
/// and sourced scouts in UCB order, so a selection still reaches INJECT_LIMIT when enough exist.
#[test]
fn test_select_backfills_from_explorables_when_canonical_runs_short() {
    let vault = std::env::temp_dir().join(format!("hive_ace_backfill_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&vault);
    std::fs::create_dir_all(vault.join("_meta")).unwrap();
    let mut md = String::from("## commands\n");
    let mut meta = Vec::new();
    for i in 1..=20 {
        md += &format!("- [cmd-{i:05}] seen=1 helpful=1 harmful=0 :: command lesson {i}\n");
        if i > 4 {
            let state = if i % 2 == 0 { "quorum" } else { "scout" };
            meta.push(format!(
                r#"{{"id":"cmd-{i:05}","state":"{state}","origin_session":"s","origin_agent":"a","origin_ts":1,"failure_ref":"commit:abc1234","evidence":[]}}"#
            ));
        }
    }
    std::fs::write(vault.join("_meta").join("playbook.md"), md).unwrap();
    std::fs::write(
        vault.join("_meta").join("playbook.meta.jsonl"),
        meta.join("\n") + "\n",
    )
    .unwrap();
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let key = |id: &str| ("global".to_string(), id.to_string());
    let shown = crate::exposure::Counts::from([(key("cmd-00005"), 9), (key("cmd-00006"), 1)]);
    let pick = || {
        super::select_at(
            &vault,
            &["global".to_string()],
            "",
            INJECT_LIMIT,
            today,
            &shown,
        )
        .into_iter()
        .map(|(_, _, b)| b.id)
        .collect::<Vec<_>>()
    };
    let got = pick();
    assert_eq!(got.len(), INJECT_LIMIT, "{got:?}");
    assert_eq!(
        &got[..4],
        (1..=4).map(|i| format!("cmd-{i:05}")).collect::<Vec<_>>(),
        "canonical first"
    );
    let unique: HashSet<&String> = got.iter().collect();
    assert_eq!(unique.len(), got.len(), "no bullet twice");
    assert!(
        !got.contains(&"cmd-00005".to_string()),
        "most shown: last in UCB order"
    );
    assert_eq!(got, pick(), "deterministic");
    let _ = std::fs::remove_dir_all(&vault);
}

#[test]
fn test_evidence_weights_and_same_session_repeat() {
    let meta = reconcile(
        &MetaMap::new(),
        &["pit-00001".into()],
        &[],
        "sa",
        "claude",
        0,
    );
    let tag = |m: &MetaMap, s: &str, hint: &str| {
        add_evidence(
            m,
            &[Tag {
                id: "pit-00001".into(),
                session: s.into(),
                agent: "claude".into(),
                hint: hint.into(),
                ts: None,
                head: None,
            }],
            &BTreeMap::new(),
        )
    };
    let m = tag(&meta, "sa", "");
    assert_eq!(score(&m["pit-00001"]), 0.35);
    let m = tag(&m, "sa", "");
    assert_eq!(score(&m["pit-00001"]), 0.35);
    let m = tag(&m, "sa", "test_pass");
    assert_eq!(score(&m["pit-00001"]), 1.0);
    let m = tag(&m, "sb", "");
    assert_eq!(score(&m["pit-00001"]), 2.0);
    assert_eq!(sessions(&m["pit-00001"]).len(), 2);
    // Python-form TAG {id, helpful: n, session, evidence} must survive parse_delta
    let d = crate::ace::parse_delta(
        r#"{"operations":[{"type":"TAG","id":"x","helpful":2,"session":"s9","evidence":"test_pass"}]}"#,
    )
    .unwrap();
    let t = &d.tag.unwrap()[0];
    assert_eq!(
        (t.helpful, t.session.as_deref(), t.evidence.as_deref()),
        (Some(1), None, None),
        "one vote whatever the number; trusted-only fields are dropped from deltas"
    );
    let native = crate::ace::parse_delta(
        r#"{"tag":[{"id":"x","helpful":1,"session":"fake","evidence":"test_pass"}]}"#,
    )
    .unwrap();
    assert_eq!(native.tag.unwrap()[0].session, None);
    // anonymous proc- sessions share one bucket at self-tag weight
    let anon = tag(&tag(&meta, "proc-1-a", "test_pass"), "proc-2-b", "");
    assert_eq!(
        (score(&anon["pit-00001"]), state_of(&anon, "pit-00001")),
        (0.35, "scout")
    );
    // QUOR-03 promotion: 2 sessions at 2.0 -> canonical; 2 sessions at 1.35 -> quorum; 1 session never
    assert_eq!(state_of(&m, "pit-00001"), "canonical");
    let q = tag(&tag(&meta, "sa", ""), "sc", "");
    assert_eq!(
        (score(&q["pit-00001"]), state_of(&q, "pit-00001")),
        (1.35, "quorum")
    );
    let one = tag(&tag(&meta, "sa", "test_pass"), "sa", "");
    assert_eq!(state_of(&one, "pit-00001"), "scout");
    assert!(injectable("canonical") && !injectable("scout") && !injectable("retired"));
    let legacy = tag(&MetaMap::new(), "sa", "");
    assert_eq!(
        (state_of(&legacy, "pit-00001"), score(&legacy["pit-00001"])),
        ("scout", 1.0),
        "no record means unproven, and one vote does not change that"
    );
}

#[test]
fn test_apply_with_lock_records_scout_then_retired_without_id_reuse() {
    let vault = std::env::temp_dir().join(format!("hive-quorum-apply-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&vault);
    // ADR 0011 decision 7: ADDs cite a commit sha now (an unsourced ADD is rejected)
    let sha = commit_ref_in(&vault);
    let add = |c: &str| {
        crate::ace::parse_delta(&format!(
            r#"{{"add":[{{"section":"pitfalls","content":"{c}","failure_ref":"{sha}"}}]}}"#
        ))
        .unwrap()
    };
    let ledger = vault.join("ledger.jsonl");
    crate::ace::apply_with_lock(
        &vault,
        &ledger,
        "demo",
        &add("first scout lesson about tokenizer"),
    )
    .unwrap();
    let mf = meta_path(&crate::ace::scope_path(&vault, "demo").unwrap());
    let m = crate::quorum::load(&mf).unwrap();
    let (id, rec) = m.iter().next().unwrap();
    assert_eq!(rec.state, "scout");
    let id = id.clone();
    let tag =
        crate::ace::parse_delta(&format!(r#"{{"tag":[{{"id":"{id}","harmful":9}}]}}"#)).unwrap();
    for expect in ["scout", "scout", "retired"] {
        crate::ace::apply_with_lock(&vault, &ledger, "demo", &tag).unwrap();
        let state = crate::quorum::load(&mf).unwrap();
        assert_eq!(
            state_of(&state, &id),
            expect,
            "one vote per delta, whatever number it gives"
        );
    }
    crate::ace::apply_with_lock(
        &vault,
        &ledger,
        "demo",
        &add("another unrelated graph cache rule"),
    )
    .unwrap();
    let m = crate::quorum::load(&mf).unwrap();
    assert_eq!(m.len(), 2, "second ADD got a fresh id: {m:?}");
    let _ = std::fs::remove_dir_all(&vault);
}

/// ADR 0011 decision 9: an ADD restating a bullet of another section (same polarity, >= 2 shared anchors)
/// is rejected naming it; opposite polarity is a QUOR-04 conflict, not a duplicate, and is added.
#[test]
fn test_cross_section_duplicate_is_rejected_naming_the_existing_id() {
    let vault = std::env::temp_dir().join(format!("hive-ace-dup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&vault);
    std::fs::create_dir_all(vault.join("_meta")).unwrap();
    std::fs::write(
        vault.join("_meta").join("playbook.md"),
        "## strategies\n- [str-00001] seen=1 helpful=0 harmful=0 :: rebuild with `hive index` before `hive_search` after a pull\n\
         ## commands\n- [cmd-00001] seen=1 helpful=0 harmful=0 :: run `cargo test` with --target-dir set\n",
    )
    .unwrap();
    let ledger = vault.join("ledger.jsonl");
    let sha = commit_ref_in(&vault);
    let add = |sec: &str, c: &str| {
        parse_delta(&format!(
            r#"{{"add":[{{"section":"{sec}","content":"{c}","failure_ref":"{sha}"}}]}}"#
        ))
        .unwrap()
    };
    let err = apply_with_lock(
        &vault,
        &ledger,
        "global",
        &add(
            "commands",
            "call `hive_search` only after `hive index` finished",
        ),
    )
    .unwrap_err();
    assert!(
        err.contains(
            "duplicates str-00001 (strategies), same polarity, shares `hive index`, `hive_search`"
        ),
        "{err}"
    );
    assert!(err.contains("TAG str-00001 helpful"), "{err}");
    // opposite polarity: a conflict for QUOR-04 to report, not a duplicate
    apply_with_lock(
        &vault,
        &ledger,
        "global",
        &add(
            "pitfalls",
            "never call `hive_search` before `hive index` finished",
        ),
    )
    .unwrap();
    // one shared anchor is not enough
    apply_with_lock(
        &vault,
        &ledger,
        "global",
        &add("pitfalls", "`hive index` is slow on a cold disk"),
    )
    .unwrap();
    assert_eq!(super::load(&vault, "global").unwrap()["pitfalls"].len(), 2);
    let _ = std::fs::remove_dir_all(&vault);
}

/// ADDs are checked after the delta's REMOVEs, as `apply_reserving` runs them: removing a bullet and adding
/// its near-duplicate needs a failure_ref (it mints a new bullet), and a rewrite that shares the removed
/// bullet's anchors is not a duplicate of it.
#[test]
fn test_add_checks_see_the_delta_removes() {
    let vault = std::env::temp_dir().join(format!("hive-ace-rm-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&vault);
    std::fs::create_dir_all(vault.join("_meta")).unwrap();
    std::fs::write(
        vault.join("_meta").join("playbook.md"),
        "## strategies\n- [str-00001] seen=1 helpful=0 harmful=0 :: rebuild with `hive index` before `hive_search` after a pull\n",
    )
    .unwrap();
    let ledger = vault.join("ledger.jsonl");
    let near_dup = r#"{"remove":["str-00001"],"reason":"reworded","add":[{"section":"strategies","content":"rebuild with `hive index` before `hive_search` after every pull"}]}"#;
    let err =
        apply_with_lock(&vault, &ledger, "global", &parse_delta(near_dup).unwrap()).unwrap_err();
    assert!(
        err.contains("ADD rejected (strategies:") && err.contains("failure_ref \"\""),
        "{err}"
    );
    let sha = commit_ref_in(&vault);
    let rewrite = format!(
        r#"{{"remove":["str-00001"],"reason":"reworded","add":[{{"section":"commands","content":"run `hive index` once, then `hive_search` stays fresh","failure_ref":"{sha}"}}]}}"#
    );
    apply_with_lock(&vault, &ledger, "global", &parse_delta(&rewrite).unwrap()).unwrap();
    let s = super::load(&vault, "global").unwrap();
    assert!(s["strategies"].is_empty());
    assert_eq!(s["commands"][0].id, "cmd-00001");
    let _ = std::fs::remove_dir_all(&vault);
}

/// A near-duplicate ADD is checked like a new one: an unsourced, weak, invented, `err:` or session ref is
/// refused and reinforces nothing; only a commit sha that exists reinforces the bullet. A failing testcache
/// session is credit only, never a source.
#[test]
fn test_near_duplicate_add_needs_a_strict_source() {
    let vault = std::env::temp_dir().join(format!("hive-ace-neardup-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&vault);
    std::fs::create_dir_all(vault.join("_meta")).unwrap();
    let book = vault.join("_meta").join("playbook.md");
    std::fs::write(
        &book,
        "## pitfalls\n- [pit-00001] seen=1 helpful=0 harmful=0 :: graph cache goes stale after a rebase\n",
    )
    .unwrap();
    let ledger = vault.join("ledger.jsonl");
    crate::ledger::record_outcome(
        &ledger,
        "global",
        "exit_code=1;reward=-1",
        "s-red",
        "abc",
        "testcache",
        "",
    );
    let near_dup = |r: &str| {
        parse_delta(&format!(
            r#"{{"add":[{{"section":"pitfalls","content":"graph cache goes stale after a git rebase","failure_ref":"{r}"}}]}}"#
        ))
        .unwrap()
    };
    let before = std::fs::read(&book).unwrap();
    for r in [
        "",
        "PR#8",
        "ENOENT",
        "session:s-green",
        "session:s-red",
        "err:9f2c1d0e4a7b",
    ] {
        let err = apply_with_lock(&vault, &ledger, "global", &near_dup(r)).unwrap_err();
        assert!(
            err.contains("ADD rejected (pitfalls: \"graph cache goes stale after a git rebase\")")
                && err.contains("only a commit sha is accepted as a lesson source"),
            "{r}: {err}"
        );
        assert_eq!(
            std::fs::read(&book).unwrap(),
            before,
            "{r}: nothing was reinforced"
        );
    }
    let sha = commit_ref_in(&vault);
    apply_with_lock(&vault, &ledger, "global", &near_dup(&sha)).unwrap();
    assert_eq!(
        super::load(&vault, "global").unwrap()["pitfalls"][0].seen,
        2
    );
    let _ = std::fs::remove_dir_all(&vault);
}

/// ADR 0011 decision 7: an ADD with no (or a weak) failure_ref fails the whole delta with a message naming
/// the one accepted form, a commit sha. A failing session, even one `score-run` recorded, is refused: it is
/// credit only. A near-duplicate reinforces only with a commit sha.
#[test]
fn test_unsourced_add_is_rejected_and_nothing_is_applied() {
    let vault = std::env::temp_dir().join(format!("hive-ace-unsourced-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&vault);
    std::fs::create_dir_all(vault.join("_meta")).unwrap();
    let book = vault.join("_meta").join("playbook.md");
    std::fs::write(&book, "## pitfalls\n- [pit-00001] seen=1 helpful=0 harmful=0 :: graph cache goes stale after a rebase\n").unwrap();
    let ledger = vault.join("ledger.jsonl");
    let red = "exit_code=1;reward=-1";
    crate::ledger::record_outcome(&ledger, "global", red, "s-red", "abc", "testcache", "");
    crate::ledger::record_outcome(&ledger, "global", red, "s-hook", "abc", "hook", "");
    crate::ledger::record_outcome(&ledger, "global", red, "s-pre", "abc", "pre-commit", "");
    crate::ledger::record_outcome(&ledger, "global", red, "s-self", "abc", "manual", "");
    let delta = |r: &str, c: &str| {
        parse_delta(&format!(
            r#"{{"add":[{{"section":"commands","content":"{c}","failure_ref":"{r}"}}],"tag":[{{"id":"pit-00001","helpful":1}}]}}"#
        ))
        .unwrap()
    };
    let before = std::fs::read(&book).unwrap();
    // every non-commit ref is refused, failing sessions of any kind included (credit only, never a source);
    // also an invented sha (not in the vault repo) and all-zero and date-like digits
    for r in [
        "",
        "PR#8",
        "session:s-green",
        "session:s-red",
        "session:s-self",
        "session:s-hook",
        "session:s-pre",
        "commit:0000000",
        "20261202",
        "commit:1234567",
        "err:9f2c1d0e",
        "err:9f2c1d0e4a7b",
        "ERR:9f2c1d0e4a7b",
    ] {
        let err = apply_with_lock(
            &vault,
            &ledger,
            "global",
            &delta(r, "run hive index before search"),
        )
        .unwrap_err();
        assert!(
            err.contains("ADD rejected (commands: \"run hive index before search\")"),
            "{r}: {err}"
        );
        assert!(
            err.contains("only a commit sha is accepted") || err.contains("could not be verified"),
            "{r}: {err}"
        );
        assert!(err.contains("nothing was applied"), "{err}");
        assert_eq!(
            std::fs::read(&book).unwrap(),
            before,
            "the tag was not applied either"
        );
    }
    let err = apply_with_lock(&vault, &ledger, "global", &delta("PR#8", "x")).unwrap_err();
    assert!(err.contains("only a commit sha is accepted"), "{err}");
    assert!(err.contains("hive ledger score-run"), "{err}");
    let err =
        apply_with_lock(&vault, &ledger, "global", &delta("commit:1234567", "x")).unwrap_err();
    assert!(
        err.contains("commit 1234567 could not be verified"),
        "{err}"
    );
    let err =
        apply_with_lock(&vault, &ledger, "global", &delta("session:s-self", "x")).unwrap_err();
    assert!(err.contains("counts as credit only"), "{err}");
    // every err: ref is refused, in any case; a near-duplicate ADD is checked too
    for r in ["err:9f2c1d0e4a7b", "ERR:9f2c1d0e4a7b"] {
        let err = apply_with_lock(
            &vault,
            &ledger,
            "global",
            &delta(r, "err lesson about levers"),
        )
        .unwrap_err();
        assert!(err.contains("only a commit sha is accepted"), "{r}: {err}");
    }
    let near_duplicate = parse_delta(
        r#"{"add":[{"section":"pitfalls","content":"graph cache goes stale after a git rebase","failure_ref":"err:9f2c1d0e4a7b"}]}"#,
    )
    .unwrap();
    let err = apply_with_lock(&vault, &ledger, "global", &near_duplicate).unwrap_err();
    assert!(err.contains("only a commit sha is accepted"), "{err}");
    let sha = commit_ref_in(&vault);
    apply_with_lock(
        &vault,
        &ledger,
        "global",
        &delta(&sha, "commit lesson about vault paths"),
    )
    .unwrap();
    let s = super::load(&vault, "global").unwrap();
    assert_eq!(s["commands"].len(), 1);
    // the failing session of a testcache run is credit only: it cannot reinforce a bullet or add a lesson
    let refused = apply_with_lock(&vault, &ledger, "global", &parse_delta(
        r#"{"add":[{"section":"pitfalls","content":"graph cache goes stale after a git rebase","failure_ref":"session:s-red"}]}"#).unwrap()).unwrap_err();
    assert!(
        refused.contains("only a commit sha is accepted"),
        "{refused}"
    );
    let refused = apply_with_lock(
        &vault,
        &ledger,
        "global",
        &delta("session:s-red", "run hive index before search"),
    )
    .unwrap_err();
    assert!(
        refused.contains("only a commit sha is accepted"),
        "{refused}"
    );
    // a near-duplicate of an existing bullet reinforces it when it cites a commit sha
    apply_with_lock(&vault, &ledger, "global", &parse_delta(&format!(
        r#"{{"add":[{{"section":"pitfalls","content":"graph cache goes stale after a git rebase","failure_ref":"{sha}"}}]}}"#)).unwrap()).unwrap();
    let s = super::load(&vault, "global").unwrap();
    assert_eq!(s["commands"].len(), 1);
    assert_eq!(
        s["pitfalls"][0].seen, 2,
        "the near-duplicate reinforced it; the applied tags did not raise it past that"
    );
    let _ = std::fs::remove_dir_all(&vault);
}

/// The hive-ace skill states the source rule the code enforces: the exact refusal text, the credit-only
/// status of failing runs, and no session or err: source left in its guidance.
#[test]
fn test_skill_states_the_source_rule_the_code_enforces() {
    let skill = include_str!("../skills/hive-ace/SKILL.md");
    let refusal = format!("failure_ref \"<ref>\": {SOURCE_REFUSED}");
    assert!(skill.contains(&refusal), "the skill quotes the refusal");
    assert!(
        skill.contains("credit only"),
        "failing runs are credit only"
    );
    for stale in [
        "session:<id>` of a session the ledger shows failing",
        "err: refs are not accepted",
        "(a) or (b)",
        "ledger errors",
    ] {
        assert!(!skill.contains(stale), "stale guidance: {stale}");
    }
}

use super::*;

#[test]
fn test_secret_detection() {
    assert!(is_secret(
        "sk-ant-api03-abcdefghijklmnopqrstuvwxyz123456789"
    ));
    assert!(is_secret("ghp_123456789012345678901234567890123456"));
    assert!(!is_secret("use cargo test to run unit tests"));
}

#[test]
fn test_parse_delta_accepts_skill_format_and_rejects_unknown() {
    let skill = r#"{"operations":[{"type":"ADD","section":"pitfalls","content":"x"}],
                    "bullet_tags":[{"id":"cmd-00003","tag":"helpful"},{"id":"pit-00001","tag":"neutral"}]}"#;
    let ops = parse_delta(skill).unwrap();
    assert_eq!(ops.add.as_ref().unwrap().len(), 1);
    let tags = ops.tag.unwrap();
    assert_eq!(
        (tags.len(), tags[0].id.as_str(), tags[0].helpful),
        (1, "cmd-00003", Some(1))
    );

    let native = r#"{"add":[{"section":"commands","content":"y"}],"tag":[{"id":"a","harmful":1}]}"#;
    let ops = parse_delta(native).unwrap();
    assert_eq!(ops.add.unwrap()[0].section, "commands");
    assert_eq!(ops.tag.unwrap()[0].harmful, Some(1));
    let neg = r#"{"tag":[{"id":"a","helpful":-3,"harmful":0,"undo":true}]}"#;
    let t = &parse_delta(neg).unwrap().tag.unwrap()[0];
    assert_eq!(
        (t.helpful, t.harmful, t.undo),
        (None, None, false),
        "no decrement"
    );

    assert!(parse_delta(r#"{"adds":[]}"#).is_err());
    assert!(parse_delta(r#"{"operations":[{"type":"DELETE"}]}"#).is_err());
}

/// ADR 0011 decision 8: over the cap, the least valuable existing bullets go, by (state, score, net, age,
/// id); this apply's ADD stays; lines keep their place. Property: the same playbook built into HashMaps in
/// different insertion orders (and hash seeds) renders identical bytes.
#[test]
fn test_cap_eviction_is_value_ordered_and_order_independent() {
    let bullet = |id: String, helpful: i64| Bullet {
        content: format!("lesson {id} about topic {}", id.replace('-', " ")),
        id,
        seen: 1,
        updated: Some("2026-11-01".into()),
        explicit_updated: None,
        helpful,
        harmful: 0,
    };
    let book: Vec<(String, Vec<Bullet>)> = SECTIONS
        .iter()
        .map(|&(name, prefix)| {
            let n = if name == "strategies" { 22 } else { 20 };
            let helpful = i64::from(name == "pitfalls");
            let bs = (1..=n)
                .map(|i| bullet(format!("{prefix}-{i:05}"), helpful))
                .collect();
            (name.to_string(), bs)
        })
        .collect();
    let mut meta: crate::quorum::MetaMap = serde_json::from_str::<Vec<crate::quorum::Meta>>(
        r#"[{"id":"con-00001","state":"scout","origin_session":"s","origin_agent":"a","origin_ts":5,"failure_ref":"commit:448a90f","evidence":[]},
            {"id":"con-00002","state":"quorum","origin_session":"s","origin_agent":"a","origin_ts":5,"evidence":[]}]"#,
    )
    .unwrap()
    .into_iter()
    .map(|m| (m.id.clone(), m))
    .collect();
    for b in book.iter().flat_map(|(_, bs)| bs) {
        let mut canonical = crate::quorum::Meta::unrecorded(&b.id);
        canonical.state = "canonical".into();
        meta.entry(b.id.clone()).or_insert(canonical);
    }
    let ops = parse_delta(
        r#"{"add":[{"section":"strategies","content":"fresh rule for widget caches"}]}"#,
    )
    .unwrap();
    let run = |reverse: bool| {
        let mut s: HashMap<String, Vec<Bullet>> = HashMap::new();
        let order: Vec<&(String, Vec<Bullet>)> = if reverse {
            book.iter().rev().collect()
        } else {
            book.iter().collect()
        };
        for (k, v) in order {
            s.insert(k.clone(), v.clone());
        }
        apply_reserving(&mut s, &ops, &meta, &mut Vec::new(), &mut BTreeMap::new()).unwrap();
        (render("global", &s, "2026-12-01"), s)
    };
    let (bytes, s) = run(false);
    for i in 0..6 {
        assert_eq!(run(i % 2 == 0).0, bytes, "render depends on HashMap order");
    }
    let ids: HashSet<&str> = s.values().flatten().map(|b| b.id.as_str()).collect();
    assert_eq!(ids.len(), MAX_BULLETS);
    for gone in ["con-00001", "con-00002", "cmd-00001"] {
        assert!(
            !ids.contains(gone),
            "{gone}: scout, then quorum, then oldest canonical"
        );
    }
    assert!(ids.contains("str-00023"), "this apply's ADD stays");
    assert!(ids.contains("pit-00001"), "net +1 outranks net 0");
    assert_eq!(
        s["conventions"][0].id, "con-00003",
        "kept lines stay in place"
    );
    assert_eq!(s["strategies"].last().unwrap().id, "str-00023");
}

#[test]
fn test_apply_and_deduplication() {
    let mut sections: HashMap<String, Vec<Bullet>> = HashMap::new();
    for &(name, _) in SECTIONS {
        sections.insert(name.to_string(), Vec::new());
    }

    let ops = DeltaOps {
        add: Some(vec![AddOp {
            section: "strategies".to_string(),
            content: "Always check memory before refactoring".to_string(),
            failure_ref: None,
        }]),
        tag: None,
        remove: None,
        reason: None,
    };

    let apply = |sections: &mut HashMap<String, Vec<Bullet>>, ops| {
        let meta = crate::quorum::MetaMap::new();
        apply_reserving(sections, ops, &meta, &mut vec![], &mut Default::default()).unwrap()
    };
    apply(&mut sections, &ops);
    assert_eq!(sections["strategies"].len(), 1);
    assert_eq!(sections["strategies"][0].id, "str-00001");

    // Add near-duplicate -> reinforces existing
    let dup_ops = DeltaOps {
        add: Some(vec![AddOp {
            section: "strategies".to_string(),
            content: "Always check memory before any refactoring".to_string(),
            failure_ref: None,
        }]),
        tag: None,
        remove: None,
        reason: None,
    };
    apply(&mut sections, &dup_ops);
    assert_eq!(sections["strategies"].len(), 1);
    assert_eq!(sections["strategies"][0].seen, 2);
    assert_eq!(sections["strategies"][0].helpful, 0);
}
