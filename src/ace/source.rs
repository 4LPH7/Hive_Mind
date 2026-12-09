//! Lesson sources (ADR 0013): a failure_ref must be a commit in the vault's or the project's own repo.

use super::*;

/// How long one `git cat-file` lookup of a cited commit may take.
pub(crate) const COMMIT_LOOKUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Ok when commit `sha` is in a repo a lesson may cite for `scope`: the vault's own repo, or the scope's project
/// repo (the folder under `projects` whose slug is the scope). A repo counts only when its root is that folder,
/// so a commit of a repo that merely encloses the vault does not. Git prints shas in lowercase, so an uppercase
/// sha is refused although git would resolve it. Err names the counted repos and why each one failed.
pub(crate) fn commit_found(
    vault: &Path,
    projects: &Path,
    scope: &str,
    sha: &str,
) -> Result<(), String> {
    let mut failures = Vec::new();
    if !is_lower_hex(sha) {
        failures.push("the sha is not lowercase hex".to_string());
    } else {
        for (what, repo) in citable_repos(vault, projects, scope) {
            match repo {
                Err(why) => failures.push(format!("{what}: {why}")),
                Ok(dir) => match crate::ledger::git_has_commit(&dir, sha, COMMIT_LOOKUP_TIMEOUT) {
                    Ok(true) => return Ok(()),
                    Ok(false) => {
                        failures.push(format!("{what}: no such commit in {}", dir.display()))
                    }
                    Err(e) => failures.push(format!("{what}: lookup failed: {e}")),
                },
            }
        }
    }
    Err(format!(
        "commit {sha} could not be verified: not in a repo owned by the vault or project ({}); \
         the counted repos are the vault's own repo and the scope's project repo (its folder under \
         the projects root), each a repo root; cite a commit in one of them",
        failures.join("; ")
    ))
}

pub(crate) fn is_lower_hex(sha: &str) -> bool {
    sha.bytes()
        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// The repos a lesson may cite for `scope`, each with its folder when that folder is a repo root, else why not.
pub(crate) fn citable_repos(
    vault: &Path,
    projects: &Path,
    scope: &str,
) -> Vec<(&'static str, Result<PathBuf, String>)> {
    let mut repos = vec![("vault", repo_root(vault))];
    let slug = crate::common::slugify(scope);
    if slug != "global" {
        let folder = fs::read_dir(projects).ok().and_then(|rd| {
            rd.flatten().map(|e| e.path()).find(|p| {
                p.is_dir()
                    && p.file_name()
                        .is_some_and(|n| crate::common::slugify(&n.to_string_lossy()) == slug)
            })
        });
        let project = match folder {
            Some(dir) => repo_root(&dir),
            None => Err(format!(
                "no folder for scope {scope} under {}",
                projects.display()
            )),
        };
        repos.push(("project", project));
    }
    repos
}

/// `dir` when git reports `dir` itself as the top of its repo. A folder with no repo, one inside another
/// repo, or a linked worktree (which shares another checkout's object store) is not the root of a repo of
/// its own. Git ignores inherited repo variables and is bounded by `COMMIT_LOOKUP_TIMEOUT`.
pub(crate) fn repo_root(dir: &Path) -> Result<PathBuf, String> {
    repo_root_within(dir, COMMIT_LOOKUP_TIMEOUT)
}

/// `repo_root` with an explicit bound on the git call; a timeout is an error, never a pass.
pub(crate) fn repo_root_within(
    dir: &Path,
    timeout: std::time::Duration,
) -> Result<PathBuf, String> {
    use std::io::Read;
    let not_root = || format!("{} is not the root of a git repo of its own", dir.display());
    // one call: the top-level, the per-checkout git dir and the shared one (equal unless a linked worktree)
    let Ok(mut child) = crate::ledger::git_command(dir)
        .args([
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return Err(not_root());
    };
    let status = crate::ledger::wait_bounded(&mut child, timeout, dir)?;
    let mut stdout = String::new();
    if let Some(mut s) = child.stdout.take() {
        let _ = s.read_to_string(&mut stdout);
    }
    let lines: Vec<&str> = stdout.lines().map(str::trim).collect();
    let [top, git_dir, common_dir] = lines[..] else {
        return Err(not_root());
    };
    if !status.success() || !same_folder(Path::new(top), dir) {
        return Err(not_root());
    }
    if !same_folder(Path::new(git_dir), Path::new(common_dir)) {
        return Err(format!(
            "{} is a linked worktree of another checkout, not a repo of its own",
            dir.display()
        ));
    }
    Ok(dir.to_path_buf())
}

/// Whether `a` and `b` name one folder: canonical, with no `\\?\` prefix and `/` separators, compared
/// case-insensitively on Windows (the 8.3 and long forms of one folder compare equal after canonicalization).
pub(crate) fn same_folder(a: &Path, b: &Path) -> bool {
    fn key(p: &Path) -> Option<String> {
        let canon = fs::canonicalize(p)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/");
        let trimmed = canon
            .strip_prefix("//?/")
            .unwrap_or(canon.as_str())
            .trim_end_matches('/');
        Some(if cfg!(windows) {
            trimmed.to_lowercase()
        } else {
            trimmed.to_string()
        })
    }
    matches!((key(a), key(b)), (Some(x), Some(y)) if x == y)
}
