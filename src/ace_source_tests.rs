use super::*;

/// `dir` made a git repo with one empty commit; returns the full sha of that commit. The message names the
/// folder, so two repos made in the same second still get different shas.
fn init_repo(dir: &std::path::Path) -> String {
    std::fs::create_dir_all(dir).unwrap();
    let message = format!("init {}", dir.display());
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
        message.as_str(),
    ]);
    git(&["rev-parse", "HEAD"])
}

/// An empty temp folder for one commit_found case.
fn fresh_base(case: &str) -> std::path::PathBuf {
    let base = std::env::temp_dir().join(format!("hive-ace-commit-{case}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    base
}

/// A commit counts only in the vault's own repo or the scope's project repo: a repo that merely encloses
/// the vault does not (a).
#[test]
fn test_commit_of_a_repo_enclosing_the_vault_is_refused() {
    let base = fresh_base("enclosing");
    let outer = base.join("outer");
    let sha = init_repo(&outer);
    let vault = outer.join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let projects = base.join("projects");
    std::fs::create_dir_all(&projects).unwrap();
    let err = commit_found(&vault, &projects, "global", &sha).unwrap_err();
    assert!(
        err.contains("not in a repo owned by the vault or project"),
        "{err}"
    );
    assert!(err.contains("is not the root of a git repo"), "{err}");
    let _ = std::fs::remove_dir_all(&base);
}

/// The vault's own repo counts for every scope (b).
#[test]
fn test_commit_of_the_vault_repo_is_accepted() {
    let base = fresh_base("vault");
    let vault = base.join("vault");
    let sha = init_repo(&vault);
    let projects = base.join("projects");
    std::fs::create_dir_all(&projects).unwrap();
    assert_eq!(commit_found(&vault, &projects, "global", &sha), Ok(()));
    assert_eq!(commit_found(&vault, &projects, "beta", &sha), Ok(()));
    let _ = std::fs::remove_dir_all(&base);
}

/// The project repo counts for its own scope only (c): another scope has no such repo.
#[test]
fn test_commit_of_the_scope_project_repo_is_accepted_for_that_scope_only() {
    let base = fresh_base("project");
    let vault = base.join("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let projects = base.join("projects");
    let sha = init_repo(&projects.join("alpha"));
    assert_eq!(commit_found(&vault, &projects, "alpha", &sha), Ok(()));
    let err = commit_found(&vault, &projects, "beta", &sha).unwrap_err();
    assert!(err.contains("no folder for scope beta"), "{err}");
    let _ = std::fs::remove_dir_all(&base);
}

/// A commit of a repo that is neither the vault nor the scope's project is refused for every scope (d).
#[test]
fn test_commit_of_an_unrelated_repo_is_refused() {
    let base = fresh_base("unrelated");
    let vault = base.join("vault");
    init_repo(&vault);
    let other = init_repo(&base.join("unrelated"));
    let projects = base.join("projects");
    init_repo(&projects.join("alpha"));
    for scope in ["global", "alpha", "beta"] {
        let err = commit_found(&vault, &projects, scope, &other).unwrap_err();
        assert!(err.contains("could not be verified"), "{scope}: {err}");
    }
    let _ = std::fs::remove_dir_all(&base);
}

/// A linked worktree shares its repo's object store, so it is not a repo root of its own: refused. The main
/// checkout of the same repo still counts.
#[test]
fn test_linked_worktree_is_not_a_repo_root() {
    let base = fresh_base("linked");
    let main = base.join("main");
    init_repo(&main);
    let linked = base.join("linked");
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(&main)
        .args(["worktree", "add", "-q", "--detach"])
        .arg(&linked)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    assert!(repo_root(&main).is_ok());
    let err = repo_root(&linked).unwrap_err();
    assert!(err.contains("linked worktree"), "{err}");
    let _ = std::fs::remove_dir_all(&base);
}

/// A git lookup that does not finish in time is an error that names the timeout, never a silent pass. The
/// child waits on a stdin that stays open, so it cannot finish first (a zero timeout raced a fast git on CI).
#[test]
fn test_repo_root_timeout_is_an_error() {
    let base = fresh_base("timeout");
    let dir = base.join("repo");
    init_repo(&dir);
    let mut child = crate::ledger::git_command(&dir)
        .args(["hash-object", "--stdin"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let wait = std::time::Duration::from_millis(50);
    let err = crate::ledger::wait_bounded(&mut child, wait, &dir).unwrap_err();
    assert!(err.contains("timed out"), "{err}");
    let _ = std::fs::remove_dir_all(&base);
}

/// An invented sha and an uppercase sha are refused, though git would resolve the uppercase one (e).
#[test]
fn test_invented_and_uppercase_shas_are_refused() {
    let base = fresh_base("shas");
    let vault = base.join("vault");
    let sha = init_repo(&vault);
    let upper = sha.to_uppercase();
    let projects = base.join("projects");
    std::fs::create_dir_all(&projects).unwrap();
    for bad in [
        "1234567",
        "1111111111111111111111111111111111111111",
        upper.as_str(),
    ] {
        let err = commit_found(&vault, &projects, "global", bad).unwrap_err();
        assert!(err.contains("could not be verified"), "{bad}: {err}");
    }
    assert_eq!(commit_found(&vault, &projects, "global", &sha), Ok(()));
    let _ = std::fs::remove_dir_all(&base);
}

/// A full playbook from before 2.7: its unrecorded lessons used to rank as canonical in the cap. They must not become
/// the first to go before the owner had a chance to run `hive ace approve`, not even after a tag gave them a record.
#[test]
fn test_cap_keeps_lessons_without_a_record_over_scouts() {
    let mut sections: HashMap<String, Vec<Bullet>> = SECTIONS
        .iter()
        .map(|&(name, _)| (name.to_string(), Vec::new()))
        .collect();
    let mut meta = crate::quorum::MetaMap::new();
    for i in 1..=MAX_BULLETS {
        let id = format!("pit-{i:05}");
        if i <= 2 {
            let mut scout = crate::quorum::Meta::unrecorded(&id);
            scout.origin_session = "s".into();
            meta.insert(id.clone(), scout);
        } else if i == 3 {
            meta.insert(id.clone(), crate::quorum::Meta::unrecorded(&id));
        }
        sections.entry("pitfalls".into()).or_default().push(Bullet {
            content: format!("lesson {i}"),
            id,
            seen: 1,
            updated: Some("2026-11-01".into()),
            explicit_updated: None,
            helpful: i64::from(i <= 2),
            harmful: 0,
        });
    }
    let ops = parse_delta(
        r#"{"add":[{"section":"strategies","content":"fresh rule for widget caches"},
                   {"section":"commands","content":"another thing about pumps"}]}"#,
    )
    .unwrap();
    apply_reserving(
        &mut sections,
        &ops,
        &meta,
        &mut vec![],
        &mut Default::default(),
    )
    .unwrap();
    let ids: Vec<&str> = sections["pitfalls"].iter().map(|b| b.id.as_str()).collect();
    assert_eq!(ids.len(), MAX_BULLETS - 2);
    assert_eq!(ids[0], "pit-00003", "the two recorded scouts went first");
}
