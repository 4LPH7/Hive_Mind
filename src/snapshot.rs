//! Vault snapshot: commit exactly the notes one session wrote, nothing else. Paths outside the vault and
//! under `.obsidian/` or `.git/` are dropped; other staged or modified files stay as they are (`git commit
//! --only` with explicit pathspecs, never `git add -A`). Refuses while a merge, rebase, cherry-pick or revert
//! is in progress. Never passes `--no-verify`: the vault's own hooks still run.

use std::path::{Path, PathBuf};
use std::process::Output;

const IN_PROGRESS: &[&str] = &[
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "rebase-merge",
    "rebase-apply",
];

fn git(vault: &Path, args: &[&str]) -> Result<Output, String> {
    crate::programs::hidden(&mut crate::programs::command("git"))
        .args(args)
        .current_dir(vault)
        .output()
        .map_err(|e| format!("git not runnable: {e}"))
}

fn git_ok(vault: &Path, args: &[&str]) -> Result<String, String> {
    let out = git(vault, args)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        Err(format!(
            "git {}: {}",
            args.first().unwrap_or(&""),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Vault-relative posix path of `path` (absolute, or relative to the vault), or None when it is outside
/// the vault or under `.obsidian/` / `.git/`. Case-insensitive, so lowercased transcript paths still match.
pub fn vault_rel(vault: &Path, path: &Path) -> Option<String> {
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        vault.join(path)
    };
    // the real case when the file exists; a string prefix match for deleted files
    let exact = match (vault.canonicalize(), full.canonicalize()) {
        (Ok(v), Ok(f)) => f
            .strip_prefix(&v)
            .ok()
            .map(|r| r.to_string_lossy().replace('\\', "/")),
        _ => None,
    };
    let rel = exact.or_else(|| {
        let norm = |p: &Path| {
            std::path::absolute(p)
                .unwrap_or_else(|_| p.to_path_buf())
                .to_string_lossy()
                .replace('\\', "/")
        };
        let (file, root) = (norm(&full), norm(vault));
        let prefix = format!("{}/", root.trim_end_matches('/'));
        let head = file.get(..prefix.len())?;
        head.eq_ignore_ascii_case(&prefix)
            .then(|| file[prefix.len()..].to_string())
    })?;
    let blocked = rel.is_empty()
        || rel.split('/').any(|s| {
            s.is_empty()
                || s == "."
                || s == ".."
                || s.eq_ignore_ascii_case(".obsidian")
                || s.eq_ignore_ascii_case(".git")
                || s.eq_ignore_ascii_case("playbook.lock")
                || s.eq_ignore_ascii_case("_conflicts.lock")
                || s.eq_ignore_ascii_case("quarantine.lock")
        });
    (!blocked).then_some(rel)
}

/// Why nobody should commit this file unseen; None when nothing speaks against it.
fn unsafe_to_commit(path: &Path) -> Option<String> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None, // a deletion
        Err(e) => return Some(format!("cannot be read ({e})")),
    };
    let is_note = path.extension().is_some_and(|x| x == "md" || x == "jsonl");
    let text = match is_note {
        true => crate::vault_files::note_text(bytes),
        // an attachment: UTF-16 is ASCII with a zero byte after every letter
        false => Some(String::from_utf8_lossy(&bytes).replace('\0', "")),
    };
    match text {
        None => Some("not UTF-8, so it cannot be checked for secrets".into()),
        Some(text) => crate::secrets::is_secret(&text).then(|| "suspected secret".into()),
    }
}

/// Stage and commit only `paths` in the vault repo. Ok carries a one-line status, also for a no-op.
pub fn snapshot(vault: &Path, paths: &[PathBuf]) -> Result<String, String> {
    let git_dir = vault.join(git_ok(vault, &["rev-parse", "--git-dir"])?.trim());
    if let Some(m) = IN_PROGRESS.iter().find(|m| git_dir.join(m).exists()) {
        return Err(format!(
            "vault has {m} (merge/rebase in progress); snapshot refused"
        ));
    }
    let mut rels: Vec<String> = paths.iter().filter_map(|p| vault_rel(vault, p)).collect();
    rels.sort();
    rels.dedup();
    // Only single files: a directory pathspec would sweep in other sessions' changes. An ignored path
    // cannot be added; a missing one counts only when tracked (its deletion is staged).
    rels.retain(|r| {
        let ignored =
            git(vault, &["check-ignore", "-q", "--", r]).is_ok_and(|o| o.status.success());
        let p = vault.join(r);
        let present = if p.symlink_metadata().is_ok() {
            !p.is_dir()
        } else {
            git_ok(vault, &["ls-files", "--error-unmatch", "--", r]).is_ok()
        };
        present && !ignored
    });
    if rels.is_empty() {
        return Ok("snapshot: no vault paths to commit".into());
    }
    // An unattended commit gets no human look: refuse before staging anything when a file holds what the
    // shared secret search (the one lint's secret-detected uses) calls a credential, or cannot be searched.
    let refused: Vec<String> = rels
        .iter()
        .filter_map(|r| Some(format!("{r}: {}", unsafe_to_commit(&vault.join(r))?)))
        .collect();
    if !refused.is_empty() {
        return Err(format!(
            "snapshot refused; fix this, then commit by hand:\n{}",
            refused.join("\n")
        ));
    }
    let with = |head: &[&'static str], tail: &[String]| -> Vec<String> {
        head.iter()
            .map(|s| s.to_string())
            .chain(tail.iter().cloned())
            .collect()
    };
    let run =
        |args: Vec<String>| git_ok(vault, &args.iter().map(String::as_str).collect::<Vec<_>>());
    run(with(&["add", "--"], &rels))?;
    let changed: Vec<String> = run(with(
        // --no-renames: a rename would list only the new name and leave the deletion uncommitted
        &[
            "diff",
            "--cached",
            "--name-only",
            "--no-renames",
            "--relative",
            "-z",
            "--",
        ],
        &rels,
    ))?
    .split('\0')
    .filter(|s| !s.is_empty())
    .map(str::to_string)
    .collect();
    if changed.is_empty() {
        return Ok("snapshot: nothing changed".into());
    }
    let report = crate::lint::format_report(&crate::lint::lint(vault, None));
    let summary = report.lines().next().unwrap_or_default().to_string();
    let subject = format!("chore(vault): snapshot {} notes", changed.len());
    let head = [
        "commit".to_string(),
        "-q".into(),
        "-m".into(),
        subject.clone(),
        "-m".into(),
        summary,
        "--only".into(),
        "--".into(),
    ];
    run(head.into_iter().chain(changed.iter().cloned()).collect())?;
    let sha = run(with(&["rev-parse", "--short", "HEAD"], &[]))?;
    Ok(format!("snapshot: {subject} at {}", sha.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vault_rel_filters() {
        let v = std::env::temp_dir().join(format!("hive-snaprel-{}", std::process::id()));
        std::fs::create_dir_all(v.join("projects")).unwrap();
        std::fs::write(v.join("projects/a.md"), "x").unwrap();
        let upper = v.to_string_lossy().to_uppercase();
        assert_eq!(
            vault_rel(&v, &v.join("projects/a.md")).as_deref(),
            Some("projects/a.md")
        );
        assert_eq!(
            vault_rel(&v, Path::new("projects/gone.md")).as_deref(),
            Some("projects/gone.md")
        );
        if cfg!(windows) {
            let p = PathBuf::from(format!("{upper}\\PROJECTS\\GONE.md"));
            assert_eq!(vault_rel(&v, &p).as_deref(), Some("PROJECTS/GONE.md"));
        }
        assert_eq!(vault_rel(&v, &v.join(".obsidian/graph.json")), None);
        assert_eq!(vault_rel(&v, &v.join(".git/config")), None);
        assert_eq!(vault_rel(&v, Path::new("projects/a/playbook.lock")), None);
        assert_eq!(vault_rel(&v, Path::new("_meta/_conflicts.lock")), None);
        assert_eq!(vault_rel(&v, Path::new("../outside.md")), None);
        assert_eq!(vault_rel(&v, &std::env::temp_dir().join("x.md")), None);
        let _ = std::fs::remove_dir_all(&v);
    }
}
