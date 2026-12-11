use super::audit::is_trojan_char;
use super::install::is_valid_package_name;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::LazyLock;

/// ANSI/VT escape sequences: OSC (ESC ] ... BEL or ST), CSI (ESC [ or C1 0x9b), and other ESC forms
/// (ESC, optional intermediates 0x20-0x2f, final 0x30-0x7e). Alternation is leftmost-first.
pub(super) static ANSI_ESCAPE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)?|(?:\x1b\[|\x{9b})[0-?]*[ -/]*[@-~]|\x1b[ -/]*[0-~]",
    )
    .unwrap()
});
/// Max chars kept of each remote candidate text field (description, author, url).
pub(super) const MAX_REMOTE_TEXT_CHARS: usize = 200;
/// The registry CLI, pinned: `npx --yes skills` would fetch and run whatever version is latest (F3).
pub const SKILLS_PKG: &str = "skills@1.10.1";
/// The public npm registry SKILLS_PKG is fetched from.
pub const NPM_REGISTRY: &str = "https://registry.npmjs.org/";

/// `npx` run from the temp folder with stdin closed and the registry set by `npm_config_registry`, which
/// outranks every .npmrc: a cloned repo's .npmrc cannot serve another `skills@1.10.1`, and a prompt reads
/// EOF instead of hive's stdin.
pub(super) fn npx_command(npx: &std::path::Path) -> std::process::Command {
    let mut cmd = std::process::Command::new(npx);
    cmd.current_dir(std::env::temp_dir())
        .env("npm_config_registry", NPM_REGISTRY)
        .stdin(std::process::Stdio::null());
    cmd
}

/// A finished child's exit status and captured output.
pub(super) struct Run {
    pub status: std::process::ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

/// Read `pipe` to its end on a thread; the bytes arrive on the returned channel.
fn drain<R: std::io::Read + Send + 'static>(pipe: Option<R>) -> std::sync::mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = std::sync::mpsc::channel();
    if let Some(mut p) = pipe {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = p.read_to_end(&mut buf);
            let _ = tx.send(buf);
        });
    }
    rx
}

/// Run `cmd` with stdout and stderr captured, killing it after `timeout`. Both pipes are drained on threads
/// while it runs, so a chatty child never blocks on a full pipe (F7). Readers are never joined: after a kill a
/// grandchild (npx.cmd starts node) may keep a pipe open, so leftover output is awaited briefly only.
pub(super) fn run_with_timeout(
    mut cmd: std::process::Command,
    timeout: std::time::Duration,
) -> Result<Run, String> {
    let mut child = cmd
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not start: {e}"))?;
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let start = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("timed out after {}s", timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(e) => {
                let _ = child.kill();
                return Err(format!("error waiting on it: {e}"));
            }
        }
    };
    let grace = std::time::Duration::from_secs(2);
    Ok(Run {
        status,
        stdout: out.recv_timeout(grace).unwrap_or_default(),
        stderr: err.recv_timeout(grace).unwrap_or_default(),
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RemoteSkillCandidate {
    pub package_name: String,
    pub description: String,
    pub author: String,
    pub stars: u64,
    pub downloads: u64,
    pub source_url: String,
}

pub fn find_npx() -> Option<PathBuf> {
    if let Some(paths) = std::env::var_os("PATH") {
        for p in std::env::split_paths(&paths) {
            if cfg!(windows) {
                let c1 = p.join("npx.cmd");
                if c1.is_file() {
                    return Some(c1);
                }
                let c2 = p.join("npx.exe");
                if c2.is_file() {
                    return Some(c2);
                }
                let c3 = p.join("npx.bat");
                if c3.is_file() {
                    return Some(c3);
                }
            } else {
                let c = p.join("npx");
                if c.is_file() {
                    return Some(c);
                }
            }
        }
    }
    None
}

/// The `skills find` query with leading `-` and whitespace trimmed, so it can never read as an option;
/// None when nothing is left. (`--` is not passed: its handling by `skills` is unverified.)
pub(super) fn find_query(query: &str) -> Option<&str> {
    let q = query
        .trim_start_matches(|c: char| c == '-' || c.is_whitespace())
        .trim_end();
    (!q.is_empty()).then_some(q)
}

pub fn find_remote_skills(query: &str) -> Vec<RemoteSkillCandidate> {
    find_remote_skills_with_npx(query, find_npx())
}

/// `find_remote_skills` with the npx to run given explicitly (None: npx not found), so tests can use a fake.
pub fn find_remote_skills_with_npx(query: &str, npx: Option<PathBuf>) -> Vec<RemoteSkillCandidate> {
    let Some(query) = find_query(query) else {
        return Vec::new();
    };

    let npx_bin = match npx {
        Some(b) => b,
        None => {
            eprintln!(
                "find_remote_skills: diagnostic: npx not found on PATH; remote discovery skipped"
            );
            return Vec::new();
        }
    };

    let mut cmd = npx_command(&npx_bin);
    // find_query guarantees the query does not start with `-`.
    cmd.args(["--yes", SKILLS_PKG, "find", "--json", query]);
    match run_with_timeout(cmd, std::time::Duration::from_secs(8)) {
        Ok(run) if run.status.success() => parse_candidates(&String::from_utf8_lossy(&run.stdout)),
        Ok(_) => Vec::new(),
        Err(e) => {
            eprintln!("find_remote_skills: diagnostic: remote query {e}; falling back cleanly");
            Vec::new()
        }
    }
}

/// Remote text is untrusted terminal output: drop ANSI escapes and control chars, cap at `max_chars`.
pub(super) fn clean_remote_text(s: &str, max_chars: usize) -> String {
    ANSI_ESCAPE
        .replace_all(s, "")
        .chars()
        .filter(|&c| !c.is_control() && !is_trojan_char(c))
        .take(max_chars)
        .collect()
}

/// Candidates from `npx skills find --json` output. Invalid package names are dropped and every
/// text field is cleaned with `clean_remote_text`.
pub(super) fn parse_candidates(stdout: &str) -> Vec<RemoteSkillCandidate> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(stdout) else {
        return Vec::new();
    };
    let items = val
        .as_array()
        .or_else(|| val.get("skills").and_then(|s| s.as_array()));
    let text = |item: &serde_json::Value, key: &str| {
        clean_remote_text(
            item.get(key).and_then(|v| v.as_str()).unwrap_or(""),
            MAX_REMOTE_TEXT_CHARS,
        )
    };
    items
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let name = item
                .get("name")?
                .as_str()
                .filter(|n| is_valid_package_name(n))?;
            Some(RemoteSkillCandidate {
                package_name: name.to_string(),
                description: text(item, "description"),
                author: text(item, "author"),
                stars: item.get("stars").and_then(|s| s.as_u64()).unwrap_or(0),
                downloads: item.get("downloads").and_then(|d| d.as_u64()).unwrap_or(0),
                source_url: text(item, "url"),
            })
        })
        .collect()
}
