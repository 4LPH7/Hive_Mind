//! Codex record schema: field limits, handoff budgets, and input validation.

use serde::Deserialize;

pub const MAX_LINES: usize = 40;
pub const MAX_ITEM_CHARS: usize = 300;
// HAND-01/02: a handoff is a codex plus 4 keys (all 10 required); it renders 1 head line + 2 sections
pub const STATUSES: [&str; 3] = ["SUCCESS", "PARTIAL", "ERROR"];
pub const HANDOFF_MAX_CORE_ITEMS: usize = 6;
pub const MAX_PATH_CHARS: usize = 200;
pub const HANDOFF_MAX_LINES: usize = 80;
pub const SEP_TOKENS: usize = 16; // pack joiners + omitted marker

/// HAND-02 token budget for a role (the writer's role from the handoff line).
pub fn role_budget(role: &str) -> Option<usize> {
    match role {
        "implementer" => Some(1200),
        "reviewer" | "verifier" => Some(800),
        _ => None,
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Record {
    pub goal: String,
    pub outcome: String,
    pub files: Vec<String>,
    pub dead_ends: Vec<String>,
    pub invariants: Vec<String>,
    pub open_threads: Vec<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub completed_plan_items: Option<Vec<String>>,
    #[serde(default)]
    pub artifact_paths: Option<Vec<String>>,
}

/// Every char Python's str.splitlines() breaks on: one item must never forge a heading, item or handoff
/// line on read, and both mirrors must split a note identically.
pub(super) fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r'
            | '\u{0b}'
            | '\u{0c}'
            | '\u{1c}'
            | '\u{1d}'
            | '\u{1e}'
            | '\u{85}'
            | '\u{2028}'
            | '\u{2029}'
    )
}

/// Invisible format chars (bidi overrides, zero-width) that make a path display as something else.
pub(super) fn is_format_char(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}')
}

pub(super) fn check_text(name: &str, value: &str) -> Result<(), String> {
    if value.trim().is_empty() {
        return Err(format!("codex: {name} must be a non-empty string"));
    }
    if value.chars().any(is_line_break) || value.chars().count() > MAX_ITEM_CHARS {
        return Err(format!(
            "codex: {name} must be one line of at most {MAX_ITEM_CHARS} chars"
        ));
    }
    if crate::secrets::is_secret(value) {
        return Err(format!("codex: {name} looks like it contains a secret"));
    }
    Ok(())
}

/// A codex record: the 6 codex keys only.
pub fn parse(json: &str) -> Result<Record, String> {
    let rec = parse_any(json, "codex")?;
    // key presence, not Some: `"status": null` must be rejected like any extra key
    let raw: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let has_handoff_key = ["status", "role", "completed_plan_items", "artifact_paths"]
        .iter()
        .any(|k| raw.get(k).is_some());
    if has_handoff_key {
        return Err("codex: record needs exactly goal, outcome, files, dead_ends, invariants, open_threads (use hive handoff write for handoffs)".to_string());
    }
    Ok(rec)
}

/// Repo-relative path or artifact:<sha256>; a poisoned handoff must not point the receiver at ~/.ssh.
pub fn check_artifact_path(path: &str) -> Result<(), String> {
    if let Some(hex) = path.strip_prefix("artifact:") {
        if hex.len() == 64 && hex.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')) {
            return Ok(());
        }
    }
    let bad = path.chars().count() > MAX_PATH_CHARS
        || path.starts_with('/')
        || path.starts_with('\\')
        || path.starts_with('~')
        // $ and % would expand to a path outside the repo
        || path.chars().any(|c| {
            (c as u32) < 0x20 || c == '\u{7f}' || "<>\"|?*:$%".contains(c) || is_format_char(c)
        })
        || path.split(['/', '\\']).any(|seg| seg == "..");
    if bad {
        let head: String = path.chars().take(60).collect();
        return Err(format!("handoff: artifact path {head:?} must be repo-relative (no .., ~, $, %, drive, leading /) or artifact:<sha256>, at most {MAX_PATH_CHARS} chars"));
    }
    Ok(())
}

/// A handoff record: all 10 keys, enum, cap and path checks.
pub fn parse_handoff(json: &str) -> Result<Record, String> {
    let rec = parse_any(json, "handoff")?;
    let (Some(status), Some(role), Some(done), Some(paths)) = (
        &rec.status,
        &rec.role,
        &rec.completed_plan_items,
        &rec.artifact_paths,
    ) else {
        return Err("handoff: record needs exactly goal, outcome, files, dead_ends, invariants, open_threads, status, role, completed_plan_items, artifact_paths".to_string());
    };
    check_text("status", status)?;
    check_text("role", role)?;
    for (name, list) in [("completed_plan_items", done), ("artifact_paths", paths)] {
        for item in list {
            check_text(name, item)?;
        }
    }
    if !STATUSES.contains(&status.as_str()) {
        return Err(format!(
            "handoff: status must be one of {}",
            STATUSES.join(", ")
        ));
    }
    if role_budget(role).is_none() {
        return Err("handoff: role must be one of implementer, reviewer, verifier".to_string());
    }
    for (name, n) in [
        ("dead_ends", rec.dead_ends.len()),
        ("artifact_paths", paths.len()),
    ] {
        if n > HANDOFF_MAX_CORE_ITEMS {
            return Err(format!(
                "handoff: at most {HANDOFF_MAX_CORE_ITEMS} {name} (they are never truncated)"
            ));
        }
    }
    for p in paths {
        check_artifact_path(p)?;
    }
    Ok(rec)
}

pub(super) fn parse_any(json: &str, kind: &str) -> Result<Record, String> {
    let rec: Record = serde_json::from_str(json).map_err(|e| format!("{kind}: bad record: {e}"))?;
    check_text("goal", &rec.goal)?;
    check_text("outcome", &rec.outcome)?;
    for (name, list) in [
        ("files", &rec.files),
        ("dead_ends", &rec.dead_ends),
        ("invariants", &rec.invariants),
        ("open_threads", &rec.open_threads),
    ] {
        for item in list {
            check_text(name, item)?;
        }
    }
    Ok(rec)
}
