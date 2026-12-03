//! `hive snapshot` against a throwaway git repo standing in for the vault.

use std::path::Path;
use std::process::Command;

fn git(repo: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn note(body: &str) -> String {
    format!("---\ntype: note\nproject: demo\nagent: user\nstatus: active\nupdated: 2026-12-02\n---\n{body}\n")
}

#[test]
fn test_snapshot_commits_only_given_paths() {
    let tmp = std::env::temp_dir().join(format!("hive_snapshot_cli_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let vault = tmp.join("vault");
    for d in [
        "vault/.obsidian",
        "vault/projects/demo",
        "hooks",
        "projects",
    ] {
        std::fs::create_dir_all(tmp.join(d)).unwrap();
    }
    git(&vault, &["init", "-q"]);
    for (k, v) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&vault, &["config", k, v]);
    }
    let hooks = tmp.join("hooks").to_string_lossy().replace('\\', "/");
    git(&vault, &["config", "core.hooksPath", &hooks]);
    let write = |rel: &str, body: &str| std::fs::write(vault.join(rel), note(body)).unwrap();
    for rel in ["a.md", "b.md", "staged.md", "projects/demo/gone.md"] {
        write(rel, "v1");
    }
    std::fs::write(vault.join(".obsidian/graph.json"), "{}").unwrap();
    git(&vault, &["add", "-A"]);
    git(&vault, &["commit", "-q", "-m", "init"]);

    // this session wrote a.md, c.md (new), deleted gone.md and touched .obsidian; another session
    // modified b.md and staged staged.md
    write("a.md", "v2");
    write("b.md", "v2");
    write("c.md", "new");
    write("staged.md", "v2");
    git(&vault, &["add", "staged.md"]);
    std::fs::remove_file(vault.join("projects/demo/gone.md")).unwrap();
    std::fs::write(vault.join(".obsidian/graph.json"), "{\"x\":1}").unwrap();
    // another session's new note inside a directory this session names as a path
    write("projects/demo/other.md", "theirs");

    let run = |paths: &[String]| {
        let mut args = vec!["snapshot".to_string(), "--paths".to_string()];
        args.extend(paths.iter().cloned());
        Command::new(env!("CARGO_BIN_EXE_hive"))
            .args(&args)
            .env("HIVE_VAULT", &vault)
            .env("HIVE_PROJECTS", tmp.join("projects"))
            .env("HIVE_DB", tmp.join("hive.sqlite"))
            .env("HIVE_LEDGER", tmp.join("ledger.jsonl"))
            .output()
            .unwrap()
    };
    let paths: Vec<String> = [
        vault.join("a.md").to_string_lossy().to_string(),
        "c.md".to_string(),
        vault
            .join("projects/demo/gone.md")
            .to_string_lossy()
            .to_string(),
        vault
            .join(".obsidian/graph.json")
            .to_string_lossy()
            .to_string(),
        tmp.join("outside.md").to_string_lossy().to_string(),
        // a directory is never a snapshot path: it would sweep in other.md
        "projects/demo".to_string(),
    ]
    .to_vec();
    let out = run(&paths);
    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(
        out.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        stdout.contains("chore(vault): snapshot 3 notes"),
        "{stdout}{}{}",
        git(&vault, &["show", "--name-status", "--format=", "HEAD"]),
        git(&vault, &["status", "--porcelain"])
    );

    let msg = git(&vault, &["log", "-1", "--format=%B"]);
    assert!(msg.starts_with("chore(vault): snapshot 3 notes"), "{msg}");
    assert!(msg.contains("lint: "), "{msg}");
    let mut files: Vec<String> = git(
        &vault,
        &["show", "--name-only", "--no-renames", "--format=", "HEAD"],
    )
    .lines()
    .map(str::to_string)
    .collect();
    files.sort();
    assert_eq!(files, vec!["a.md", "c.md", "projects/demo/gone.md"]);
    // the other session's work is untouched: b.md modified, staged.md still staged, .obsidian modified
    let status = git(&vault, &["status", "--porcelain"]);
    assert!(status.contains(" M b.md"), "{status}");
    assert!(status.contains("M  staged.md"), "{status}");
    assert!(status.contains(" M .obsidian/graph.json"), "{status}");
    let untracked = git(&vault, &["status", "--porcelain", "-uall"]);
    assert!(
        untracked.contains("?? projects/demo/other.md"),
        "{untracked}"
    );

    let head = git(&vault, &["rev-parse", "HEAD"]);
    let again = run(&paths);
    assert!(again.status.success());
    assert!(String::from_utf8_lossy(&again.stdout).contains("nothing changed"));
    assert_eq!(git(&vault, &["rev-parse", "HEAD"]), head);

    // a note that looks like it holds a credential is refused before anything is staged
    write("a.md", "api_key = abcdefgh12345678");
    let leaked = run(&paths);
    let err = String::from_utf8_lossy(&leaked.stderr).to_string();
    assert!(!leaked.status.success(), "{err}");
    assert!(err.contains("suspected secret in a.md"), "{err}");
    assert_eq!(git(&vault, &["rev-parse", "HEAD"]), head);
    assert!(git(&vault, &["status", "--porcelain"]).contains(" M a.md"));

    // a merge in progress refuses
    let git_dir = vault.join(".git");
    std::fs::write(git_dir.join("MERGE_HEAD"), head.trim()).unwrap();
    write("a.md", "v3");
    let refused = run(&paths);
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("refused"));
    assert_eq!(git(&vault, &["rev-parse", "HEAD"]), head);
    let _ = std::fs::remove_dir_all(&tmp);
}

/// One Stop hook both records the agent's cites (ADR 0011) and snapshots this session's vault writes
/// (HIVE_SNAPSHOT=1): the merge of phase 3 and phase 4 kept both, cites first.
#[test]
fn test_stop_hook_records_cites_and_snapshots() {
    let tmp = std::env::temp_dir().join(format!("hive_stop_both_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let vault = tmp.join("vault");
    for d in ["vault/_meta", "vault/inbox", "hooks", "projects"] {
        std::fs::create_dir_all(tmp.join(d)).unwrap();
    }
    git(&vault, &["init", "-q"]);
    for (k, v) in [
        ("user.name", "Test"),
        ("user.email", "test@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git(&vault, &["config", k, v]);
    }
    let hooks = tmp.join("hooks").to_string_lossy().replace('\\', "/");
    git(&vault, &["config", "core.hooksPath", &hooks]);
    std::fs::write(
        vault.join("_meta/playbook.md"),
        "# Playbook: global\n\n## commands\n\n- [cmd-00003] seen=5 helpful=5 harmful=0 :: Write a script file instead of python -c.\n",
    )
    .unwrap();
    git(&vault, &["add", "-A"]);
    git(&vault, &["commit", "-q", "-m", "init"]);

    let ledger = tmp.join("ledger.jsonl");
    let hook = |sub: &str, stdin: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_hive"))
            .args(["ace", sub])
            .env("HIVE_VAULT", &vault)
            .env("HIVE_PROJECTS", tmp.join("projects"))
            .env("HIVE_DB", tmp.join("hive.sqlite"))
            .env("HIVE_LEDGER", &ledger)
            .env("HIVE_ACE_STATE", tmp.join("ace-state.json"))
            .env("HIVE_SNAPSHOT", "1")
            .env_remove("HIVE_SESSION_ID")
            .env_remove("CLAUDE_CODE_SESSION_ID")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        use std::io::Write;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    };
    let start = hook(
        "hook-start",
        r#"{"session_id":"sess-both","hook_event_name":"SessionStart"}"#,
    );
    assert!(
        start.status.success(),
        "{}",
        String::from_utf8_lossy(&start.stderr)
    );
    let ledger_text = std::fs::read_to_string(&ledger).unwrap_or_default();
    assert!(
        ledger_text.contains("cmd-00003"),
        "inject row expected: {ledger_text}"
    );

    // the session wrote inbox/x.md and cited cmd-00003 in its own text
    let note = vault.join("inbox/x.md");
    std::fs::write(&note, note_body()).unwrap();
    let transcript = tmp.join("t.jsonl");
    let msg = |role: &str, items: serde_json::Value| {
        serde_json::json!({"type": role, "message": {"role": role, "content": items}}).to_string()
    };
    let lines = [
        msg(
            "assistant",
            serde_json::json!([
                {"type": "text", "text": "Used cmd-00003 for the script."},
                {"type": "tool_use", "id": "w1", "name": "Write",
                 "input": {"file_path": note.to_string_lossy()}}
            ]),
        ),
        msg(
            "user",
            serde_json::json!([{"type": "tool_result", "tool_use_id": "w1", "content": "ok"}]),
        ),
    ];
    std::fs::write(&transcript, lines.join("\n")).unwrap();
    let stdin = serde_json::json!({
        "session_id": "sess-both",
        "transcript_path": transcript.to_string_lossy(),
        "stop_hook_active": true,
        "hook_event_name": "Stop"
    })
    .to_string();
    let stop = hook("hook-stop", &stdin);
    assert!(
        stop.status.success(),
        "{}",
        String::from_utf8_lossy(&stop.stderr)
    );

    let ledger_text = std::fs::read_to_string(&ledger).unwrap();
    assert!(
        ledger_text
            .lines()
            .any(|l| l.contains("\"cite\"") && l.contains("cmd-00003")),
        "cite row expected: {ledger_text}"
    );
    let files = git(&vault, &["show", "--name-only", "--format=", "HEAD"]);
    assert!(
        files.lines().any(|f| f == "inbox/x.md"),
        "snapshot commit expected: {files}"
    );
    let _ = std::fs::remove_dir_all(&tmp);
}

fn note_body() -> String {
    note("written this session")
}
