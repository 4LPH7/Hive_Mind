use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

pub fn default_ledger_path() -> PathBuf {
    crate::common::active_config().ledger
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct LedgerEntry {
    pub ts: String,
    pub session_id: String,
    pub agent: String,
    pub project: String,
    pub event: String,
    pub query: String,
    pub hits: Vec<String>,
    pub injected_bullets: Vec<String>,
    pub duration_ms: f64,
    /// PROV-02: commit of the working repo when an ACE delta was applied (empty on other events).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub repo_sha: String,
    /// PROV-02: sha256 of the playbook file after an ACE delta was applied.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub content_sha256: String,
    /// ADR 0011: who recorded a `session_scored` row: `hook`, `testcache`, `pre-commit` or `manual` (a
    /// hand-run `hive ledger score`). Only the first three count as outcomes (`scoring::trusted_outcome`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub via: String,
}

// ---------------------------------------------------------------- provenance (PROV-01)
// Process-wide context set once by whoever knows it best: MCP `initialize` clientInfo, or a hook's stdin JSON.
// `record()` falls back to it, then to env, then to a per-process session id, so session_id is never empty.

#[derive(Default)]
struct Provenance {
    agent: Option<String>,
    session_id: Option<String>,
}

static PROVENANCE: OnceLock<Mutex<Provenance>> = OnceLock::new();
static PROCESS_SESSION: OnceLock<String> = OnceLock::new();

fn provenance() -> &'static Mutex<Provenance> {
    PROVENANCE.get_or_init(|| Mutex::new(Provenance::default()))
}

fn non_empty(s: Option<&str>) -> Option<String> {
    s.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// Set process-wide provenance. Empty or missing values leave the current value alone.
pub fn set_context(agent: Option<&str>, session_id: Option<&str>) {
    if let Ok(mut p) = provenance().lock() {
        if let Some(a) = non_empty(agent) {
            p.agent = Some(a);
        }
        if let Some(s) = non_empty(session_id) {
            p.session_id = Some(s);
        }
    }
}

/// Map an MCP `clientInfo.name` or a transcript path to a stable agent label.
/// Unknown hints become a sanitized short label instead of "unknown".
pub fn agent_from_hint(hint: &str) -> Option<String> {
    let h = hint.to_ascii_lowercase();
    if h.trim().is_empty() {
        return None;
    }
    if h.contains("claude") {
        return Some("claude".into());
    }
    if h.contains("codex") {
        return Some("codex".into());
    }
    if h.contains("antigravity") || h.contains("gemini") {
        return Some("antigravity".into());
    }
    if h.contains('/') || h.contains('\\') {
        return None; // an unrecognised path says nothing about the agent
    }
    let label: String = h
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .take(40)
        .collect();
    let label = label.trim_matches('-').to_string();
    (!label.is_empty()).then_some(label)
}

/// One id per process: an MCP stdio server lives exactly as long as one agent session.
pub fn process_session_id() -> String {
    PROCESS_SESSION
        .get_or_init(|| {
            format!(
                "proc-{}-{}",
                std::process::id(),
                chrono::Utc::now().format("%Y%m%dT%H%M%S")
            )
        })
        .clone()
}

pub fn resolve_agent(explicit: Option<&str>) -> String {
    non_empty(explicit)
        .or_else(|| provenance().lock().ok().and_then(|p| p.agent.clone()))
        .unwrap_or_else(detect_agent)
}

pub fn resolve_session(explicit: Option<&str>) -> String {
    non_empty(explicit)
        .or_else(|| provenance().lock().ok().and_then(|p| p.session_id.clone()))
        .or_else(|| non_empty(std::env::var("HIVE_SESSION_ID").ok().as_deref()))
        // agent-shell CLI calls inherit the agent's id
        .or_else(|| non_empty(std::env::var("CLAUDE_CODE_SESSION_ID").ok().as_deref()))
        .unwrap_or_else(process_session_id)
}

/// True for the per-process fallback id: it changes on every CLI call, so it can never prove that a second,
/// independent session agreed (trace reinforcement, quorum confirmations).
pub fn is_anonymous(session_id: &str) -> bool {
    session_id.is_empty() || session_id.starts_with("proc-")
}

pub fn detect_agent() -> String {
    if let Ok(a) = std::env::var("HIVE_AGENT") {
        return a;
    }
    env_agent(|k| std::env::var_os(k).is_some()).to_string()
}

/// The agent whose environment markers are set. Every Claude Code shell sets `CLAUDECODE` and
/// `CLAUDE_CODE_SESSION_ID`; `CLAUDE_PROJECT_DIR` is missing in some of them.
fn env_agent(is_set: impl Fn(&str) -> bool) -> &'static str {
    const MARKERS: &[(&str, &[&str])] = &[
        (
            "claude",
            &[
                "CLAUDECODE",
                "CLAUDE_CODE_SESSION_ID",
                "CLAUDE_PROJECT_DIR",
                "CLAUDE_ENV_FILE",
            ],
        ),
        ("codex", &["CODEX_HOME", "CODEX_SESSION", "CODEX_SHELL"]),
        (
            "antigravity",
            &["ANTIGRAVITY_CONFIG_DIR", "GEMINI_CONFIG_DIR"],
        ),
    ];
    MARKERS
        .iter()
        .find(|(_, keys)| keys.iter().any(|k| is_set(k)))
        .map_or("unknown", |(agent, _)| agent)
}

/// ADR 0011: bullet ids are scope-local, so inject/context/cite rows store `scope:id`.
pub fn scoped_ref(scope: &str, id: &str) -> String {
    format!("{scope}:{id}")
}

/// True for a playbook bullet id (`str-00004`).
pub fn is_bullet_id(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 9
        && b[..3].iter().all(u8::is_ascii_lowercase)
        && b[3] == b'-'
        && b[4..].iter().all(u8::is_ascii_digit)
}

/// (scope, id) of a `scope:id` ref; None for a legacy bare id or any other `x:y` (`skill:name` in rows up to 2.15).
pub fn split_ref(raw: &str) -> Option<(&str, &str)> {
    raw.rsplit_once(':')
        .filter(|(s, id)| !s.is_empty() && is_bullet_id(id))
}

#[allow(clippy::too_many_arguments)]
pub fn record(
    ledger_path: &Path,
    event: &str,
    project: &str,
    query: &str,
    hits: &[String],
    injected_bullets: &[String],
    duration_ms: f64,
    agent: Option<&str>,
    session_id: Option<&str>,
) -> bool {
    let entry = LedgerEntry {
        ts: chrono::Utc::now().to_rfc3339(),
        session_id: resolve_session(session_id),
        agent: resolve_agent(agent),
        project: project.to_string(),
        event: event.to_string(),
        query: crate::secrets::scrub_secrets(query),
        hits: hits.to_vec(),
        injected_bullets: injected_bullets.to_vec(),
        duration_ms: (duration_ms * 100.0).round() / 100.0,
        repo_sha: String::new(),
        content_sha256: String::new(),
        via: String::new(),
    };
    append_entry(ledger_path, &entry)
}

/// An outcome-loop row (`session_scored`, `credit`) for `session` at repo commit `repo_sha`: the pair is the
/// idempotency key, so a row is written before the playbook changes it stands for.
pub fn record_at_head(
    ledger_path: &Path,
    event: &str,
    project: &str,
    query: &str,
    refs: &[String],
    session: &str,
    repo_sha: &str,
) -> bool {
    append_entry(
        ledger_path,
        &at_head(event, project, query, refs, session, repo_sha),
    )
}

/// A `session_scored` row (see `record_at_head`) recorded `via` a hook, testcache, pre-commit or by hand.
/// `command` (the test command `score-run` ran; "" when none) goes to `hits` unless it looks like a secret.
pub fn record_outcome(
    ledger_path: &Path,
    project: &str,
    query: &str,
    session: &str,
    repo_sha: &str,
    via: &str,
    command: &str,
) -> bool {
    let entry = LedgerEntry {
        via: via.to_string(),
        hits: if command.is_empty() || crate::secrets::is_secret(command) {
            Vec::new()
        } else {
            vec![command.to_string()]
        },
        ..at_head("session_scored", project, query, &[], session, repo_sha)
    };
    append_entry(ledger_path, &entry)
}

fn at_head(
    event: &str,
    project: &str,
    query: &str,
    refs: &[String],
    session: &str,
    repo_sha: &str,
) -> LedgerEntry {
    LedgerEntry {
        ts: chrono::Utc::now().to_rfc3339(),
        session_id: session.to_string(),
        agent: resolve_agent(None),
        project: project.to_string(),
        event: event.to_string(),
        query: query.to_string(),
        hits: Vec::new(),
        injected_bullets: refs.to_vec(),
        duration_ms: 0.0,
        repo_sha: repo_sha.to_string(),
        content_sha256: String::new(),
        via: String::new(),
    }
}

/// PROV-02/04: an ACE delta was merged. `added` lists the new bullet ids, which records each bullet's
/// origin session and agent without a second store.
pub fn record_ace_apply(
    ledger_path: &Path,
    scope: &str,
    added: &[String],
    content_sha256: &str,
    repo_sha: &str,
) -> bool {
    let entry = LedgerEntry {
        ts: chrono::Utc::now().to_rfc3339(),
        session_id: resolve_session(None),
        agent: resolve_agent(None),
        project: scope.to_string(),
        event: "ace_apply".to_string(),
        query: String::new(),
        hits: Vec::new(),
        injected_bullets: added.to_vec(),
        duration_ms: 0.0,
        repo_sha: repo_sha.to_string(),
        content_sha256: content_sha256.to_string(),
        via: String::new(),
    };
    append_entry(ledger_path, &entry)
}

/// Short HEAD sha of the repo at `dir`, or empty when it is not a git repo (fail-open).
pub fn repo_head(dir: &Path) -> String {
    git_command(dir)
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// The top folder of the git repo around `dir`.
pub fn repo_top(dir: &Path) -> Result<PathBuf, String> {
    let timeout = std::time::Duration::from_secs(20);
    let args = ["rev-parse", "--show-toplevel"];
    let out = crate::git_read::git_output(dir, &args, None, timeout)?;
    let top = String::from_utf8_lossy(&out);
    Ok(PathBuf::from(top.trim_end_matches(['\n', '\r'])))
}

/// A row's ts as unix seconds (None when it is not RFC 3339).
pub fn row_unix_ts(e: &LedgerEntry) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(&e.ts)
        .ok()
        .map(|d| d.timestamp())
}

/// The variables that make git use another repo, object store or index than the one its `-C` folder holds.
const REPO_SELECTING_ENV: [&str; 6] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_INDEX_FILE",
];

/// Variables that inject config, stop repo discovery or namespace refs: none may shape an ownership answer.
const CONFIG_AND_DISCOVERY_ENV: [&str; 3] = [
    "GIT_CONFIG_PARAMETERS",
    "GIT_CEILING_DIRECTORIES",
    "GIT_NAMESPACE",
];

/// `git -C <dir>` with the repo-selecting, config-injecting and discovery variables removed (and
/// GIT_CONFIG_COUNT forced to 0), so the repo that answers is the one at `dir`, under its own config.
pub(crate) fn git_command(dir: &Path) -> std::process::Command {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(dir);
    for var in REPO_SELECTING_ENV.iter().chain(&CONFIG_AND_DISCOVERY_ENV) {
        cmd.env_remove(var);
    }
    cmd.env("GIT_CONFIG_COUNT", "0");
    cmd
}

/// Waits for `child` to exit within `timeout`. Past it the child is killed and Err names `dir`.
pub(crate) fn wait_bounded(
    child: &mut std::process::Child,
    timeout: std::time::Duration,
    dir: &Path,
) -> Result<std::process::ExitStatus, String> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait().map_err(|e| format!("git: {e}"))? {
            return Ok(status);
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "git timed out after {timeout:?} in {}",
                dir.display()
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Whether commit `sha` exists in the git repo containing `dir` (`git cat-file -e <sha>^{commit}`), bounded
/// by `timeout`. Err when git cannot answer: not a repository, git missing, or the timeout.
pub fn git_has_commit(dir: &Path, sha: &str, timeout: std::time::Duration) -> Result<bool, String> {
    use std::io::Read;
    let mut child = git_command(dir)
        .args(["cat-file", "-e", &format!("{sha}^{{commit}}")])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run git: {e}"))?;
    let status = wait_bounded(&mut child, timeout, dir)?;
    if status.success() {
        return Ok(true);
    }
    let mut err = String::new();
    if let Some(mut s) = child.stderr.take() {
        let _ = s.read_to_string(&mut err);
    }
    if err.contains("not a git repository") {
        Err(format!("{} is not in a git repository", dir.display()))
    } else {
        Ok(false)
    }
}

/// PROV-03: how many events carry provenance. `fallback_session` counts process-scoped ids
/// (`proc-...`), which identify a process but not the client's own session.
#[derive(Debug, Default, PartialEq)]
pub struct Coverage {
    pub total: usize,
    pub with_session: usize,
    pub with_agent: usize,
    pub fallback_session: usize,
}

impl Coverage {
    pub fn percent(n: usize, total: usize) -> f64 {
        if total == 0 {
            0.0
        } else {
            n as f64 * 100.0 / total as f64
        }
    }
}

pub fn coverage(entries: &[LedgerEntry]) -> Coverage {
    let mut c = Coverage {
        total: entries.len(),
        ..Default::default()
    };
    for e in entries {
        if !e.session_id.trim().is_empty() {
            c.with_session += 1;
            if e.session_id.starts_with("proc-") {
                c.fallback_session += 1;
            }
        }
        if !e.agent.trim().is_empty() && e.agent != "unknown" {
            c.with_agent += 1;
        }
    }
    c
}

/// Appends one entry. Returns true only when the line reached the file: every step's error is reported on
/// stderr and makes the call false, so a lost record is never reported as written.
fn append_entry(ledger_path: &Path, entry: &LedgerEntry) -> bool {
    if let Some(parent) = ledger_path.parent() {
        if let Err(e) = fs::create_dir_all(parent) {
            eprintln!(
                "hive ledger: warning: cannot create {}: {e}",
                parent.display()
            );
            return false;
        }
    }
    let json_line = match serde_json::to_string(entry) {
        Ok(s) => s + "\n",
        Err(_) => return false,
    };

    match OpenOptions::new()
        .create(true)
        .append(true)
        .open(ledger_path)
    {
        Ok(mut f) => {
            if let Err(e) = f.write_all(json_line.as_bytes()).and_then(|_| f.flush()) {
                eprintln!(
                    "hive ledger: warning: failed to write {}: {e}",
                    ledger_path.display()
                );
                return false;
            }
            true
        }
        Err(e) => {
            eprintln!(
                "hive ledger: warning: failed to append to {}: {}",
                ledger_path.display(),
                e
            );
            false
        }
    }
}

/// The ledger's text, "" when there is none yet. A byte that is not UTF-8 is replaced, so it spoils its own row at
/// most: it used to make the whole history read as empty. Any other failure is an error.
pub fn read_text(ledger_path: &Path) -> Result<String, String> {
    match fs::read(ledger_path) {
        Ok(bytes) => Ok(String::from_utf8(bytes)
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(format!("cannot read {}: {e}", ledger_path.display())),
    }
}

/// The rows of the ledger, of one project or the last `tail` when asked. Damaged rows are left out and counted on
/// stderr.
pub fn read_ledger(
    ledger_path: &Path,
    tail: Option<usize>,
    project: Option<&str>,
) -> Result<Vec<LedgerEntry>, String> {
    let content = read_text(ledger_path)?;
    let (mut entries, mut damaged) = (Vec::new(), 0);
    for line in content.lines().map(str::trim).filter(|l| !l.is_empty()) {
        match serde_json::from_str::<LedgerEntry>(line) {
            Ok(entry) if project.is_none_or(|p| entry.project == p) => entries.push(entry),
            Ok(_) => {}
            Err(_) => damaged += 1,
        }
    }
    if damaged > 0 {
        eprintln!(
            "hive ledger: {damaged} damaged rows skipped in {}",
            ledger_path.display()
        );
    }
    if let Some(n) = tail {
        if n > 0 && entries.len() > n {
            entries = entries.split_off(entries.len() - n);
        }
    }
    Ok(entries)
}

/// The rows of one session. Stop hooks score a single session, and parsing every row of a long-lived ledger
/// cost ~0.4 s per Stop at 200k rows (47 MB): a line is parsed only if it contains the session id as a JSON
/// string, which any spacing of the `session_id` key still matches.
pub fn read_session(ledger_path: &Path, session: &str) -> Vec<LedgerEntry> {
    let content = read_text(ledger_path).unwrap_or_else(|e| {
        eprintln!("hive ledger: {e}");
        String::new()
    });
    let needle = serde_json::to_string(session).unwrap_or_default();
    content
        .lines()
        .filter(|l| l.contains(&needle))
        .filter_map(|l| serde_json::from_str::<LedgerEntry>(l.trim()).ok())
        .filter(|e| e.session_id == session)
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_read_session_matches_full_read_filtered() {
        let tmp =
            std::env::temp_dir().join(format!("hive_ledger_session_{}.jsonl", std::process::id()));
        let row = |s: &str, q: &str| {
            format!(
                r#"{{"ts":"2026-01-01T00:00:00Z","session_id":"{s}","agent":"claude","project":"p","event":"search","query":"{q}","hits":[],"injected_bullets":[],"duration_ms":0.0}}"#
            )
        };
        let spaced = r#"{"ts": "t", "session_id": "abc", "agent": "a", "project": "p", "event": "e", "query": "spaced", "hits": [], "injected_bullets": [], "duration_ms": 0}"#;
        // "abcd" contains "abc" but not "\"abc\""; a query naming "abc" is parsed, then dropped by the id check
        let lines = [
            row("abc", "one"),
            row("abcd", "two"),
            row("x", "abc"),
            row("x", "\"abc\""),
            spaced.into(),
            "garbage abc".into(),
        ];
        fs::write(&tmp, lines.join("\n") + "\n").unwrap();
        let want: Vec<String> = read_ledger(&tmp, None, None)
            .unwrap()
            .into_iter()
            .filter(|e| e.session_id == "abc")
            .map(|e| e.query)
            .collect();
        let got: Vec<String> = read_session(&tmp, "abc")
            .into_iter()
            .map(|e| e.query)
            .collect();
        assert_eq!(got, want);
        assert_eq!(got, ["one", "spaced"]);
        assert!(read_session(&tmp.with_extension("missing"), "abc").is_empty());
        let _ = fs::remove_file(&tmp);
    }

    use super::*;

    /// git_command clears every variable that picks another repo, object store or index, plus the ones that
    /// inject config (GIT_CONFIG_PARAMETERS, and GIT_CONFIG_COUNT forced to 0), stop discovery or namespace refs.
    #[test]
    fn test_git_command_scrubs_repo_and_config_env() {
        let cmd = git_command(Path::new("."));
        let envs: std::collections::BTreeMap<String, Option<String>> = cmd
            .get_envs()
            .map(|(k, v)| {
                (
                    k.to_string_lossy().to_string(),
                    v.map(|v| v.to_string_lossy().to_string()),
                )
            })
            .collect();
        for var in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_COMMON_DIR",
            "GIT_OBJECT_DIRECTORY",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            "GIT_INDEX_FILE",
            "GIT_CONFIG_PARAMETERS",
            "GIT_CEILING_DIRECTORIES",
            "GIT_NAMESPACE",
        ] {
            assert_eq!(envs.get(var), Some(&None), "{var} must be removed");
        }
        assert_eq!(
            envs.get("GIT_CONFIG_COUNT"),
            Some(&Some("0".to_string())),
            "GIT_CONFIG_COUNT must be 0"
        );
    }

    #[test]
    fn test_record_and_read_roundtrip() {
        let tmp =
            std::env::temp_dir().join(format!("hive_ledger_test_{}.jsonl", std::process::id()));
        let ok = record(
            &tmp,
            "query",
            "ai-hive",
            "search phrase",
            &["notes/test.md".to_string()],
            &["str-00001".to_string()],
            12.34,
            Some("antigravity"),
            Some("session-123"),
        );
        assert!(ok);

        let entries = read_ledger(&tmp, None, None).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].event, "query");
        assert_eq!(entries[0].project, "ai-hive");
        assert_eq!(entries[0].agent, "antigravity");
        assert_eq!(entries[0].session_id, "session-123");
        assert_eq!(entries[0].hits, vec!["notes/test.md"]);
        assert_eq!(entries[0].injected_bullets, vec!["str-00001"]);
        assert_eq!(entries[0].duration_ms, 12.34);

        let _ = fs::remove_file(tmp);
    }

    #[test]
    fn test_env_agent_reads_every_claude_code_marker() {
        // a Claude Code shell without CLAUDE_PROJECT_DIR still sets CLAUDECODE and CLAUDE_CODE_SESSION_ID
        for key in ["CLAUDECODE", "CLAUDE_CODE_SESSION_ID", "CLAUDE_PROJECT_DIR"] {
            assert_eq!(env_agent(|k| k == key), "claude", "{key}");
        }
        assert_eq!(env_agent(|k| k == "CODEX_HOME"), "codex");
        assert_eq!(env_agent(|k| k == "CODEX_SHELL"), "codex");
        assert_eq!(env_agent(|k| k == "GEMINI_CONFIG_DIR"), "antigravity");
        assert_eq!(env_agent(|_| false), "unknown");
    }

    #[test]
    fn test_agent_from_hint_maps_clients_and_paths() {
        assert_eq!(agent_from_hint("claude-code").as_deref(), Some("claude"));
        assert_eq!(
            agent_from_hint(r"C:\Users\x\.claude\projects\a\s.jsonl").as_deref(),
            Some("claude")
        );
        assert_eq!(
            agent_from_hint("codex-mcp-client").as_deref(),
            Some("codex")
        );
        assert_eq!(
            agent_from_hint("Antigravity IDE").as_deref(),
            Some("antigravity")
        );
        assert_eq!(
            agent_from_hint("gemini-cli").as_deref(),
            Some("antigravity")
        );
        assert_eq!(
            agent_from_hint("Cursor Editor").as_deref(),
            Some("cursor-editor")
        );
        assert_eq!(agent_from_hint("  "), None);
        assert_eq!(agent_from_hint(r"C:\Temp\tmp1\t.jsonl"), None);
    }

    #[test]
    fn test_session_is_never_empty_and_explicit_wins() {
        assert_eq!(resolve_session(Some("s-explicit")), "s-explicit");
        let fallback = resolve_session(Some("   "));
        assert!(!fallback.trim().is_empty());
        assert_eq!(resolve_agent(Some("codex")), "codex");
    }

    #[test]
    fn test_coverage_and_ace_apply_provenance_roundtrip() {
        let tmp =
            std::env::temp_dir().join(format!("hive_ledger_prov_{}.jsonl", std::process::id()));
        let _ = fs::remove_file(&tmp);
        // an old v2.5.0 line without the new fields must still parse
        fs::write(
            &tmp,
            "{\"ts\":\"t\",\"session_id\":\"\",\"agent\":\"unknown\",\"project\":\"\",\"event\":\"query\",\"query\":\"q\",\"hits\":[],\"injected_bullets\":[],\"duration_ms\":1.0}\n",
        )
        .unwrap();
        assert!(record_ace_apply(
            &tmp,
            "global",
            &["pit-00012".into()],
            "abc123",
            "949fe75"
        ));
        let entries = read_ledger(&tmp, None, None).unwrap();
        assert_eq!(entries.len(), 2);
        let apply = &entries[1];
        assert_eq!(apply.event, "ace_apply");
        assert_eq!(apply.injected_bullets, vec!["pit-00012"]);
        assert_eq!(
            (apply.repo_sha.as_str(), apply.content_sha256.as_str()),
            ("949fe75", "abc123")
        );
        assert!(!apply.session_id.is_empty());

        let c = coverage(&entries);
        assert_eq!(c.total, 2);
        assert_eq!(c.with_session, 1);
        assert_eq!(Coverage::percent(c.with_session, c.total), 50.0);
        let _ = fs::remove_file(tmp);
    }

    #[test]
    fn test_wait_bounded_kills_a_child_that_outlives_the_timeout() {
        let (program, args): (&str, &[&str]) = if cfg!(windows) {
            ("ping", &["-n", "30", "127.0.0.1"])
        } else {
            ("sleep", &["30"])
        };
        let mut child = std::process::Command::new(program)
            .args(args)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let started = std::time::Instant::now();
        let err = wait_bounded(
            &mut child,
            std::time::Duration::from_millis(200),
            Path::new("vault"),
        )
        .unwrap_err();
        assert!(err.contains("timed out"), "{err}");
        assert!(started.elapsed() < std::time::Duration::from_secs(15));
    }
}
