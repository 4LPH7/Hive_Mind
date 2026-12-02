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
    let Some(query) = find_query(query) else {
        return Vec::new();
    };

    let npx_bin = match find_npx() {
        Some(b) => b,
        None => {
            eprintln!(
                "find_remote_skills: diagnostic: npx not found on PATH; remote discovery skipped"
            );
            return Vec::new();
        }
    };

    let mut child = match std::process::Command::new(npx_bin)
        // find_query guarantees the query does not start with `-`.
        .args(["--yes", "skills", "find", "--json", query])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!(
                "find_remote_skills: diagnostic: remote query failed ({}); falling back cleanly",
                e
            );
            return Vec::new();
        }
    };

    let start = std::time::Instant::now();
    let timeout = std::time::Duration::from_secs(8);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    eprintln!("find_remote_skills: diagnostic: remote query timed out after 8s; falling back cleanly");
                    break None;
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => {
                eprintln!("find_remote_skills: diagnostic: error waiting on npx ({}); falling back cleanly", e);
                break None;
            }
        }
    };

    match status {
        Some(s) if s.success() => child
            .wait_with_output()
            .map(|o| parse_candidates(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or_default(),
        _ => Vec::new(),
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
