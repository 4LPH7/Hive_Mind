//! Agent session hooks (Claude Code / Codex `SessionStart` and `Stop`). The hook's stdin JSON carries the
//! client's cwd, session id and transcript path; a hook never fails the session.
//!
//! - start: inject the top playbook lessons for the cwd's project into the session.
//! - stop: leave HOT_FILE traces for files this session keeps failing on (TRACE-05), and once 25+ tool calls
//!   with at least one edit have run since the last checkpoint, block the stop with a request to run the
//!   `hive-ace` skill.

use crate::ace;
use crate::common::HiveConfig;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const STOP_TOOL_THRESHOLD: u64 = 25;
pub const HOT_FILE_MIN_FAILS: usize = 3;
const EDIT_TOOLS: [&str; 4] = ["Edit", "Write", "MultiEdit", "NotebookEdit"];
const STATE_KEEP: usize = 200;

/// The hook payload; every field is optional (a bare CLI call has none).
#[derive(Debug, Default)]
pub struct HookInput {
    pub cwd: Option<String>,
    pub session_id: Option<String>,
    pub transcript_path: Option<String>,
    pub stop_hook_active: bool,
    pub present: bool,
}

impl HookInput {
    pub fn parse(stdin: &str) -> Self {
        let Ok(Value::Object(m)) = serde_json::from_str::<Value>(stdin) else {
            return Self::default();
        };
        let s = |k: &str| m.get(k).and_then(Value::as_str).map(str::to_string);
        Self {
            cwd: s("cwd"),
            session_id: s("session_id"),
            transcript_path: s("transcript_path"),
            stop_hook_active: m
                .get("stop_hook_active")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            present: true,
        }
    }

    /// PROV-01: the client's own session id and agent become the provenance of every ledger record.
    fn set_provenance(&self) {
        let agent = self
            .transcript_path
            .as_deref()
            .and_then(crate::ledger::agent_from_hint);
        crate::ledger::set_context(agent.as_deref(), self.session_id.as_deref());
    }

    fn scope(&self, cfg: &HiveConfig, explicit: Option<&str>) -> String {
        if let Some(s) = explicit.filter(|s| !s.is_empty()) {
            return s.to_string();
        }
        let cwd = self
            .cwd
            .clone()
            .map(PathBuf::from)
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_default();
        scope_for_cwd(&cfg.projects, &cwd)
    }
}

/// Project slug when cwd is inside the projects root, else `global`.
pub fn scope_for_cwd(projects: &Path, cwd: &Path) -> String {
    let (Ok(root), Ok(cwd)) = (projects.canonicalize(), cwd.canonicalize()) else {
        return "global".into();
    };
    cwd.strip_prefix(&root)
        .ok()
        .and_then(|rel| rel.components().next())
        .map(|c| crate::common::slugify(&c.as_os_str().to_string_lossy()))
        .unwrap_or_else(|| "global".into())
}

/// SessionStart: the playbook lessons for this session, as hook JSON when called by a client.
pub fn start(cfg: &HiveConfig, input: &HookInput, scope: Option<&str>) -> Option<String> {
    input.set_provenance();
    let scope = input.scope(cfg, scope);
    let mut scopes = vec!["global".to_string()];
    if scope != "global" {
        scopes.push(scope.clone());
    }
    let rows = ace::select(&cfg.vault, &cfg.ledger, &scopes, "", ace::INJECT_LIMIT);
    if rows.is_empty() {
        return None;
    }
    let ids: Vec<String> = rows
        .iter()
        .map(|(s, _, b)| crate::ledger::scoped_ref(s, &b.id))
        .collect();
    crate::ledger::record(
        &cfg.ledger,
        "inject",
        &scope,
        "hook-start",
        &[],
        &ids,
        0.0,
        None,
        None,
    );
    let text = format!(
        "Hive playbook (ACE). Apply what fits; note the ids you relied on. After substantial work run the `hive-ace` skill to tag them and add new lessons.\n{}",
        ace::format_rows(&rows)
    );
    Some(if input.present {
        serde_json::json!({"hookSpecificOutput": {"hookEventName": "SessionStart", "additionalContext": text}})
            .to_string()
    } else {
        text
    })
}

/// Tool items (`message.content` entries) from the transcript lines that hold any.
fn tool_items(transcript: &Path) -> Vec<Value> {
    let Ok(text) = std::fs::read_to_string(transcript) else {
        return Vec::new();
    };
    text.lines()
        .filter(|l| l.contains("\"tool_"))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| {
            v.pointer("/message/content")
                .and_then(Value::as_array)
                .cloned()
        })
        .flatten()
        .filter(Value::is_object)
        .collect()
}

/// Bullet ids (`str-00004`) in the assistant's own text blocks. Hook context, tool results, user turns and
/// thinking also carry injected ids, so they never count as a cite.
pub fn cited_ids(transcript: &Path) -> std::collections::BTreeSet<String> {
    let Ok(text) = std::fs::read_to_string(transcript) else {
        return Default::default();
    };
    let re = regex::Regex::new(r"\b[a-z]{3}-\d{5}\b").expect("static regex");
    text.lines()
        .filter(|l| l.contains("\"assistant\""))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|v| v.pointer("/message/role").and_then(Value::as_str) == Some("assistant"))
        .filter_map(|v| {
            v.pointer("/message/content")
                .and_then(Value::as_array)
                .cloned()
        })
        .flatten()
        .filter(|i| i.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|i| i.get("text").and_then(Value::as_str).map(str::to_string))
        .flat_map(|t| {
            re.find_iter(&t)
                .map(|m| m.as_str().to_string())
                .collect::<Vec<_>>()
        })
        .collect()
}

/// (tool calls, edit tool calls) in a transcript.
pub fn count_tools(transcript: &Path) -> (u64, u64) {
    let uses: Vec<Value> = tool_items(transcript)
        .into_iter()
        .filter(|i| i.get("type").and_then(Value::as_str) == Some("tool_use"))
        .collect();
    let edits = uses
        .iter()
        .filter(|i| {
            i.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| EDIT_TOOLS.contains(&n))
        })
        .count();
    (uses.len() as u64, edits as u64)
}

/// The text of a tool result's `content`: a string, or the `text` blocks of an array joined by newlines.
fn result_text(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|i| i.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        Some(v) => v.to_string(),
        None => String::new(),
    }
}

/// Text of each failing tool result (`is_error`), in transcript order. Not failures: gate denials (`PreToolUse:`),
/// and results of a shell call that runs hive (`invokes_hive`), since a lesson citing hive's own output would be
/// sourced from hive. A result with no call in the transcript counts: nothing says it came from hive.
pub fn failed_results(transcript: &Path) -> Vec<String> {
    let items = tool_items(transcript);
    let hive_calls: std::collections::BTreeSet<String> = items
        .iter()
        .filter(|i| i.get("type").and_then(Value::as_str) == Some("tool_use"))
        .filter(|i| shell_command(i).is_some_and(|c| invokes_hive(&c)))
        .filter_map(|i| i.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    items
        .into_iter()
        .filter(|i| {
            i.get("type").and_then(Value::as_str) == Some("tool_result")
                && i.get("is_error").and_then(Value::as_bool) == Some(true)
                && !i
                    .get("tool_use_id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| hive_calls.contains(id))
        })
        .map(|i| result_text(i.get("content")))
        .filter(|t| {
            !t.trim().is_empty()
                && !t
                    .chars()
                    .take(300)
                    .collect::<String>()
                    .contains("PreToolUse:")
        })
        .collect()
}

/// Program names that run the command text after them (`bash -lc <cmd>`, `cmd /c <cmd>`): what follows is checked
/// as a command of its own.
const SHELL_WRAPPERS: [&str; 8] = [
    "bash",
    "sh",
    "zsh",
    "cmd",
    "powershell",
    "pwsh",
    "env",
    "exec",
];

/// Whether a shell command line runs the hive binary. Pieces are split on `;`, `|`, `&` and newlines, so
/// `cd x && hive ...` counts. Quoting is not parsed: a quoted `; hive` counts too, which only ever keeps a
/// failure out of the error rows (the safe side).
pub fn invokes_hive(command: &str) -> bool {
    command.split([';', '|', '&', '\n']).any(|piece| {
        let words: Vec<String> = piece
            .split_whitespace()
            .map(|w| {
                w.trim_matches(|c: char| c == '"' || c == '\'')
                    .to_ascii_lowercase()
            })
            .collect();
        piece_runs_hive(&words)
    })
}

/// Whether one piece of a command line runs hive: its program is `hive`, a python launcher is given `ace.py` or
/// `hive.py`, or a shell wrapper runs a command that does. Leading `VAR=value` words are skipped.
fn piece_runs_hive(mut words: &[String]) -> bool {
    loop {
        let Some(start) = words.iter().position(|w| !is_env_assignment(w)) else {
            return false;
        };
        words = &words[start..];
        let program = program_name(&words[0]);
        if program == "hive" {
            return true;
        }
        if program == "py" || program.starts_with("python") {
            return words
                .iter()
                .any(|w| matches!(program_name(w), "ace.py" | "hive.py"));
        }
        if !SHELL_WRAPPERS.contains(&program) {
            return false;
        }
        words = &words[1..];
        while words
            .first()
            .is_some_and(|w| w.starts_with('-') || w == "/c" || w == "/k")
        {
            words = &words[1..];
        }
    }
}

/// The file name of a lowercased command word: after the last `/` or `\`, without a `.exe` suffix.
fn program_name(word: &str) -> &str {
    let base = word.rsplit(['/', '\\']).next().unwrap_or(word);
    base.strip_suffix(".exe").unwrap_or(base)
}

/// `NAME=value`, a variable assignment before a command (not a flag or a path).
fn is_env_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

/// The command text of a shell tool call (`Bash`, `PowerShell`, or a `*shell` MCP tool such as `ctx_shell`); an
/// argv array (Codex) is joined with spaces.
fn shell_command(call: &Value) -> Option<String> {
    let name = call
        .get("name")
        .and_then(Value::as_str)?
        .to_ascii_lowercase();
    if name != "bash" && !name.ends_with("shell") {
        return None;
    }
    match call.get("input")?.get("command")? {
        Value::String(text) => Some(text.clone()),
        Value::Array(parts) => Some(
            parts
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(" "),
        ),
        _ => None,
    }
}

/// Longest error snippet an `error` row keeps, so `hive ledger errors` can show which failure a hash is.
const ERROR_SNIPPET_CHARS: usize = 80;

/// ADR 0011 decision 7: one `error` row (`query` = `ledger::error_hash`) per failing tool result of this
/// session not recorded yet, with a short snippet unless it looks like a secret. Returns the new hashes.
pub fn record_errors(ledger: &Path, scope: &str, session: &str, transcript: &Path) -> Vec<String> {
    if crate::ledger::is_anonymous(session) {
        return Vec::new();
    }
    let mut seen: std::collections::BTreeSet<String> =
        crate::ledger::read_ledger(ledger, None, None)
            .into_iter()
            .filter(|e| e.event == "error" && e.session_id == session)
            .map(|e| e.query)
            .collect();
    let mut new = Vec::new();
    for text in failed_results(transcript) {
        let hash = crate::ledger::error_hash(&text);
        if !seen.insert(hash.clone()) {
            continue;
        }
        // the secret check runs on the whole text, before the cut: a secret straddling the cut is not kept
        let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
        let hits = if crate::secrets::is_secret(&normalized) {
            Vec::new()
        } else {
            let snippet: String = normalized.chars().take(ERROR_SNIPPET_CHARS).collect();
            vec![snippet]
        };
        crate::ledger::record(
            ledger,
            "error",
            scope,
            &hash,
            &hits,
            &[],
            0.0,
            None,
            Some(session),
        );
        new.push(hash);
    }
    new
}

/// {file: errored tool calls}; hook gate denials (`PreToolUse:`) are not failures.
pub fn failed_files(transcript: &Path) -> BTreeMap<PathBuf, usize> {
    let mut paths: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut fails: BTreeMap<PathBuf, usize> = BTreeMap::new();
    for item in tool_items(transcript) {
        let kind = item.get("type").and_then(Value::as_str);
        if kind == Some("tool_use") {
            let path = item
                .get("input")
                .and_then(|i| i.get("file_path").or_else(|| i.get("path")))
                .and_then(Value::as_str)
                .filter(|p| !p.is_empty());
            if let (Some(id), Some(p)) = (item.get("id").and_then(Value::as_str), path) {
                paths.insert(id.to_string(), PathBuf::from(p));
            }
        } else if kind == Some("tool_result")
            && item.get("is_error").and_then(Value::as_bool) == Some(true)
        {
            let denied = item
                .get("content")
                .map(|c| c.to_string().chars().take(300).collect::<String>())
                .is_some_and(|c| c.contains("PreToolUse:"));
            let id = item.get("tool_use_id").and_then(Value::as_str);
            if let Some(p) = id.and_then(|id| paths.get(id)).filter(|_| !denied) {
                *fails.entry(p.clone()).or_default() += 1;
            }
        }
    }
    fails
}

/// (project slug, repo-relative posix path) for a file under the projects root, else None.
/// Case-insensitive, so lowercased transcript paths still match on Windows.
pub fn project_of(projects: &Path, path: &Path) -> Option<(String, String)> {
    let norm = |p: &Path| {
        std::path::absolute(p)
            .unwrap_or_else(|_| p.to_path_buf())
            .to_string_lossy()
            .replace('\\', "/")
    };
    let (file, root) = (norm(path), norm(projects));
    let prefix = format!("{}/", root.trim_end_matches('/'));
    if file.len() <= prefix.len() || !file[..prefix.len()].eq_ignore_ascii_case(&prefix) {
        return None;
    }
    let (project, target) = file[prefix.len()..].split_once('/')?;
    Some((crate::common::slugify(project), target.to_string()))
}

fn state_path(cfg: &HiveConfig) -> PathBuf {
    std::env::var("HIVE_ACE_STATE")
        .ok()
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| cfg.db.with_file_name("ace-state.json"))
}

/// Stop: hot-file traces, then the checkpoint decision (hook JSON) when one is due.
pub fn stop(cfg: &HiveConfig, input: &HookInput, scope: Option<&str>) -> Option<String> {
    input.set_provenance();
    let scope = input.scope(cfg, scope);
    crate::ledger::record(
        &cfg.ledger,
        "reflect",
        &scope,
        "hook-stop",
        &[],
        &[],
        0.0,
        None,
        None,
    );
    // ADR 0011: cites first, also on the stop that follows an ACE checkpoint, where they are most likely
    if let (Some(session), Some(transcript)) = (&input.session_id, &input.transcript_path) {
        // decision 7: failing tool results become `error` rows an `err:<hash>` failure_ref is checked against
        record_errors(&cfg.ledger, &scope, session, Path::new(transcript));
        let ids = cited_ids(Path::new(transcript));
        crate::scoring::record_cites(&cfg.ledger, &cfg.vault, session, &ids);
    }
    if input.stop_hook_active || std::env::var("HIVE_ACE_DISABLE").is_ok_and(|v| !v.is_empty()) {
        return None;
    }
    let (Some(session), Some(transcript)) = (&input.session_id, &input.transcript_path) else {
        return Some(format!("ace: stop hook triggered for scope '{scope}'"));
    };
    let transcript = Path::new(transcript);
    if let Err(e) = emit_hot_files(cfg, transcript, session) {
        eprintln!("ace: hot-file traces skipped: {e}");
    }
    let (tools, edits) = count_tools(transcript);
    let path = state_path(cfg);
    let mut state: BTreeMap<String, u64> = std::fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if tools.saturating_sub(*state.get(session).unwrap_or(&0)) < STOP_TOOL_THRESHOLD || edits == 0 {
        return None;
    }
    state.insert(session.clone(), tools);
    while state.len() > STATE_KEEP {
        let first = state.keys().next().cloned().unwrap();
        state.remove(&first);
    }
    let saved = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|_| std::fs::write(&path, serde_json::to_string(&state).unwrap_or_default()));
    if let Err(e) = saved {
        eprintln!("ace: checkpoint state not saved: {e}");
    }
    Some(serde_json::json!({"decision": "block", "reason": format!(
        "Hive ACE checkpoint ({tools} tool calls). Run the `hive-ace` skill now for scope `{scope}`: reflect on this session, tag playbook bullets you used, add at most 3 new lessons, apply with `hive ace apply`, then finish your previous reply unchanged. Skip if nothing reusable was learned."
    )}).to_string())
}

/// TRACE-05: a HOT_FILE trace for each file with >= HOT_FILE_MIN_FAILS errored calls, filed under the file's
/// own project with a repo-relative target; files outside the projects root are skipped.
fn emit_hot_files(cfg: &HiveConfig, transcript: &Path, session: &str) -> Result<(), String> {
    let hot: Vec<(String, String, usize)> = failed_files(transcript)
        .into_iter()
        .filter(|(_, n)| *n >= HOT_FILE_MIN_FAILS)
        .filter_map(|(p, n)| project_of(&cfg.projects, &p).map(|(proj, t)| (proj, t, n)))
        .collect();
    if hot.is_empty() {
        return Ok(());
    }
    let conn = crate::index::open_db(&cfg.db).map_err(|e| e.to_string())?.0;
    let now = chrono::Utc::now().timestamp();
    for (project, target, n) in hot {
        crate::trace::add(
            &conn,
            &project,
            "HOT_FILE",
            &target,
            &format!("{n} failed tool calls in one session"),
            "claude",
            session,
            now,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(v: Value) -> String {
        serde_json::json!({"message": {"content": [v]}}).to_string()
    }

    /// Only the assistant's text blocks cite: injected ids also sit in hook context, tool results and thinking.
    #[test]
    fn test_cited_ids_reads_assistant_text_only() {
        let dir = std::env::temp_dir().join(format!("hive-cites-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let t = dir.join("t.jsonl");
        let msg = |role: &str, items: Value| {
            serde_json::json!({"type": role, "message": {"role": role, "content": items}})
                .to_string()
        };
        let lines = [
            msg(
                "user",
                serde_json::json!([{"type": "text", "text": "[str-00001] injected"}]),
            ),
            msg(
                "assistant",
                serde_json::json!([
                    {"type": "thinking", "thinking": "maybe pit-00002"},
                    {"type": "text", "text": "Used str-00004 and cmd-00010; not xstr-000011."},
                    {"type": "tool_use", "id": "u", "name": "Read", "input": {"q": "con-00003"}}
                ]),
            ),
            msg(
                "user",
                serde_json::json!([{"type": "tool_result", "tool_use_id": "u", "content": "con-00009"}]),
            ),
        ];
        std::fs::write(&t, lines.join("\n")).unwrap();
        let got: Vec<String> = cited_ids(&t).into_iter().collect();
        assert_eq!(got, vec!["cmd-00010", "str-00004"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ADR 0011 decision 7: each failing tool result becomes one `error` row keyed by its hash; gate denials,
    /// repeats on a later Stop and anonymous sessions record nothing.
    #[test]
    fn test_record_errors_one_row_per_failing_result() {
        let dir = std::env::temp_dir().join(format!("hive-errors-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (t, ledger) = (dir.join("t.jsonl"), dir.join("ledger.jsonl"));
        let result = |content: Value| {
            line(
                serde_json::json!({"type": "tool_result", "tool_use_id": "u", "is_error": true, "content": content}),
            )
        };
        let lines = [
            result(serde_json::json!("error: no such   file\n src/a.rs")),
            result(serde_json::json!([{"type": "text", "text": "PreToolUse: gate denied"}])),
            result(serde_json::json!([{"type": "text", "text": "error: no such file src/a.rs"}])),
            line(serde_json::json!({"type": "tool_result", "tool_use_id": "v", "content": "fine"})),
        ];
        std::fs::write(&t, lines.join("\n")).unwrap();
        let hash = crate::ledger::error_hash("error: no such file src/a.rs");
        assert_eq!(hash.len(), crate::ledger::ERROR_HASH_LEN);
        assert_eq!(
            record_errors(&ledger, "demo", "sess-err", &t),
            vec![hash.clone()],
            "whitespace-normalized: the two failures are one hash"
        );
        assert!(
            record_errors(&ledger, "demo", "sess-err", &t).is_empty(),
            "a second Stop adds no row"
        );
        assert!(record_errors(&ledger, "demo", "proc-1-20260101T000000", &t).is_empty());
        let rows = crate::ledger::read_ledger(&ledger, None, None);
        assert_eq!(rows.len(), 1);
        assert_eq!(
            (rows[0].event.as_str(), rows[0].query.as_str()),
            ("error", hash.as_str())
        );
        assert_eq!(rows[0].hits, vec!["error: no such file src/a.rs"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A secret that straddles the snippet cut is not stored: the secret check runs on the whole text.
    #[test]
    fn test_secret_straddling_the_snippet_cut_is_not_stored() {
        let dir = std::env::temp_dir().join(format!("hive-errors-secret-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (t, ledger) = (dir.join("t.jsonl"), dir.join("ledger.jsonl"));
        // `ghp_` starts at char 60: the first 80 chars hold 16 of its 20+ token characters, the whole text 30
        let text = format!("{} ghp_{}", "e".repeat(59), "A".repeat(30));
        let result = line(
            serde_json::json!({"type": "tool_result", "tool_use_id": "u", "is_error": true, "content": text}),
        );
        std::fs::write(&t, result).unwrap();
        assert_eq!(record_errors(&ledger, "demo", "sess-secret", &t).len(), 1);
        let rows = crate::ledger::read_ledger(&ledger, None, None);
        assert_eq!(rows.len(), 1);
        assert!(
            rows[0].hits.is_empty(),
            "no snippet for a secret: {:?}",
            rows[0].hits
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Hive's own output is never an `error` row: a failing shell call that runs the hive binary records
    /// nothing, whatever its text says (bad JSON, wrong keys, a usage error, a score-run that cannot start).
    /// A genuine failing command in the same session still records one.
    #[test]
    fn test_hive_invoked_failure_is_not_an_error_row() {
        let dir = std::env::temp_dir().join(format!("hive-errors-self-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (t, ledger) = (dir.join("t.jsonl"), dir.join("ledger.jsonl"));
        let call = |id: &str, command: &str| {
            line(
                serde_json::json!({"type": "tool_use", "id": id, "name": "Bash", "input": {"command": command}}),
            )
        };
        let fail = |id: &str, text: &str| {
            line(
                serde_json::json!({"type": "tool_result", "tool_use_id": id, "is_error": true, "content": text}),
            )
        };
        let hive = "D:/PROJECTS/ai-hive-p3/target/debug/hive.exe";
        let hive_runs = [
            ("u1", format!("{hive} ace apply global in.json"), "invalid JSON at line 1 column 2"),
            ("u2", format!("{hive} ace apply global in.json"), "missing field `operations`"),
            ("u3", format!("{hive} ledger score --session x --exit-code 1 --via hook"), "error: unexpected argument '--via' found"),
            ("u4", format!("{hive} ledger score-run -- no-such-binary-xyz-q"), "ledger score-run: cannot run \"no-such-binary-xyz-q\": program not found; no outcome was recorded and no error row is made"),
            ("u5", "python -I D:/PROJECTS/ai-hive-p3/scripts/ace.py apply".to_string(), "ace: unknown op"),
        ];
        let mut lines = Vec::new();
        for (id, command, text) in hive_runs.iter() {
            lines.push(call(id, command.as_str()));
            lines.push(fail(id, text));
        }
        let genuine = "git: 'no-such-cmd' is not a git command. See 'git --help'.";
        lines.push(call("g1", "git no-such-cmd"));
        lines.push(fail("g1", genuine));
        std::fs::write(&t, lines.join("\n")).unwrap();
        assert_eq!(
            record_errors(&ledger, "demo", "sess-self", &t),
            vec![crate::ledger::error_hash(genuine)],
            "only the genuine failure is recorded"
        );
        let rows = crate::ledger::read_ledger(&ledger, None, None);
        assert_eq!(rows.len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A shell call runs hive only when hive is the program of one of its pieces, the script of a python
    /// launcher, or the command a shell wrapper runs. Hive as an argument or inside another program's text
    /// does not count.
    #[test]
    fn test_invokes_hive_matches_the_program_only() {
        for command in [
            "D:/PROJECTS/ai-hive-p3/target/debug/hive.exe ace apply global x.json",
            "\"C:\\x\\hive.exe\" ace apply global x.json",
            "& \"C:\\x\\hive.exe\" ace apply global x.json",
            "cd D:/PROJECTS/ai-hive-p3 && hive ledger errors",
            "HIVE_VAULT=x hive ace apply global x.json",
            "env HIVE_VAULT=x hive ace apply global x.json",
            "python -I scripts/ace.py apply global x.json",
            "python3 hive.py ledger errors",
            "bash -lc \"hive ace apply global x.json\"",
            "cmd /c hive.exe ledger errors",
        ] {
            assert!(invokes_hive(command), "{command}");
        }
        for command in [
            "git commit -m \"hive fix\"",
            "cargo test hive",
            "hivemind x",
            "cat ace.py",
            "cd D:/PROJECTS/ai-hive-p3 && git no-such-cmd",
            "bash -lc \"git grep hive\"",
        ] {
            assert!(!invokes_hive(command), "{command}");
        }
    }

    #[test]
    fn test_parse_count_and_failed_files() {
        let dir = std::env::temp_dir().join(format!("hive-hooks-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let t = dir.join("t.jsonl");
        let mut lines = Vec::new();
        for i in 0..4 {
            lines.push(line(
                serde_json::json!({"type": "tool_use", "id": format!("u{i}"), "name": "Edit",
                "input": {"file_path": "D:/PROJECTS/Demo App/src/a.rs"}}),
            ));
            lines.push(line(
                serde_json::json!({"type": "tool_result", "tool_use_id": format!("u{i}"),
                "is_error": true, "content": if i == 3 { "PreToolUse: gate" } else { "boom" }}),
            ));
        }
        lines.push(line(
            serde_json::json!({"type": "tool_use", "id": "r1", "name": "Read", "input": {}}),
        ));
        std::fs::write(&t, lines.join("\n")).unwrap();
        assert_eq!(count_tools(&t), (5, 4));
        let fails = failed_files(&t);
        assert_eq!(fails.values().copied().collect::<Vec<_>>(), vec![3]);
        assert_eq!(
            project_of(
                Path::new("D:/PROJECTS"),
                Path::new("d:/projects/Demo App/src/a.rs")
            ),
            Some(("demo-app".to_string(), "src/a.rs".to_string()))
        );
        assert_eq!(
            project_of(Path::new("D:/PROJECTS"), Path::new("C:/other/a.rs")),
            None
        );
        let input = HookInput::parse(
            r#"{"session_id": "s1", "transcript_path": "x", "stop_hook_active": true}"#,
        );
        assert!(
            input.present && input.stop_hook_active && input.session_id.as_deref() == Some("s1")
        );
        assert!(!HookInput::parse("not json").present);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
