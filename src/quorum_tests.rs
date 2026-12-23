use super::*;

/// The record of a lesson that was approved by hand: canonical without evidence.
fn approved(id: &str) -> (String, Meta) {
    let mut rec = Meta::unrecorded(id);
    rec.state = "canonical".into();
    (id.to_string(), rec)
}

/// ADR 0011 decision 6: counts start at the latest of deploy marker, origin and timestamped evidence;
/// only canonical bullets with >= 10 exposures since then drop, to quorum; new evidence promotes again.
#[test]
fn test_demote_stale_counts_from_deploy_or_last_evidence() {
    let epoch = "2026-12-01T00:00:00";
    let ev = |s: &str, ts: Option<i64>| Evidence {
        session: s.into(),
        agent: "a".into(),
        kind: "confirm".into(),
        artifact: None,
        ts,
        head: None,
    };
    let day = |d: u32| {
        chrono::NaiveDate::from_ymd_opt(2026, 12, d)
            .unwrap()
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp()
    };
    let mut meta = MetaMap::from(["str-00001", "str-00002", "str-00004"].map(approved));
    meta.get_mut("str-00002").unwrap().evidence = vec![ev("s1", None), ev("s2", Some(day(5)))];
    meta.insert("str-00003".into(), Meta::unrecorded("str-00003"));
    assert_eq!(
        stale_since(None, epoch),
        epoch,
        "legacy: from the deploy marker"
    );
    assert_eq!(
        stale_since(meta.get("str-00002"), epoch),
        "2026-12-05T00:00:00"
    );
    // exposures: str-00001 legacy shown 10x after the epoch; str-00002 10x but only 9 after its evidence
    let shown = |id: &str, since: &str| match id {
        "str-00001" => usize::from(since == epoch) * 10,
        "str-00002" => {
            if since == epoch {
                10
            } else {
                9
            }
        }
        _ => 50,
    };
    let live: Vec<String> = ["str-00003", "str-00002", "str-00001", "str-00004"]
        .map(String::from)
        .to_vec();
    let (out, demoted) = demote_stale(&meta, &live, epoch, 0, shown);
    assert_eq!(demoted, ["str-00001", "str-00004"]);
    assert_eq!(state_of(&out, "str-00001"), "quorum");
    assert_eq!(state_of(&out, "str-00002"), "canonical");
    assert_eq!(state_of(&out, "str-00003"), "scout", "only canonical drops");
    let line = serde_json::to_string(&out["str-00001"]).unwrap();
    assert_eq!(
        line,
        r#"{"id":"str-00001","state":"quorum","origin_session":"","origin_agent":"","origin_ts":0,"evidence":[]}"#
    );
    // nothing shown since the deploy marker: nothing drops
    assert!(demote_stale(&meta, &live, epoch, 0, |_, _| 0).1.is_empty());
    // floor: 3 canonical (str-00001, 2, 4), keep 2; of the stale ones the least evidenced drops first
    let (_, demoted) = demote_stale(&meta, &live, epoch, 2, shown);
    assert_eq!(
        demoted,
        ["str-00001"],
        "str-00004 ties at 0 evidence, id order"
    );
    assert!(demote_stale(&meta, &live, epoch, 3, shown).1.is_empty());
    // demoted with two sessions of evidence: one new confirm promotes it back
    let mut back = out.clone();
    back.get_mut("str-00004").unwrap().evidence = vec![ev("s1", Some(day(2)))];
    let tag = Tag {
        id: "str-00004".into(),
        session: "s9".into(),
        agent: "b".into(),
        hint: String::new(),
        ts: None,
        head: None,
    };
    let back = add_evidence(&back, &[tag], &BTreeMap::new());
    assert_eq!(state_of(&back, "str-00004"), "canonical");
    assert!(
        back["str-00004"].evidence[1].ts.is_some(),
        "new evidence is timestamped"
    );
}

#[test]
fn test_serialization_preserves_legacy_format() {
    let mut m = Meta {
        id: "pit-00001".into(),
        state: "scout".into(),
        origin_session: "s".into(),
        origin_agent: "a".into(),
        origin_ts: 0,
        failure_ref: None,
        evidence: Vec::new(),
    };
    assert_eq!(
        serde_json::to_string(&m).unwrap(),
        r#"{"id":"pit-00001","state":"scout","origin_session":"s","origin_agent":"a","origin_ts":0,"evidence":[]}"#
    );
    m.evidence.push(Evidence {
        session: "s2".into(),
        agent: "codex".into(),
        kind: "confirm".into(),
        artifact: None,
        ts: None,
        head: None,
    });
    assert!(serde_json::to_string(&m)
        .unwrap()
        .contains(r#""evidence":[{"session":"s2","agent":"codex","kind":"confirm"}]"#));
}

#[test]
fn test_conflicts_match_shared_fixture() {
    let fx: serde_json::Value =
        serde_json::from_str(include_str!("../tests/fixtures/conflicts.json")).unwrap();
    let bullets: Vec<(String, String)> = fx["bullets"]
        .as_array()
        .unwrap()
        .iter()
        .rev() // input order must not matter
        .map(|b| {
            (
                b["id"].as_str().unwrap().into(),
                b["content"].as_str().unwrap().into(),
            )
        })
        .collect();
    let got: Vec<serde_json::Value> = conflicts(&bullets)
        .into_iter()
        .map(|(a, b, s)| serde_json::json!([a, b, s]))
        .collect();
    assert_eq!(serde_json::Value::Array(got), fx["expected"]);
}

/// Green at HEAD A, green at HEAD B, then red at A: the red drops the evidence of A's credit and B's stays.
/// Both greens carry the same outcome ts (the same second), so the key is the HEAD, not the ts.
#[test]
fn test_test_pass_evidence_is_kept_per_head() {
    let meta = reconcile(
        &MetaMap::new(),
        &["pit-00001".into()],
        &[],
        "sa",
        "claude",
        0,
    );
    let green_at = |head: &str| Tag {
        id: "pit-00001".into(),
        session: "sa".into(),
        agent: "c".into(),
        hint: "test_pass".into(),
        ts: Some(100),
        head: Some(head.into()),
    };
    let no_gates = BTreeMap::new();
    let m = add_evidence(&meta, &[green_at("headA")], &no_gates);
    let m = add_evidence(&m, &[green_at("headB")], &no_gates);
    let heads_of = |m: &MetaMap| {
        m["pit-00001"]
            .evidence
            .iter()
            .map(|e| e.head.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        heads_of(&m),
        vec![Some("headA".to_string()), Some("headB".to_string())],
        "each green keeps its own entry"
    );
    let red_at_a = (
        "pit-00001".to_string(),
        "sa".to_string(),
        "test_pass".to_string(),
        "headA".to_string(),
    );
    let m = drop_evidence(&m, &[red_at_a]);
    assert_eq!(
        heads_of(&m),
        vec![Some("headB".to_string())],
        "the red at A takes only A's evidence"
    );
}

#[test]
fn test_challenger_needs_incumbent_plus_one_then_displaces() {
    let pairs = vec![(
        "pit-00001".to_string(),
        "cmd-00002".to_string(),
        vec!["a".to_string(), "b".to_string()],
    )];
    let meta = reconcile(
        &MetaMap::from([approved("pit-00001")]),
        &["cmd-00002".into()],
        &[],
        "sa",
        "claude",
        0,
    );
    let t = |s: &str, hint: &str| Tag {
        id: "cmd-00002".into(),
        session: s.into(),
        agent: "c".into(),
        hint: hint.into(),
        ts: None,
        head: None,
    };
    let g = gates(&meta, &pairs);
    assert_eq!(
        g["cmd-00002"], 2.5,
        "legacy canonical incumbent floored at 1.5, plus 1.0"
    );
    let m = add_evidence(&meta, &[t("sa", "test_pass"), t("sb", "")], &g);
    let m = displace(&meta, &m, &pairs);
    assert_eq!(
        (state_of(&m, "cmd-00002"), state_of(&m, "pit-00001")),
        ("quorum", "canonical")
    );
    let m2 = add_evidence(&m, &[t("sc", "")], &gates(&m, &pairs));
    let m2 = displace(&m, &m2, &pairs);
    assert_eq!(
        (state_of(&m2, "cmd-00002"), state_of(&m2, "pit-00001")),
        ("canonical", "quorum")
    );
    let dir = std::env::temp_dir().join(format!("hive-conflicts-{}", std::process::id()));
    let p = dir.join("_conflicts.md");
    write_report(&p, "demo", &pairs, &m2, "2026-11-25").unwrap();
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(
        text.contains("- `pit-00001` (quorum, 0) vs `cmd-00002` (canonical, 3): a, b"),
        "{text}"
    );
    let mut m2 = m2;
    m2.extend(["pit-00003", "cmd-00004"].map(approved));
    let mut mixed = pairs.clone();
    mixed.push(("pit-00003".into(), "cmd-00004".into(), vec!["x".into()]));
    write_report(&p, "demo", &mixed, &m2, "2026-11-25").unwrap();
    let report = std::fs::read_to_string(&p).unwrap();
    assert!(report.find("Check first").unwrap() < report.find("Verify the challenger").unwrap());
    write_report(&p, "demo", &[], &m2, "2026-11-25").unwrap();
    assert!(!p.exists(), "removed when no conflicts are left");
    let barrier = std::sync::Barrier::new(8);
    std::thread::scope(|threads| {
        for i in 0..8 {
            let scope = format!("project-{i}");
            let (barrier, path, pairs, meta) = (&barrier, &p, &pairs, &m2);
            threads.spawn(move || {
                barrier.wait();
                write_report(path, &scope, pairs, meta, "2026-11-25").unwrap();
            });
        }
    });
    let report = std::fs::read_to_string(&p).unwrap();
    assert_eq!(report.matches("## project-").count(), 8);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_load_refuses_damage_and_no_record_is_a_scout() {
    let dir = std::env::temp_dir().join(format!("hive-quorum-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("playbook.meta.jsonl");
    assert!(load(&p).unwrap().is_empty(), "no file: no records yet");
    let good = r#"{"id":"pit-00003","state":"quorum"}"#;
    for (bad, line) in [
        (format!("{good}\nnot json\n"), "line 2"),
        (
            format!("{{\"id\":\"pit-00002\",\"state\":\"bogus\"}}\n{good}\n"),
            "line 1",
        ),
        (format!("{good}\n{good}\n"), "has two records for pit-00003"),
    ] {
        std::fs::write(&p, &bad).unwrap();
        let err = load(&p).unwrap_err();
        assert!(
            err.contains(line) && err.contains("playbook.meta.jsonl"),
            "{err}"
        );
    }
    std::fs::write(&p, format!("{good}\n\n")).unwrap();
    let m = load(&p).unwrap();
    assert_eq!(m.keys().collect::<Vec<_>>(), vec!["pit-00003"]);
    assert_eq!(state_of(&m, "pit-00009"), "scout");
    let r = reconcile(
        &m,
        &["pit-00004".into()],
        &["pit-00003".into()],
        "s1",
        "claude",
        0,
    );
    assert_eq!(
        (state_of(&r, "pit-00004"), state_of(&r, "pit-00003")),
        ("scout", "retired")
    );
    assert_eq!(
        meta_path(Path::new("x/playbook.md")),
        Path::new("x/playbook.meta.jsonl")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// RATCHET-01: preserve failure_ref rules for existing sidecars.
#[test]
fn test_failure_ref_validation() {
    for r in [
        "a4fc6c4",
        "commit:448a90f",
        "err:9f2c1d0e",
        "session:0c76ddc1-d32c",
        "PR#8",
    ] {
        assert_eq!(valid_failure_ref(r), r);
    }
    let long = "x".repeat(121);
    for r in [
        "",
        "abc",
        "has space here",
        long.as_str(),
        "token: abcdefghijklmnop",
        "-leading",
    ] {
        assert_eq!(valid_failure_ref(r), "", "{r}");
    }
}

/// ADR 0011 decision 7: a lesson's source is a commit sha and nothing else. A failing session is credit
/// only, and an error hash sources nothing.
#[test]
fn test_strict_source_accepts_only_a_commit_sha() {
    for r in ["a4fc6c4", "commit:448a90f"] {
        assert!(strict_source(r), "{r}");
    }
    for r in [
        "",
        "PR#8",
        "commit:xyz1234",
        "a4fc6",
        "err:12ab",
        "err:9f2c1d0e",
        "err:9f2c1d0e4a7b",
        "session:s-red",
        "session:s-green",
        "session:0c76ddc1-d32c",
        "token: abcdefghijklmnop",
        "commit:0000000",
        "0000000000",
        "20261202",
        "commit:20261202",
        "err:20261202",
        "err:00000000",
    ] {
        assert!(!strict_source(r), "{r}");
    }
    assert_eq!(commit_sha("commit:448a90f"), Some("448a90f"));
    assert_eq!(commit_sha("a4fc6c4"), Some("a4fc6c4"));
    assert_eq!(commit_sha("err:9f2c1d0e"), None);
    assert_eq!(commit_sha("session:s-red"), None);
    assert_eq!(commit_sha("20261203"), None, "date-like");
    assert!(strict_source("20261399"), "not a date: a plausible sha");
}

#[test]
fn test_unsourced_scout_has_weight_zero_until_cited() {
    let ev = |s: &str, k: &str| Evidence {
        session: s.into(),
        agent: "a".into(),
        kind: k.into(),
        artifact: None,
        ts: None,
        head: None,
    };
    let added = vec!["pit-00001".to_string()];
    let meta = reconcile(&MetaMap::new(), &added, &[], "sess-a", "claude", 0);
    let mut meta = cite(&meta, &BTreeMap::new(), &added);
    let rec = meta.get_mut("pit-00001").unwrap();
    assert_eq!(rec.failure_ref.as_deref(), Some(""));
    rec.evidence = vec![ev("sess-a", "test_pass"), ev("sess-b", "test_pass")];
    assert_eq!(score(rec), 0.0);
    promote(rec, PROMOTE_SCORE);
    assert_eq!(rec.state, "scout", "an unsourced lesson never promotes");
    let refs = BTreeMap::from([("pit-00001".to_string(), "commit:448a90f".to_string())]);
    let mut cited = cite(&meta, &refs, &[]);
    let rec = cited.get_mut("pit-00001").unwrap();
    assert_eq!(rec.failure_ref.as_deref(), Some("commit:448a90f"));
    promote(rec, PROMOTE_SCORE);
    assert_eq!(rec.state, "canonical");
}

#[test]
fn test_legacy_records_keep_old_bytes_and_behaviour() {
    let legacy = r#"{"id":"pit-00001","state":"scout","origin_session":"s","origin_agent":"a","origin_ts":0,"evidence":[{"session":"s1","agent":"a","kind":"test_pass"},{"session":"s2","agent":"a","kind":"confirm"}]}"#;
    let mut m: Meta = serde_json::from_str(legacy).unwrap();
    assert_eq!(serde_json::to_string(&m).unwrap(), legacy);
    m.failure_ref = Some("a4fc6c4".into());
    assert!(serde_json::to_string(&m)
        .unwrap()
        .contains(r#""origin_ts":0,"failure_ref":"a4fc6c4","evidence""#));
    m.failure_ref = None;
    promote(&mut m, PROMOTE_SCORE);
    assert_eq!(m.state, "canonical");
}
