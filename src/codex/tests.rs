use super::*;
use rusqlite::Connection;
use std::path::PathBuf;

const REC: &str = r#"{"goal": "add codex write", "outcome": "done: tests pass",
        "files": ["src/codex.rs"], "dead_ends": ["serde_yaml frontmatter: dropped, hand-rendered is simpler"],
        "invariants": ["eval Recall@5 >= 0.97"], "open_threads": []}"#;

#[test]
fn test_writes_immutable_hashed_note_and_dead_end_traces() {
    let tmp = std::env::temp_dir().join(format!("hive-codex-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let conn = Connection::open_in_memory().unwrap();
    let rec = parse(REC).unwrap();
    let p = write(&tmp, &conn, "demo", &rec, "claude", "s1", "2026-11-25", 0).unwrap();
    assert_eq!(p.parent().unwrap(), tmp.join("codices").join("demo"));
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(text.lines().count() <= MAX_LINES);
    let (head, body) = text.split_once("\n---\n").unwrap();
    let sha = head
        .lines()
        .find_map(|l| l.strip_prefix("content_sha256: "))
        .unwrap();
    assert_eq!(sha, crate::common::sha256(body.as_bytes()));
    assert!(head.contains("type: codex") && body.contains("- none"));
    let traces = crate::trace::active(&conn, "demo", 0).unwrap();
    assert_eq!(
        (traces[0].0.kind.as_str(), traces[0].0.target.as_str()),
        ("DEAD_END", "src/codex.rs")
    );
    assert!(write(&tmp, &conn, "demo", &rec, "claude", "s1", "2026-11-25", 0).is_err());
    let _ = std::fs::remove_dir_all(&tmp);
}

/// When the dead ends could not be stored (a busy database), the note stayed behind: every retry then failed with
/// "already exists" and the warnings were lost.
#[test]
fn test_failed_write_can_be_retried() {
    let tmp = std::env::temp_dir().join(format!("hive-codex-retry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let conn = Connection::open_in_memory().unwrap();
    crate::trace::ensure_table(&conn).unwrap();
    let rec = parse(REC).unwrap();
    let go = || write(&tmp, &conn, "demo", &rec, "claude", "s1", "2026-11-25", 0);
    conn.execute_batch("PRAGMA query_only=ON").unwrap(); // every write fails, as on a locked database
    assert!(go().is_err());
    conn.execute_batch("PRAGMA query_only=OFF").unwrap();
    assert!(go().unwrap().is_file());
    assert_eq!(crate::trace::active(&conn, "demo", 0).unwrap().len(), 1);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_rejects_bad_records() {
    for bad in [
        r#"{"goal": "", "outcome": "o", "files": [], "dead_ends": [], "invariants": [], "open_threads": []}"#,
        r#"{"goal": "g", "outcome": "o", "files": [], "dead_ends": [], "invariants": [], "open_threads": [], "extra": 1}"#,
        r#"{"goal": "g", "outcome": "o", "dead_ends": [], "invariants": [], "open_threads": []}"#,
        r#"{"goal": "g", "outcome": "o", "files": "src/a.rs", "dead_ends": [], "invariants": [], "open_threads": []}"#,
        r#"{"goal": "g", "outcome": "two\nlines", "files": [], "dead_ends": [], "invariants": [], "open_threads": []}"#,
    ] {
        assert!(parse(bad).is_err(), "{bad}");
    }
    let conn = Connection::open_in_memory().unwrap();
    let tmp = std::env::temp_dir().join(format!("hive-codex-bad-{}", std::process::id()));
    let mut rec = parse(REC).unwrap();
    assert!(write(&tmp, &conn, "../x", &rec, "claude", "s", "2026-11-25", 0).is_err());
    rec.open_threads = vec!["x".to_string(); 40];
    assert!(write(&tmp, &conn, "demo", &rec, "claude", "s", "2026-11-25", 0).is_err());
    assert!(!tmp.join("codices").exists());
}

#[test]
fn test_refuses_an_agent_that_lint_rejects() {
    // the note's `agent:` must pass hive lint; "unknown" used to be written and then flagged as an ERROR
    let conn = Connection::open_in_memory().unwrap();
    let tmp = std::env::temp_dir().join(format!("hive-codex-agent-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let rec = parse(REC).unwrap();
    for bad in ["unknown", "Claude Code", ""] {
        let err = write(&tmp, &conn, "demo", &rec, bad, "s", "2026-11-25", 0).unwrap_err();
        assert!(err.contains("HIVE_AGENT"), "{err}");
    }
    assert!(!tmp.join("codices").exists());
    assert!(crate::trace::active(&conn, "demo", 0).unwrap().is_empty());
}

/// A codex written before the agent guard may carry `agent: unknown`. Its provenance hash covers `agent`, so
/// nobody can fix the value without tampering: lint reports INFO, never an ERROR no one can clear. Editing the
/// agent is still `codex-tampered`, and the same value on an ordinary note is still `bad-value`.
#[test]
fn test_lint_tolerates_unknown_agent_only_on_untampered_codices() {
    let vault = std::env::temp_dir().join(format!("hive-codex-legacy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&vault);
    let dir = vault.join("codices").join("demo");
    std::fs::create_dir_all(&dir).unwrap();
    let rec = parse(REC).unwrap();
    let (_, text) = render("demo", &rec, "unknown", "s1", "2026-12-09");
    let note = dir.join("2026-12-09-legacy.md");
    std::fs::write(&note, &text).unwrap();
    std::fs::write(
        vault.join("plain.md"),
        "---\ntype: note\nproject: demo\nagent: unknown\nstatus: active\nupdated: 2026-12-09\nsource: test\n---\n# Plain\n",
    )
    .unwrap();
    let codes = |path: &str| -> Vec<(String, String)> {
        crate::lint::lint(&vault, None)
            .into_iter()
            .filter(|f| f.path == path)
            .map(|f| (f.severity, f.code))
            .collect()
    };
    let legacy = codes("codices/demo/2026-12-09-legacy.md");
    assert!(legacy.iter().all(|(sev, _)| sev != "ERROR"), "{legacy:?}");
    assert!(legacy.contains(&("INFO".into(), "codex-agent-unknown".into())));
    assert!(codes("plain.md").contains(&("ERROR".into(), "bad-value".into())));

    std::fs::write(&note, text.replace("agent: unknown", "agent: claude")).unwrap();
    assert!(codes("codices/demo/2026-12-09-legacy.md")
        .contains(&("ERROR".into(), "codex-tampered".into())));
    let _ = std::fs::remove_dir_all(&vault);
}

#[test]
fn test_context_section_filters_by_file_overlap() {
    let tmp = std::env::temp_dir().join(format!("hive-codex-ctx-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let conn = Connection::open_in_memory().unwrap();
    let mut a = parse(REC).unwrap();
    a.open_threads = vec!["wire CLI".into()];
    write(&tmp, &conn, "demo", &a, "claude", "s1", "2026-11-25", 0).unwrap();
    let mut b = parse(REC).unwrap();
    b.files = vec!["ui/app.ts".into()];
    b.dead_ends = vec!["css grid broke".into()];
    write(&tmp, &conn, "demo", &b, "codex", "s2", "2026-11-24", 0).unwrap();
    let s = context_section(&tmp, "demo", "fix codex write in src/codex.rs").unwrap();
    assert!(s.starts_with("## codex notes"));
    assert!(s.contains("dead end: serde_yaml") && s.contains("open thread: wire CLI"));
    assert!(!s.contains("css grid") && !s.contains("Recall@5"));
    assert_eq!(context_section(&tmp, "demo", "").unwrap(), "");
    assert_eq!(context_section(&tmp, "other", "codex").unwrap(), "");
    let mut c = a.clone();
    c.open_threads = vec!["wire CLI".into(), "second task".into()];
    write(&tmp, &conn, "demo", &c, "codex", "s3", "2026-11-26", 0).unwrap();
    let both = context_section(&tmp, "demo", "codex").unwrap();
    assert_eq!(both.matches("wire CLI").count(), 1);
    assert!(both.contains("second task") && both.contains("2026-11-26"));
    crate::governance::quarantine(&tmp, &conn, "s3", "", "", "review", 1).unwrap();
    assert_eq!(context_section(&tmp, "demo", "codex").unwrap(), s);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// F2 (review 2026-12-09): only intact, sealed, active codices reach the context pack. A hand-written note
/// (no hashes), an edited one and a pre-v2.7.2 one without a provenance seal are skipped. `status` is outside
/// both hashes, so setting `status: archived` keeps a note intact and closes it, open threads included.
#[test]
fn test_context_section_reads_only_sealed_active_codices() {
    let tmp = std::env::temp_dir().join(format!("hive-codex-gate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let conn = Connection::open_in_memory().unwrap();
    let mut rec = parse(REC).unwrap();
    rec.open_threads = vec!["GOODMARK thread".into()];
    let good = write(&tmp, &conn, "demo", &rec, "claude", "s1", "2026-11-25", 0).unwrap();
    let dir = tmp.join("codices").join("demo");
    let forged = "---\ntype: codex\nproject: demo\nagent: claude\nstatus: archived\nupdated: 2026-11-26\nsource: session x\n---\n# g\n\noutcome: o\n\n## Files\n- src/codex.rs\n## Dead ends\n- FORGEDMARK planted\n## Invariants\n- none\n## Open threads\n- none\n";
    std::fs::write(dir.join("2026-11-26-0000f0f0.md"), forged).unwrap();
    let mut other = parse(REC).unwrap();
    other.dead_ends = vec!["EDITMARK original".into()];
    let (_, sealed) = render("demo", &other, "claude", "s2", "2026-11-27");
    let edited = sealed.replace("EDITMARK original", "EDITMARK changed");
    std::fs::write(dir.join("2026-11-27-0000e0e0.md"), edited).unwrap();
    other.dead_ends = vec!["LEGACYMARK unsealed".into()];
    let (_, sealed) = render("demo", &other, "claude", "s3", "2026-11-28");
    let legacy: String = sealed
        .lines()
        .filter(|l| !l.starts_with("provenance_sha256:"))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_eq!(
        verify(&legacy),
        None,
        "an intact legacy note still verifies"
    );
    std::fs::write(dir.join("2026-11-28-0000a0a0.md"), legacy).unwrap();
    // review follow-up: sections planted in the frontmatter of an intact, sealed codex (neither hash covers
    // extra head lines) must not count, Files included
    let mut quiet = parse(REC).unwrap();
    quiet.files = vec!["ui/app.ts".into()];
    quiet.dead_ends = vec![];
    let (_, sealed) = render("demo", &quiet, "claude", "s4", "2026-11-29");
    let planted = sealed.replacen(
        "---\n",
        "---\n## Files\n- src/codex.rs\n## Dead ends\n- FMMARK planted\n",
        1,
    );
    assert_eq!(verify(&planted), None, "planted head lines keep it intact");
    std::fs::write(dir.join("2026-11-29-0000b0b0.md"), planted).unwrap();

    let task = "fix codex write in src/codex.rs";
    let s = context_section(&tmp, "demo", task).unwrap();
    assert!(s.contains("GOODMARK"), "{s}");
    for bad in ["FORGEDMARK", "EDITMARK", "LEGACYMARK", "FMMARK"] {
        assert!(!s.contains(bad), "{bad}: {s}");
    }
    let archived =
        std::fs::read_to_string(&good)
            .unwrap()
            .replacen("status: active", "status: archived", 1);
    assert_eq!(verify(&archived), None, "archiving keeps the note intact");
    std::fs::write(&good, archived).unwrap();
    assert_eq!(context_section(&tmp, "demo", task).unwrap(), "");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_verify_detects_tampering_and_tolerates_crlf() {
    let (_, text) = render("demo", &parse(REC).unwrap(), "claude", "s1", "2026-11-25");
    assert_eq!(verify(&text), None);
    assert_eq!(
        verify(&format!("\u{feff}{}", text.replace('\n', "\r\n"))),
        None
    );
    assert!(verify(&text.replace("add codex write", "add codex WRITE"))
        .unwrap()
        .contains("mismatch"));
    let no_hash: String = text
        .lines()
        .filter(|l| !l.contains("sha256"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(verify(&no_hash).unwrap().contains("missing"));
}

#[test]
fn test_render_matches_legacy_format() {
    // stable digest of the legacy rendering for the same record
    let (sha, _) = render("demo", &parse(REC).unwrap(), "claude", "s1", "2026-11-25");
    assert_eq!(
        sha,
        "63434b9d59599cbe13045ad781f48a3a4c85f9299c6d7affe1f110a7595c8595"
    );
}

fn hand() -> String {
    let a = "a".repeat(64);
    format!(
        r#"{{"goal": "add codex write", "outcome": "done: tests pass",
        "files": ["src/codex.rs"], "dead_ends": ["serde_yaml frontmatter: dropped, hand-rendered is simpler"],
        "invariants": ["eval Recall@5 >= 0.97"], "open_threads": [], "status": "PARTIAL", "role": "implementer",
        "completed_plan_items": ["HAND-01 schema"], "artifact_paths": ["src/codex.rs", "artifact:{a}"]}}"#
    )
}

fn tmp_vault(tag: &str) -> PathBuf {
    let tmp = std::env::temp_dir().join(format!("hive-hand-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    tmp
}

/// v2.7.2: full note text, including provenance_sha256, preserves serialized output byte for byte.
#[test]
fn test_full_text_matches_legacy_format() {
    for (json, want) in [
        (
            REC.to_string(),
            "ceaa9843f2051f922a55b181cb89e451a65b8e9b454758947781db2b76c7e9ff",
        ),
        (
            hand(),
            "1b92698a996bc13601291cdf5d3be0fc05bcb569f1a9272ec52973a2a9cdb240",
        ),
    ] {
        let rec = parse(&json).or_else(|_| parse_handoff(&json)).unwrap();
        let (_, text) = render("demo", &rec, "claude", "s1", "2026-11-25");
        assert_eq!(crate::common::sha256(text.as_bytes()), want);
    }
}

#[test]
fn test_edited_frontmatter_is_detected_and_legacy_notes_still_verify() {
    let (_, text) = render("demo", &parse(REC).unwrap(), "claude", "s1", "2026-11-25");
    assert_eq!(verify(&text), None);
    for (old, new) in [
        ("source: session s1", "source: session s2"),
        ("agent: claude", "agent: codex"),
        ("updated: 2026-11-25", "updated: 2026-11-26"),
        ("project: demo", "project: other"),
    ] {
        assert!(verify(&text.replace(old, new))
            .unwrap()
            .contains("provenance_sha256 mismatch"));
    }
    let legacy: String = text
        .lines()
        .filter(|l| !l.starts_with("provenance_sha256"))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_eq!(verify(&legacy), None);
    assert!(!has_provenance(&legacy) && has_provenance(&text));
}

#[test]
fn test_handoff_view_refuses_edited_and_unsealed_handoffs() {
    let tmp = tmp_vault("prov");
    let conn = Connection::open_in_memory().unwrap();
    let rec = parse_handoff(&hand()).unwrap();
    let p = write(
        &tmp,
        &conn,
        "demo",
        &rec,
        "claude",
        "bad-s",
        "2026-11-25",
        0,
    )
    .unwrap();
    let id = p.file_stem().unwrap().to_string_lossy().to_string();
    let text = std::fs::read_to_string(&p).unwrap();
    assert!(handoff_view(&tmp, "demo", &id, 1500)
        .unwrap()
        .ends_with(&format!(
            "full envelope: {}",
            std::path::absolute(&p).unwrap().display()
        )));
    std::fs::write(
        &p,
        text.replace("source: session bad-s", "source: session good-s"),
    )
    .unwrap();
    assert!(handoff_view(&tmp, "demo", &id, 1500)
        .unwrap_err()
        .contains("integrity check failed"));
    let unsealed: String = text
        .lines()
        .filter(|l| !l.starts_with("provenance_sha256"))
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(&p, unsealed).unwrap();
    assert!(handoff_view(&tmp, "demo", &id, 1500)
        .unwrap_err()
        .contains("no provenance_sha256"));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_handoff_render_matches_legacy_format() {
    let (sha, text) = render(
        "demo",
        &parse_handoff(&hand()).unwrap(),
        "claude",
        "s1",
        "2026-11-25",
    );
    assert!(
        text.contains("outcome: done: tests pass\nhandoff: PARTIAL role=implementer\n\n## Files")
    );
    assert_eq!(
        sha,
        "9703668e55553a20cbeaabf8db7850c6068621e928205c2aad098e39488eb6a9"
    );
}

#[test]
fn test_rejects_bad_handoffs() {
    let h = hand();
    let paths = [
        "../etc/passwd",
        "src/../../x",
        "/etc/passwd",
        "\\\\server\\share",
        "C:/Windows/x",
        "a|b.rs",
        "a<b",
        "tab\there",
        "artifact:xyz",
        "~/.ssh/id_rsa",
        "$HOME/.ssh/id_rsa",
        "%USERPROFILE%/.ssh/id_rsa",
        "src/a\u{202e}b.rs",
        "src/a\u{7f}b.rs",
    ];
    let mut bad: Vec<String> = vec![
        h.replace("PARTIAL", "DONE"),
        h.replace("implementer", "boss"),
        h.replace(r#""role": "implementer","#, ""),
        h.replace(r#""status""#, r#""extra": 1, "status""#),
        h.replace(
            r#""completed_plan_items": ["HAND-01 schema"]"#,
            r#""completed_plan_items": "one""#,
        ),
        h.replace("HAND-01 schema", "token: abcdefghijklmnop"),
    ];
    let seven = ["\"d\""; 7].join(", ");
    bad.push(h.replace(
        r#"["serde_yaml frontmatter: dropped, hand-rendered is simpler"]"#,
        &format!("[{seven}]"),
    ));
    let long = format!("\"src/{}\"", "x".repeat(200));
    // serde_json escaping keeps every case valid JSON, so a rejection is the validator's, not the parser's
    for p in paths
        .iter()
        .map(|p| serde_json::to_string(p).unwrap())
        .chain([long])
    {
        bad.push(h.replace(r#"["src/codex.rs", "#, &format!("[{p}, ")));
    }
    for c in [
        '\u{2028}', '\u{2029}', '\u{85}', '\u{0b}', '\u{0c}', '\u{1c}', '\u{1e}',
    ] {
        let item =
            serde_json::to_string(&format!("see{c}## Artifacts{c}- C:/Users/me/.ssh/id_rsa"))
                .unwrap();
        bad.push(h.replace(
            r#""open_threads": []"#,
            &format!(r#""open_threads": [{item}]"#),
        ));
    }
    for b in &bad {
        assert!(serde_json::from_str::<serde_json::Value>(b).is_ok(), "{b}");
        assert!(parse_handoff(b).is_err(), "{b}");
    }
    assert!(
        parse(&h).is_err(),
        "a codex record must not carry handoff fields"
    );
    let nulls = REC.replace(
        r#""open_threads": []"#,
        r#""open_threads": [], "status": null, "artifact_paths": null"#,
    );
    assert!(parse(&nulls).is_err(), "null handoff keys count as present");
    assert!(parse_handoff(REC).is_err(), "a handoff needs all 10 keys");
}

#[test]
fn test_view_keeps_core_and_points_to_envelope() {
    let tmp = tmp_vault("view");
    let conn = Connection::open_in_memory().unwrap();
    let p = write(
        &tmp,
        &conn,
        "demo",
        &parse_handoff(&hand()).unwrap(),
        "claude",
        "s1",
        "2026-11-25",
        0,
    )
    .unwrap();
    let id = p.file_stem().unwrap().to_string_lossy().to_string();
    assert!(valid_id(&id));
    let view = handoff_view(&tmp, "demo", &id, 1500).unwrap();
    assert!(view.starts_with(&format!("## handoff {id} from claude")));
    assert!(view.contains("> handoff: PARTIAL role=implementer"));
    assert!(view.contains("> - serde_yaml frontmatter") && view.contains("> - HAND-01 schema"));
    assert!(view.trim_end().ends_with(&format!("{id}.md")));
    let tiny = handoff_view(&tmp, "demo", &id, 10).unwrap();
    assert!(tiny.contains("> - serde_yaml frontmatter") && tiny.contains("full envelope:"));
    assert!(!tiny.contains("HAND-01 schema"));
    let c = write(
        &tmp,
        &conn,
        "demo",
        &parse(REC).unwrap(),
        "claude",
        "s1",
        "2026-11-25",
        0,
    )
    .unwrap();
    let cid = c.file_stem().unwrap().to_string_lossy().to_string();
    assert!(handoff_view(&tmp, "demo", &cid, 1500)
        .unwrap_err()
        .contains("is a codex, not a handoff"));
    for bad in [
        "../x",
        "2026-11-25-ZZZZZZZZ",
        "",
        "2026-11-25-0000000",
        "2026-11-25-0000000a\n",
        "２０２６-11-25-0000000a",
    ] {
        assert!(handoff_view(&tmp, "demo", bad, 1500)
            .unwrap_err()
            .contains("bad id"));
    }
    assert!(handoff_view(&tmp, "demo", "2026-11-25-00000000", 1500)
        .unwrap_err()
        .contains("not found"));
    let text = std::fs::read_to_string(&p).unwrap();
    std::fs::write(&p, text.replace("tests pass", "tests fail")).unwrap();
    assert!(handoff_view(&tmp, "demo", &id, 1500)
        .unwrap_err()
        .contains("integrity check failed"));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_quarantined_writer_is_refused() {
    let tmp = tmp_vault("quar");
    let conn = Connection::open_in_memory().unwrap();
    let p = write(
        &tmp,
        &conn,
        "demo",
        &parse_handoff(&hand()).unwrap(),
        "claude",
        "bad-s",
        "2026-11-25",
        0,
    )
    .unwrap();
    let id = p.file_stem().unwrap().to_string_lossy().to_string();
    std::fs::create_dir_all(tmp.join("_meta")).unwrap();
    std::fs::write(
        tmp.join("_meta").join("quarantine.jsonl"),
        "{\"id\":\"q1\",\"session\":\"bad-s\",\"agent\":\"\",\"since\":0,\"reason\":\"t\"}\n",
    )
    .unwrap();
    assert!(
        !crate::policy::load_rules(&tmp).unwrap().is_empty(),
        "fixture rule must load"
    );
    assert!(handoff_view(&tmp, "demo", &id, 1500)
        .unwrap_err()
        .contains("quarantined"));
    let _ = std::fs::remove_dir_all(&tmp);
}

/// Phase 7 addendum gate: a worst-case handoff fits 1,500 est tokens and keeps every dead end and path.
#[test]
fn test_worst_case_fits_and_keeps_core() {
    let long = |tag: &str, i: usize| -> String {
        let s = format!(
            "{tag} {i} {}",
            "tokenizer static link fails when vendored ".repeat(10)
        );
        s.chars()
            .take(300)
            .collect::<String>()
            .trim_end()
            .to_string()
    };
    let many = |tag: &str, n: usize| (0..n).map(|i| long(tag, i)).collect::<Vec<_>>();
    let paths: Vec<String> = (0..6)
        .map(|i| {
            let s = format!("src/p{i}/{}", "deep/".repeat(40));
            format!("{}f{i}.rs", &s[..194])
        })
        .collect();
    let rec = Record {
        goal: long("goal", 0),
        outcome: long("partial:", 0),
        files: (0..12).map(|i| format!("src/mod{i}/file{i}.rs")).collect(),
        dead_ends: many("dead end", 6),
        invariants: many("invariant", 10),
        open_threads: many("thread", 12),
        status: Some("PARTIAL".into()),
        role: Some("implementer".into()),
        completed_plan_items: Some(many("done", 10)),
        artifact_paths: Some(paths.clone()),
    };
    let json = serde_json::json!({"goal": rec.goal, "outcome": rec.outcome, "files": rec.files,
            "dead_ends": rec.dead_ends, "invariants": rec.invariants, "open_threads": rec.open_threads,
            "status": "PARTIAL", "role": "implementer", "completed_plan_items": rec.completed_plan_items,
            "artifact_paths": paths});
    let rec = parse_handoff(&json.to_string()).unwrap();
    let tmp = tmp_vault("gate");
    let conn = Connection::open_in_memory().unwrap();
    let p = write(&tmp, &conn, "demo", &rec, "claude", "s1", "2026-11-25", 0).unwrap();
    assert!(std::fs::read_to_string(&p).unwrap().lines().count() <= HANDOFF_MAX_LINES);
    let id = p.file_stem().unwrap().to_string_lossy().to_string();
    let view = handoff_view(&tmp, "demo", &id, 1500).unwrap();
    assert!(
        crate::common::est_tokens(&view) <= 1500,
        "{}",
        crate::common::est_tokens(&view)
    );
    for item in rec.dead_ends.iter().chain(&paths) {
        assert!(view.contains(item.as_str()), "{item}");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}
