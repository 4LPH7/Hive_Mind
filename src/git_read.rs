//! Read-only git calls: `git -C <dir>` with hive's scrubbed environment, fsmonitor off, file names as they are, stdin
//! piped from memory, stdout and stderr drained on their own threads (no pipe deadlock), killed after a timeout.
//! `staged_files` is the one reader of a commit's content, for lint and the ratchet rules.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Stderr kept in an error message.
const MAX_ERR_CHARS: usize = 200;

fn drain<R: Read + Send + 'static>(pipe: Option<R>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut p) = pipe {
            let _ = p.read_to_end(&mut buf);
        }
        buf
    })
}

/// Stdout of `git <args>` run in `dir`, feeding `input` to stdin. Err names the git subcommand and the first
/// MAX_ERR_CHARS of stderr when git fails, cannot start or outlives `timeout`.
pub fn git_output(
    dir: &Path,
    args: &[&str],
    input: Option<Vec<u8>>,
    timeout: Duration,
) -> Result<Vec<u8>, String> {
    run(crate::ledger::git_command(dir), dir, args, input, timeout)
}

/// Longest one git call may run for `staged_files`.
const STAGED_TIMEOUT: Duration = Duration::from_secs(60);

/// The index of the commit a hook runs for, when that commit is one in the repo around `dir`. `git commit -a` and
/// `git commit <file>` do not commit from `.git/index`, and a hook in another repo names an index that is not ours.
fn hook_index(dir: &Path) -> Option<PathBuf> {
    let index = std::env::var_os("GIT_INDEX_FILE")?;
    let own = git_output(
        dir,
        &["rev-parse", "--absolute-git-dir"],
        None,
        STAGED_TIMEOUT,
    );
    let own = PathBuf::from(String::from_utf8_lossy(&own.ok()?).trim_end());
    let index = crate::ledger::repo_top(dir).ok()?.join(index); // an absolute path stays as it is
    let same = index.parent()?.canonicalize().ok()? == own.canonicalize().ok()?;
    (same && index.is_file()).then_some(index)
}

/// The regular files staged under `dir` whose path (relative to `dir`) is `wanted`, with the bytes a commit would
/// store. Deleted files and links are left out. An error when git cannot say.
pub fn staged_files(
    dir: &Path,
    wanted: impl Fn(&str) -> bool,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    crate::ledger::repo_top(dir)?; // outside a repo `git diff` answers with its manual
    let index = hook_index(dir);
    let git = |args: &[&str], input| {
        let mut cmd = crate::ledger::git_command(dir);
        cmd.envs(index.iter().map(|i| ("GIT_INDEX_FILE", i)));
        run(cmd, dir, args, input, STAGED_TIMEOUT)
    };
    let raw = git(
        &[
            "diff",
            "--cached",
            "--raw",
            "--no-abbrev",
            "--no-renames",
            "--no-ext-diff",
            "--relative",
            "-z",
        ],
        None,
    )?;
    // `:<old mode> <new mode> <old id> <new id> <status>` NUL `<path>` NUL, for each file
    let raw = String::from_utf8_lossy(&raw);
    let mut fields = raw.split('\0');
    let mut files = Vec::new();
    while let (Some(head), Some(path)) = (fields.next(), fields.next()) {
        let mut head = head.split(' ').skip(1);
        let (mode, blob) = (head.next(), head.nth(1));
        if let (Some("100644" | "100755"), Some(blob), true) = (mode, blob, wanted(path)) {
            files.push((path.to_string(), blob.to_string()));
        }
    }
    let ids: String = files.iter().map(|(_, blob)| format!("{blob}\n")).collect();
    let blobs = match ids.is_empty() {
        true => Vec::new(),
        false => batch(&git(&["cat-file", "--batch"], Some(ids.into_bytes()))?),
    };
    if blobs.len() != files.len() || blobs.iter().any(Option::is_none) {
        return Err("git cat-file: a staged file could not be read".into());
    }
    let paths = files.into_iter().map(|(path, _)| path);
    Ok(paths.zip(blobs.into_iter().flatten()).collect())
}

/// The answers of `git cat-file --batch`, in order: `<oid> <type> <size>\n<bytes>\n`, None for anything that is not a
/// blob (`<request> missing`, `<request> ambiguous`, another type).
pub fn batch(out: &[u8]) -> Vec<Option<Vec<u8>>> {
    let mut answers = Vec::new();
    let mut rest = out;
    while let Some(nl) = rest.iter().position(|&b| b == b'\n') {
        let header = String::from_utf8_lossy(&rest[..nl]).into_owned();
        rest = &rest[nl + 1..];
        let mut parts = header.rsplitn(3, ' ');
        let size = parts.next().and_then(|s| s.parse::<usize>().ok());
        let Some(size) = size.filter(|_| !header.ends_with(" missing")) else {
            answers.push(None);
            continue;
        };
        let body = &rest[..size.min(rest.len())];
        answers.push((parts.next() == Some("blob")).then(|| body.to_vec()));
        rest = &rest[(size + 1).min(rest.len())..];
    }
    answers
}

fn run(
    mut cmd: Command,
    dir: &Path,
    args: &[&str],
    input: Option<Vec<u8>>,
    timeout: Duration,
) -> Result<Vec<u8>, String> {
    let name = args.first().copied().unwrap_or("git");
    let mut child = cmd
        .args(["-c", "core.fsmonitor=false", "-c", "core.quotePath=false"])
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("git {name}: {e}"))?;
    let writer = match (input, child.stdin.take()) {
        (Some(bytes), Some(mut stdin)) => Some(std::thread::spawn(move || {
            let _ = stdin.write_all(&bytes);
        })),
        _ => None,
    };
    let out = drain(child.stdout.take());
    let err = drain(child.stderr.take());
    let status = crate::ledger::wait_bounded(&mut child, timeout, dir)?;
    if let Some(w) = writer {
        let _ = w.join();
    }
    let out = out
        .join()
        .map_err(|_| format!("git {name}: stdout reader panicked"))?;
    let err = err.join().unwrap_or_default();
    if !status.success() {
        let err: String = String::from_utf8_lossy(&err)
            .trim()
            .chars()
            .take(MAX_ERR_CHARS)
            .collect();
        return Err(format!("git {name} failed: {err}"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_git_output_feeds_stdin_and_reports_failures() {
        let dir = std::env::temp_dir();
        let t = Duration::from_secs(20);
        let out = git_output(&dir, &["hash-object", "--stdin"], Some(b"hi\n".to_vec()), t).unwrap();
        // sha1 of the blob "hi\n"
        assert_eq!(
            String::from_utf8_lossy(&out).trim(),
            "45b983be36b73c0788dc9cbcb76cbb80fc7bb057"
        );
        let err = git_output(&dir, &["no-such-subcommand"], None, t).unwrap_err();
        assert!(err.starts_with("git no-such-subcommand failed"), "{err}");
    }
}
