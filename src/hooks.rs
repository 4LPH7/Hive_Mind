//! Agent session hooks (Claude Code / Codex `SessionStart`, `PostToolUse` and `Stop`). The hook's stdin JSON carries the
//! client's cwd, session id and transcript path; a hook never fails the session.
//!
//! - start: inject the top playbook lessons for the cwd's project into the session.
//! - tool: note one tool call for `stop`. Only for a client whose transcript has no documented format: Codex says that
//!   hooks should not rely on it. Claude Code's transcript has all this already.
//! - stop: leave HOT_FILE traces for files this session keeps failing on (TRACE-05), and once 25+ tool calls
//!   with at least one edit have run since the last checkpoint, block the stop with a request to run the
//!   `hive-ace` skill. With HIVE_SNAPSHOT=1 it first commits the vault notes this session wrote (`hive snapshot`).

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
    pub last_assistant_message: Option<String>,
    /// Only Codex sends one.
    pub turn_id: Option<String>,
    pub tool_name: Option<String>,
    pub tool_input: Value,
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
            last_assistant_message: s("last_assistant_message"),
            turn_id: s("turn_id"),
            tool_name: s("tool_name"),
            tool_input: m.get("tool_input").cloned().unwrap_or_default(),
            present: true,
        }
    }

    /// PROV-01: the client's own session id and agent become the provenance of every ledger record.
    fn set_provenance(&self) {
        let agent = self
            .transcript_path
            .as_deref()
            .and_then(crate::ledger::agent_from_hint)
            .or_else(|| self.turn_id.as_ref().map(|_| "codex".to_string()));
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
    // the stderr hint from `preflight` never reaches a hook user, so the agent relays it
    let legacy_base = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from);
    let hint = crate::common::legacy_ledger_notice(&cfg.ledger, legacy_base.as_deref())
        .map(|h| h + "\n")
        .unwrap_or_default();
    let news = crate::update::tell(cfg).map(|n| format!("{n} Tell the user once.\n"));
    let hint = hint + &news.unwrap_or_default();
    let unread = ace::left_out(&cfg.vault, &scopes);
    let unread = unread
        .iter()
        .map(|e| format!("(lessons missing here: {e})\n"));
    let hint = hint + &unread.collect::<String>();
    if rows.is_empty() {
        return (!hint.is_empty()).then(|| session_context(input, hint));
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
        "{hint}Hive playbook (ACE). Apply what fits; note the ids you relied on. After substantial work run the `hive-ace` skill to tag them and add new lessons.\n{}",
        crate::common::frame_vault_text("playbooks", &ace::format_rows(&rows))
    );
    Some(session_context(input, text))
}

/// `text` as SessionStart context: hook JSON when a client piped hook input, else plain text (a manual run).
pub fn session_context(input: &HookInput, text: String) -> String {
    if input.present {
        serde_json::json!({"hookSpecificOutput": {"hookEventName": "SessionStart", "additionalContext": text}})
            .to_string()
    } else {
        text
    }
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

/// Bullet ids (`str-00004`) in a text.
fn ids_in(text: &str) -> impl Iterator<Item = String> + '_ {
    static ID: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\b[a-z]{3}-\d{5}\b").unwrap());
    ID.find_iter(text).map(|m| m.as_str().to_string())
}

/// Bullet ids in the assistant's own text blocks. Hook context, tool results, user turns and
/// thinking also carry injected ids, so they never count as a cite.
pub fn cited_ids(transcript: &Path) -> std::collections::BTreeSet<String> {
    let Ok(text) = std::fs::read_to_string(transcript) else {
        return Default::default();
    };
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
        .flat_map(|t| ids_in(&t).collect::<Vec<_>>())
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

static ACE_APPLY: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r#"\bhive(?:\.exe)?["']?\s+ace\s+apply\s+([A-Za-z0-9._-]+)"#).unwrap()
});

static PATCHED: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"(?m)^\*\*\* (?:Add File|Update File|Delete File|Move to): (.+)$").unwrap()
});

/// A tool log is of no use once its session is over, and nobody says when that is.
const TOOL_LOG_KEEP: std::time::Duration = std::time::Duration::from_secs(7 * 86400);

/// Where `tool` notes the calls of a session. The name is a hash, since the id comes from outside.
fn tool_log(cfg: &HiveConfig, session: &str) -> PathBuf {
    let name = format!("{}.jsonl", &crate::common::sha256(session.as_bytes())[..32]);
    state_path(cfg).with_file_name("ace-tools").join(name)
}

/// PostToolUse: one line for one call, in the form of Claude Code's transcript, which `stop` reads anyway. It holds which
/// tool ran, which files a patch touched and which playbook `hive ace apply` wrote, never the patch or the command.
pub fn tool(cfg: &HiveConfig, input: &HookInput) -> std::io::Result<()> {
    use std::io::Write;
    let (Some(session), Some(name)) = (&input.session_id, &input.tool_name) else {
        return Ok(());
    };
    let text = |key: &str| input.tool_input.get(key).and_then(Value::as_str);
    let command = text("command").unwrap_or_default();
    let cwd = Path::new(input.cwd.as_deref().unwrap_or_default());
    let edit = |file: &str| serde_json::json!({"type": "tool_use", "name": "Edit", "input": {"file_path": cwd.join(file)}});
    let mut calls: Vec<Value> = if name == "apply_patch" {
        let files = PATCHED.captures_iter(command);
        files.map(|c| edit(c[1].trim_end())).collect()
    } else if EDIT_TOOLS.contains(&name.as_str()) {
        text("file_path").map(edit).into_iter().collect()
    } else {
        Vec::new()
    };
    if calls.is_empty() {
        let applied = ACE_APPLY.captures_iter(command);
        let applied: Vec<String> = applied
            .map(|c| format!("hive ace apply {}", &c[1]))
            .collect();
        let input = serde_json::json!({"command": applied.join("; ")});
        calls.push(serde_json::json!({"type": "tool_use", "name": name, "input": input}));
    }

    let log = tool_log(cfg, session);
    if let (false, Some(dir)) = (log.exists(), log.parent()) {
        std::fs::create_dir_all(dir)?;
        for old in std::fs::read_dir(dir)?.flatten() {
            let changed = old.metadata().and_then(|m| m.modified()).ok();
            let age = changed.and_then(|t| t.elapsed().ok());
            if age.is_some_and(|a| a > TOOL_LOG_KEEP) {
                let _ = std::fs::remove_file(old.path());
            }
        }
    }
    // calls can run side by side; one short write in append mode stays one line
    let line = format!("{}\n", serde_json::json!({"message": {"content": calls}}));
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)?;
    log.write_all(line.as_bytes())
}

/// Vault files this session wrote: successful Write/Edit/MultiEdit/NotebookEdit and lean-ctx ctx_patch/ctx_edit
/// calls, plus the playbook and its `.meta.jsonl` sidecar for every `hive ace apply <scope>` shell call.
/// A tool call whose result is an error wrote nothing, so it is skipped. A relative path is resolved against
/// the session's `cwd` (dropped without one), never against the vault: `AGENTS.md` edited in a repo is not
/// the vault's `AGENTS.md`.
pub fn vault_writes(transcript: &Path, vault: &Path, cwd: Option<&Path>) -> Vec<PathBuf> {
    let items = tool_items(transcript);
    let str_of = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let failed: std::collections::HashSet<String> = items
        .iter()
        .filter(|i| i.get("is_error").and_then(Value::as_bool) == Some(true))
        .filter_map(|i| str_of(i, "tool_use_id"))
        .collect();
    let mut out = std::collections::BTreeSet::new();
    for item in items
        .iter()
        .filter(|i| i.get("type").and_then(Value::as_str) == Some("tool_use"))
        .filter(|i| str_of(i, "id").is_none_or(|id| !failed.contains(&id)))
    {
        let name = str_of(item, "name").unwrap_or_default();
        let input = item.get("input").cloned().unwrap_or(Value::Null);
        let file = if EDIT_TOOLS.contains(&name.as_str()) {
            str_of(&input, "file_path").or_else(|| str_of(&input, "notebook_path"))
        } else if name.ends_with("ctx_patch") || name.ends_with("ctx_edit") {
            str_of(&input, "path")
        } else {
            None
        };
        let file = file.filter(|f| !f.is_empty()).map(PathBuf::from);
        out.extend(file.and_then(|f| match cwd {
            _ if f.is_absolute() => Some(f),
            Some(c) => Some(c.join(f)),
            None => None,
        }));
        let command = str_of(&input, "command").unwrap_or_default();
        for cap in ACE_APPLY.captures_iter(&command) {
            if let Ok(p) = ace::scope_path(vault, &cap[1]) {
                out.insert(crate::quorum::meta_path(&p));
                out.insert(p);
            }
        }
    }
    out.into_iter()
        .filter(|p| crate::snapshot::vault_rel(vault, p).is_some())
        .collect()
}

/// HIVE_SNAPSHOT=1: commit the vault notes this session wrote (and only those). Never fails the hook.
fn snapshot_session(cfg: &HiveConfig, input: &HookInput, transcript: &Path) {
    if std::env::var("HIVE_SNAPSHOT").as_deref() != Ok("1") {
        return;
    }
    let cwd = input.cwd.as_deref().map(Path::new);
    let paths = vault_writes(transcript, &cfg.vault, cwd);
    if paths.is_empty() {
        return;
    }
    match crate::snapshot::snapshot(&cfg.vault, &paths) {
        Ok(msg) => eprintln!("{msg}"),
        Err(e) => eprintln!("snapshot skipped: {e}"),
    }
}

fn state_path(cfg: &HiveConfig) -> PathBuf {
    std::env::var("HIVE_ACE_STATE")
        .ok()
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| cfg.db.with_file_name("ace-state.json"))
}

/// Per session: tool calls at the last checkpoint and when it was taken (unix seconds).
type StopState = BTreeMap<String, (u64, i64)>;

/// Reads `{session: [tools, ts]}`; a pre-2.12.0 `{session: tools}` entry reads as taken at time 0 (oldest).
fn load_state(path: &Path) -> StopState {
    let raw: BTreeMap<String, Value> = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    raw.into_iter()
        .filter_map(|(k, v)| match &v {
            Value::Number(n) => Some((k, (n.as_u64()?, 0))),
            Value::Array(a) => Some((k, (a.first()?.as_u64()?, a.get(1)?.as_i64()?))),
            _ => None,
        })
        .collect()
}

/// Keep the STATE_KEEP most recent sessions. Evicting by key dropped whichever session id sorted first,
/// possibly the active one, which then got a second checkpoint.
fn evict_oldest(state: &mut StopState) {
    while state.len() > STATE_KEEP {
        let Some(oldest) = state
            .iter()
            .min_by_key(|(_, e)| e.1)
            .map(|(k, _)| k.clone())
        else {
            return;
        };
        state.remove(&oldest);
    }
}

/// Temp file + rename: concurrent Stop hooks never leave torn JSON (which read back as an empty state).
fn save_state(path: &Path, state: &StopState) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_string(state).unwrap_or_default())?;
    std::fs::rename(&tmp, path)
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
    let Some(session) = &input.session_id else {
        // a client takes JSON from this hook or nothing at all; only a person at a terminal gets a line
        return (!input.present).then(|| format!("ace: stop hook triggered for scope '{scope}'"));
    };
    let log = Some(tool_log(cfg, session)).filter(|log| log.is_file());
    let transcript = log.or(input.transcript_path.as_ref().map(PathBuf::from));
    // ADR 0011: cites first, also on the stop that follows an ACE checkpoint, where they are most likely
    let mut ids = transcript.as_deref().map(cited_ids).unwrap_or_default();
    ids.extend(ids_in(
        input.last_assistant_message.as_deref().unwrap_or_default(),
    ));
    crate::scoring::record_cites(&cfg.ledger, &cfg.vault, session, &ids);
    let transcript = &transcript?;
    // before the early return: the second Stop (stop_hook_active) is when ACE playbook writes land;
    // after the cites, so a snapshot includes the playbook lines this Stop's credit just changed
    snapshot_session(cfg, input, transcript);
    if input.stop_hook_active || std::env::var("HIVE_ACE_DISABLE").is_ok_and(|v| !v.is_empty()) {
        return None;
    }
    if let Err(e) = emit_hot_files(cfg, transcript, session) {
        eprintln!("ace: hot-file traces skipped: {e}");
    }
    let (tools, edits) = count_tools(transcript);
    let path = state_path(cfg);
    let mut state = load_state(&path);
    let seen = state.get(session).map_or(0, |e| e.0);
    if tools.saturating_sub(seen) < STOP_TOOL_THRESHOLD || edits == 0 {
        return None;
    }
    state.insert(session.clone(), (tools, chrono::Utc::now().timestamp()));
    evict_oldest(&mut state);
    if let Err(e) = save_state(&path, &state) {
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
            &crate::ledger::resolve_agent(None),
            session,
            now,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {

    #[test]
    fn test_stop_state_evicts_oldest_and_reads_legacy() {
        let dir = std::env::temp_dir().join(format!("hive-stop-state-{}", std::process::id()));
        let path = dir.join("ace-state.json");
        let mut state: StopState = (0..STATE_KEEP)
            .map(|i| (format!("s{i:04}"), (30, 100 + i as i64)))
            .collect();
        // newest session sorts first: key-order eviction dropped exactly this one
        state.insert("a-newest".into(), (30, 10_000));
        evict_oldest(&mut state);
        assert_eq!(state.len(), STATE_KEEP);
        assert!(state.contains_key("a-newest"));
        assert!(!state.contains_key("s0000"), "the oldest goes");
        save_state(&path, &state).unwrap();
        assert_eq!(load_state(&path), state);
        std::fs::write(&path, r#"{"old": 40, "bad": "x"}"#).unwrap();
        assert_eq!(
            load_state(&path),
            StopState::from([("old".into(), (40, 0))])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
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

    #[test]
    fn test_vault_writes_from_transcript() {
        let dir = std::env::temp_dir().join(format!("hive-hooks-vw-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let vault = dir.join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let v = |rel: &str| vault.join(rel).to_string_lossy().to_string();
        let use_ = |id: &str, name: &str, input: Value| {
            line(serde_json::json!({"type": "tool_use", "id": id, "name": name, "input": input}))
        };
        let lines = [
            use_(
                "1",
                "Write",
                serde_json::json!({"file_path": v("inbox/a.md")}),
            ),
            use_(
                "2",
                "Edit",
                serde_json::json!({"file_path": v("inbox/failed.md")}),
            ),
            line(
                serde_json::json!({"type": "tool_result", "tool_use_id": "2", "is_error": true, "content": "x"}),
            ),
            use_(
                "3",
                "mcp__lean-ctx__ctx_patch",
                serde_json::json!({"path": v("projects/p/_memory.md")}),
            ),
            use_(
                "4",
                "Write",
                serde_json::json!({"file_path": dir.join("elsewhere.md")}),
            ),
            use_(
                "5",
                "Edit",
                serde_json::json!({"file_path": v(".obsidian/graph.json")}),
            ),
            use_(
                "6",
                "Bash",
                serde_json::json!({"command": "hive ace apply demo ops.json"}),
            ),
            use_(
                "7",
                "Bash",
                serde_json::json!({"command": "echo ace apply other"}),
            ),
            use_(
                "8",
                "Read",
                serde_json::json!({"file_path": v("journal/x.md")}),
            ),
            // relative to the session's repo cwd, not to the vault
            use_(
                "9",
                "mcp__lean-ctx__ctx_edit",
                serde_json::json!({"path": "AGENTS.md"}),
            ),
        ];
        let t = dir.join("t.jsonl");
        std::fs::write(&t, lines.join("\n")).unwrap();
        let repo = dir.join("repo");
        assert!(!vault_writes(&t, &vault, None)
            .iter()
            .any(|p| p.ends_with("AGENTS.md")));
        let mut got: Vec<String> = vault_writes(&t, &vault, Some(&repo))
            .iter()
            .filter_map(|p| crate::snapshot::vault_rel(&vault, p))
            .collect();
        got.sort();
        assert_eq!(
            got,
            vec![
                "inbox/a.md",
                "projects/demo/playbook.md",
                "projects/demo/playbook.meta.jsonl",
                "projects/p/_memory.md",
            ]
        );
        let _ = std::fs::remove_dir_all(&dir);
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
