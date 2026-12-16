//! Read-only git calls for MCP tools: `git -C <dir>` with hive's scrubbed environment, fsmonitor off, stdin
//! piped from memory, stdout and stderr drained on their own threads (no pipe deadlock), killed after a timeout.

use std::io::{Read, Write};
use std::path::Path;
use std::process::Stdio;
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
    let name = args.first().copied().unwrap_or("git");
    let mut child = crate::ledger::git_command(dir)
        .args(["-c", "core.fsmonitor=false"])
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
