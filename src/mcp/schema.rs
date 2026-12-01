//! MCP tool descriptors (`tools/list`) and protocol constants.

use super::validate::{
    DEFAULT_BUDGET, MAX_BUDGET, MAX_ID_CHARS, MAX_PATH_CHARS, MAX_TEXT_CHARS, MIN_BUDGET,
    MIN_BUDGET_ARG, MIN_LIMIT,
};
use crate::index::MAX_SEARCH_LIMIT;
use serde_json::{json, Value};

pub const SERVER_NAME: &str = "hive";
pub const SERVER_VERSION: &str = "1.2.0";
pub const MODERN_VERSIONS: &[&str] = &["2026-07-28"];
pub const LEGACY_VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
pub const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
pub const INSTRUCTIONS: &str =
    "Shared memory for all coding agents (Obsidian vault + graphify graphs). Read-only. \
    Call hive_context at the start of a task, hive_search before asking the user for context, \
    hive_graph for code structure. Write memory as Markdown files following the vault's AGENTS.md.";

pub fn tool_list() -> Value {
    let read_only = json!({
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false
    });
    let detail_prop = json!({"type": "string", "enum": ["concise", "detailed"],
        "description": "concise (default): ids, file:line, one line each; detailed: full"});
    // Every bound below is one validate.rs enforces; values it clamps instead are named in the description.
    let limit_prop = |default: usize| {
        json!({"type": "integer", "minimum": MIN_LIMIT,
            "description": format!("Max results (default {default}, clamped to {MAX_SEARCH_LIMIT})")})
    };

    let tools = vec![
        json!({
            "name": "hive_context",
            "description": "Call first on any task. Token-budgeted memory pack for a project: its active-work row, _memory.md, ADR list and, if a task is given, matching vault notes and ranked code-graph symbols.",
            "inputSchema": {
                "type": "object",
                "required": ["project"],
                "properties": {
                    "project": {"type": "string", "maxLength": MAX_ID_CHARS, "description": "Project slug: folder name under projects root, lowercased, spaces to hyphens"},
                    "task": {"type": "string", "maxLength": MAX_TEXT_CHARS, "description": "What you are about to do (optional, improves ranking)"},
                    "budget": {"type": "integer", "minimum": MIN_BUDGET_ARG,
                        "description": format!("Max tokens (default {DEFAULT_BUDGET}), clamped to {MIN_BUDGET}..{MAX_BUDGET}")},
                    "handoff": {"type": "string", "maxLength": MAX_ID_CHARS, "description": "Handoff id from `hive handoff write`; returns only that envelope"}
                },
                "additionalProperties": false
            },
            "annotations": read_only,
            "_meta": {"anthropic/alwaysLoad": true}
        }),
        json!({
            "name": "hive_search",
            "description": "BM25 search over vault notes. Default scope is project-isolated ('project'); use scope='all' for cross-project.",
            "inputSchema": {
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": {"type": "string", "maxLength": MAX_TEXT_CHARS, "description": "Keywords"},
                    "project": {"type": "string", "maxLength": MAX_ID_CHARS, "description": "Project slug to filter/boost (optional)"},
                    "scope": {"type": "string", "maxLength": MAX_ID_CHARS, "description": "'project' (default, project + global) or 'all' (cross-project)"},
                    "limit": limit_prop(8),
                    "detail": detail_prop
                },
                "additionalProperties": false
            },
            "annotations": read_only
        }),
        json!({
            "name": "hive_graph",
            "description": "Ranked code-graph neighbourhood from graphify (Personalized PageRank with hub dampening): symbols with file:line, edges between them, related vault notes, and graph staleness.",
            "inputSchema": {
                "type": "object",
                "required": ["repo", "query"],
                "properties": {
                    "repo": {"type": "string", "maxLength": MAX_PATH_CHARS, "description": "Repo folder name or slug under projects root, or a path"},
                    "query": {"type": "string", "maxLength": MAX_TEXT_CHARS, "description": "Symbol names or keywords"},
                    "limit": limit_prop(15),
                    "detail": detail_prop
                },
                "additionalProperties": false
            },
            "annotations": read_only
        }),
        json!({
            "name": "hive_status",
            "description": "Index size per project and freshness of each repo's code graph.",
            "inputSchema": {
                "type": "object",
                "required": [],
                "properties": {},
                "additionalProperties": false
            },
            "annotations": read_only
        }),
        json!({
            "name": "hive_lint",
            "description": "Vault health against AGENTS.md rules: frontmatter, line caps, broken links, stale memory, superseded ADRs without successor, ambiguous names, orphans. Run before session end after writing notes.",
            "inputSchema": {
                "type": "object",
                "required": [],
                "properties": {"detail": detail_prop},
                "additionalProperties": false
            },
            "annotations": read_only
        }),
        json!({
            "name": "hive_skill",
            "description": "Best installed skill for a task. Local only; remote search and install are CLI-only (hive skill).",
            "inputSchema": {
                "type": "object",
                "required": ["task"],
                "properties": {
                    "task": {"type": "string", "maxLength": MAX_TEXT_CHARS, "description": "Task or prompt"},
                    "auto_install": {"type": "boolean", "enum": [false], "description": "Only false"},
                    "scope": {"type": "string", "enum": ["local"], "description": "Only 'local'"}
                },
                "additionalProperties": false
            },
            "annotations": read_only
        }),
    ];

    json!(tools)
}
