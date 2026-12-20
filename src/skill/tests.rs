use super::*;
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn untangle_routes_to_the_combined_workflow() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("skills");
    let skills = scan_skills(Some(&[(root, "bundled".into())]));
    for task in [
        "untangle",
        "$untangle --audit",
        "/untangle src",
        "untangle this codebase",
    ] {
        let result = match_skill(task, &skills, 0.65);
        assert!(result.is_match, "{task}");
        assert_eq!(result.skill.unwrap().name, "untangle");
    }
}

#[test]
fn test_parse_skill_md_and_matching() {
    let tmp = std::env::temp_dir().join(format!("hive_skill_test_{}", std::process::id()));
    let skill_dir = tmp.join("postgres-tools");
    fs::create_dir_all(&skill_dir).unwrap();

    let skill_file = skill_dir.join("SKILL.md");
    fs::write(
            &skill_file,
            "---\nname: postgres-tools\ndescription: Postgres query optimization, explain analyze and schema management\ntriggers:\n  - pg_stat\n  - postgres explain\n---\n# Instructions\nFollow these tips.\n",
        ).unwrap();

    let meta = parse_skill_md(&skill_file, "custom").expect("Failed to parse SKILL.md");
    assert_eq!(meta.name, "postgres-tools");
    assert!(meta.triggers.contains(&"pg_stat".to_string()));

    let skills = vec![meta];

    // Trigger match -> confidence >= 0.65
    let res1 = match_skill("we need to check pg_stat output", &skills, 0.65);
    assert!(res1.is_match);
    assert!(res1.confidence >= 0.65);
    assert_eq!(res1.skill.unwrap().name, "postgres-tools");

    // Keyword overlap match
    let res2 = match_skill("optimize postgres query execution", &skills, 0.40);
    assert!(res2.is_match);

    // Completely unrelated task -> miss
    let res3 = match_skill("how to write css animation keyframes", &skills, 0.65);
    assert!(!res3.is_match);
    assert!(res3.confidence < 0.3);

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn test_package_name_validator_table() {
    let max = "a".repeat(214);
    let over = "a".repeat(215);
    for (name, ok) in [
        ("@scope/pkg", true),
        ("pkg-1", true),
        ("a.b_c-d", true),
        (max.as_str(), true),
        ("../x", false),
        ("..\\x", false),
        ("C:\\x", false),
        ("--registry=x", false),
        ("-x", false),
        ("", false),
        (over.as_str(), false),
        (".hidden", false),
        ("_private", false),
        ("Upper", false),
        ("@scope/../x", false),
        ("a/b/c", false),
        ("pkg name", false),
        ("con", false),
        ("nul.js", false),
        ("com1", false),
        ("lpt9.x", false),
        ("@scope/aux", false),
        ("@con/pkg", true),
        ("console", true),
        ("com10", true),
    ] {
        assert_eq!(is_valid_package_name(name), ok, "{name:?}");
    }
}

#[test]
fn test_install_target_dir_is_contained() {
    let root = std::env::temp_dir().join("hive_skill_target");
    let ok = root.join("my-skill");
    assert_eq!(install_skill("pkg", Some(&ok), true).unwrap(), ok);
    for bad in [
        root.join("x").join(".."),
        root.join("a").join("..").join("b"),
        PathBuf::from("./b"),
        PathBuf::from("../b"),
        root.join("con"),
        root.join("NUL.txt"),
        root.join("Upper"),
        root.join("sp ace"),
        PathBuf::from("/"),
        PathBuf::from(""),
    ] {
        assert!(install_skill("pkg", Some(&bad), true).is_err(), "{bad:?}");
    }
}

#[test]
fn test_find_query_never_starts_with_dash() {
    for (q, want) in [
        (" - -x", Some("x")),
        ("--registry=http://evil", Some("registry=http://evil")),
        ("a-b", Some("a-b")),
        ("  postgres tuning  ", Some("postgres tuning")),
        ("---", None),
        ("  ", None),
        ("", None),
        ("- \t-", None),
    ] {
        assert_eq!(find_query(q), want, "{q:?}");
    }
    assert!(find_remote_skills("---").is_empty());
}

#[test]
fn test_remote_candidates_are_sanitized() {
    let long = "é".repeat(500);
    let stdout = serde_json::json!({"skills": [
        {"name": "good-pkg", "stars": 3,
         "description": "\u{1b}[31mred\u{1b}[0m bell\u{7} line\r\nnext \u{9b}2Jgone",
         "author": "\u{1b}]0;title\u{7}bob\u{1b}c",
         "url": "\u{1b}]8;;http://evil\u{1b}\\link"},
        {"name": "long-pkg", "description": long},
        {"name": "--registry=x", "description": "dropped"},
        {"description": "no name"}
    ]})
    .to_string();
    let c = parse_candidates(&stdout);
    assert_eq!(c.len(), 2, "{c:?}");
    assert_eq!(c[0].package_name, "good-pkg");
    assert_eq!(c[0].stars, 3);
    assert_eq!(c[0].description, "red bell linenext gone");
    assert_eq!(c[0].author, "bob");
    assert_eq!(c[0].source_url, "link");
    assert_eq!(c[1].description.chars().count(), MAX_REMOTE_TEXT_CHARS);
    assert!(parse_candidates("not json").is_empty());
    assert_eq!(parse_candidates(r#"[{"name": "a"}]"#).len(), 1);
}

#[test]
fn test_clean_remote_text_drops_bidi_and_zero_width() {
    let s = "safe\u{202E}txt.exe\u{2066}x\u{200B}y\u{061C}z";
    assert_eq!(clean_remote_text(s, 100), "safetxt.exexyz");
}

#[test]
fn test_install_rejects_bad_name_before_anything() {
    for bad in ["../evil", "--registry=http://x", "C:\\x", ""] {
        let err = install_skill(bad, None, true).unwrap_err();
        assert!(err.contains("invalid package name"), "{bad:?}: {err}");
    }
    let dest = install_skill("@scope/pkg", None, true).unwrap();
    assert!(
        dest.ends_with(Path::new(".agent/skills/scope-pkg")),
        "{dest:?}"
    );
}

/// A fake `npx` in `dir` running `win` (cmd) or `sh` (POSIX sh); its path.
fn fake_npx(dir: &Path, win: &str, sh: &str) -> PathBuf {
    fs::create_dir_all(dir).unwrap();
    if cfg!(windows) {
        let p = dir.join("npx.cmd");
        fs::write(&p, format!("@echo off\r\n{win}\r\n")).unwrap();
        p
    } else {
        let p = dir.join("npx");
        fs::write(&p, format!("#!/bin/sh\n{sh}\n")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
        }
        p
    }
}

/// F7 (review 2026-12-09): output larger than a pipe buffer is read while npx runs, so the child never blocks
/// on a full pipe and the query does not run into its timeout (200 KB used to come back empty after 8 s).
#[test]
fn test_find_drains_output_larger_than_a_pipe() {
    let tmp = std::env::temp_dir().join(format!("hive_skill_drain_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let payload = tmp.join("find.json");
    let pad = "x".repeat(200_000);
    fs::write(
        &payload,
        format!(r#"[{{"name": "pkg-0", "description": "{pad}", "stars": 1}}]"#),
    )
    .unwrap();
    let npx = fake_npx(
        &tmp.join("bin"),
        &format!("type \"{}\"", payload.display()),
        &format!("cat '{}'", payload.display()),
    );
    let t0 = std::time::Instant::now();
    let found = find_remote_skills_with_npx("zebra check", Some(npx));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(t0.elapsed() < std::time::Duration::from_secs(5));
    let _ = fs::remove_dir_all(&tmp);
}

/// F3: skills@1.10.1 ignores unknown options such as `--dest`, so `add` can exit 0 having written nothing into
/// hive's staging folder (and installed elsewhere, unaudited). With no SKILL.md to audit, install fails closed.
#[test]
fn test_install_fails_closed_when_add_writes_no_skill() {
    let tmp = std::env::temp_dir().join(format!("hive_skill_closed_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let npx = fake_npx(&tmp.join("bin"), "exit /b 0", "exit 0");
    let dest = tmp.join("skills").join("pkg-0");
    let err = install_skill_with_npx("pkg-0", Some(&dest), false, Some(npx)).unwrap_err();
    assert!(err.contains("no SKILL.md"), "{err}");
    assert!(!dest.exists(), "{dest:?}");
    let _ = fs::remove_dir_all(&tmp);
}
