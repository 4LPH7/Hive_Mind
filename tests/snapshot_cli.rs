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
