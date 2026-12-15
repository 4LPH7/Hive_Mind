//! Argument validation and bounds for MCP tool calls.

use crate::index::MAX_SEARCH_LIMIT;
use serde_json::Value;

/// hive_skill never installs: installing runs third-party code that hive cannot audit first.
const MCP_NO_INSTALL: &str = "auto_install:true is not supported; hive only lists remote \
    candidates (run hive skill \"<task>\" --scope all in a terminal) and never installs them";
/// Remote discovery spawns npx, so MCP hive_skill is local-only.
const MCP_LOCAL_ONLY: &str = "scope over MCP accepts only \"local\"; \
    for remote skills run hive skill with --scope all in a terminal";

/// Max chars of free text (task, query) an MCP caller may send.
pub const MAX_TEXT_CHARS: usize = 4000;
/// Max chars of an identifier (project, handoff id, search scope).
pub const MAX_ID_CHARS: usize = 128;
/// Max chars of hive_graph `repo`, which may be a path.
pub const MAX_PATH_CHARS: usize = 1024;
/// Smallest `budget` accepted; values are then clamped to MIN_BUDGET..=MAX_BUDGET.
pub const MIN_BUDGET_ARG: i64 = 0;
pub const MIN_BUDGET: usize = 100;
pub const MAX_BUDGET: usize = 20_000;
pub const DEFAULT_BUDGET: usize = 1500;
/// Smallest `limit` accepted; larger values are clamped to MAX_SEARCH_LIMIT.
pub const MIN_LIMIT: i64 = 1;

/// DETAIL-01: MCP responses of hive_search/graph/lint default to concise; tool_* and the CLI stay detailed.
pub(crate) fn check_detail(v: &Value) -> Result<(), String> {
    match v.as_str() {
        Some("concise" | "detailed") => Ok(()),
        _ => Err(format!(
            "argument 'detail' must be one of [\"concise\", \"detailed\"], got {v}"
        )),
    }
}

/// hive_graph `mode`: the neighbourhood of a query (default) or the repo's architecture overview.
pub(crate) fn check_graph_mode(v: &Value) -> Result<(), String> {
    match v.as_str() {
        Some("neighbourhood" | "architecture") => Ok(()),
        _ => Err(format!(
            "argument 'mode' must be one of [\"neighbourhood\", \"architecture\"], got {v}"
        )),
    }
}

/// `detail` from MCP args; concise unless the caller asks for detailed.
pub(crate) fn is_concise(args: &Value) -> bool {
    args.get("detail").and_then(|v| v.as_str()) != Some("detailed")
}

/// hive_context `budget`, clamped to MIN_BUDGET..=MAX_BUDGET (never an error for large values).
pub fn budget_arg(args: &Value) -> usize {
    args.get("budget")
        .and_then(|v| v.as_u64())
        .map_or(DEFAULT_BUDGET, |b| usize::try_from(b).unwrap_or(usize::MAX))
        .clamp(MIN_BUDGET, MAX_BUDGET)
}

/// `limit` for search/graph, capped at MAX_SEARCH_LIMIT.
pub fn limit_arg(args: &Value, default: usize) -> usize {
    args.get("limit")
        .and_then(|v| v.as_u64())
        .map_or(default, |l| usize::try_from(l).unwrap_or(usize::MAX))
        .min(MAX_SEARCH_LIMIT)
}

fn check_str(k: &str, v: &Value, max: usize) -> Result<(), String> {
    let s = v
        .as_str()
        .ok_or_else(|| format!("argument '{k}' must be string"))?;
    let n = s.chars().count();
    if n > max {
        return Err(format!("argument '{k}' is {n} chars; max {max}"));
    }
    Ok(())
}

/// Most `rewrites` one hive_search call may carry (the query is the fourth phrasing).
pub const MAX_REWRITES: usize = crate::fusion::MAX_QUERIES - 1;

/// hive_search `rewrites`: up to MAX_REWRITES strings, each within MAX_TEXT_CHARS.
fn check_rewrites(v: &Value) -> Result<(), String> {
    let items = v
        .as_array()
        .ok_or_else(|| "argument 'rewrites' must be an array of strings".to_string())?;
    if items.len() > MAX_REWRITES {
        return Err(format!(
            "argument 'rewrites' has {} items; max {MAX_REWRITES}",
            items.len()
        ));
    }
    items
        .iter()
        .try_for_each(|s| check_str("rewrites[]", s, MAX_TEXT_CHARS))
}

/// hive_search `rewrites` from validated MCP args (empty when absent).
pub fn rewrites_arg(args: &Value) -> Vec<String> {
    args.get("rewrites")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|s| s.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// An integer >= `min`. There is no upper bound: callers clamp large values.
fn check_int(k: &str, v: &Value, min: i64) -> Result<(), String> {
    if !v.is_i64() && !v.is_u64() {
        return Err(format!("argument '{k}' must be integer"));
    }
    if v.as_i64().is_some_and(|n| n < min) {
        return Err(format!("argument '{k}' must be >= {min}, got {v}"));
    }
    Ok(())
}

pub fn validate_tool_args(name: &str, args: &Value) -> Result<(), String> {
    let obj = args.as_object().ok_or_else(|| {
        format!(
            "arguments must be a JSON object, got {}",
            if args.is_null() { "null" } else { "non-object" }
        )
    })?;

    match name {
        "hive_context" => {
            if !obj.contains_key("project") || obj["project"].is_null() {
                return Err("missing required argument 'project'".to_string());
            }
            for (k, v) in obj {
                match k.as_str() {
                    "project" | "handoff" => check_str(k, v, MAX_ID_CHARS)?,
                    "task" => check_str(k, v, MAX_TEXT_CHARS)?,
                    "budget" => check_int(k, v, MIN_BUDGET_ARG)?,
                    "rewrites" => check_rewrites(v)?,
                    other => {
                        return Err(format!(
                            "unexpected argument {:?}; allowed: [\"budget\", \"handoff\", \"project\", \"rewrites\", \"task\"]",
                            other
                        ));
                    }
                }
            }
        }
        "hive_search" => {
            if !obj.contains_key("query") || obj["query"].is_null() {
                return Err("missing required argument 'query'".to_string());
            }
            for (k, v) in obj {
                match k.as_str() {
                    "query" => check_str(k, v, MAX_TEXT_CHARS)?,
                    "project" | "scope" => check_str(k, v, MAX_ID_CHARS)?,
                    "limit" => check_int(k, v, MIN_LIMIT)?,
                    "detail" => check_detail(v)?,
                    "rewrites" => check_rewrites(v)?,
                    other => {
                        return Err(format!(
                            "unexpected argument {:?}; allowed: [\"detail\", \"limit\", \"project\", \"query\", \"rewrites\", \"scope\"]",
                            other
                        ));
                    }
                }
            }
        }
        "hive_graph" => {
            if !obj.contains_key("repo") || obj["repo"].is_null() {
                return Err("missing required argument 'repo'".to_string());
            }
            let architecture = obj.get("mode").and_then(Value::as_str) == Some("architecture");
            if !architecture && (!obj.contains_key("query") || obj["query"].is_null()) {
                return Err("missing required argument 'query'".to_string());
            }
            for (k, v) in obj {
                match k.as_str() {
                    "repo" => check_str(k, v, MAX_PATH_CHARS)?,
                    "query" => check_str(k, v, MAX_TEXT_CHARS)?,
                    "limit" => check_int(k, v, MIN_LIMIT)?,
                    "detail" => check_detail(v)?,
                    "mode" => check_graph_mode(v)?,
                    other => {
                        return Err(format!(
                            "unexpected argument {:?}; allowed: [\"detail\", \"limit\", \"mode\", \"query\", \"repo\"]",
                            other
                        ));
                    }
                }
            }
        }
        "hive_status" => {
            if let Some(first_key) = obj.keys().next() {
                return Err(format!("unexpected argument {:?}; allowed: []", first_key));
            }
        }
        "hive_lint" => {
            for (k, v) in obj {
                match k.as_str() {
                    "detail" => check_detail(v)?,
                    other => {
                        return Err(format!(
                            "unexpected argument {:?}; allowed: [\"detail\"]",
                            other
                        ))
                    }
                }
            }
        }
        "hive_skill" => {
            if !obj.contains_key("task") || obj["task"].is_null() {
                return Err("missing required argument 'task'".to_string());
            }
            for (k, v) in obj {
                match k.as_str() {
                    "task" => check_str(k, v, MAX_TEXT_CHARS)?,
                    "auto_install" => match v.as_bool() {
                        Some(false) => {}
                        Some(true) => return Err(MCP_NO_INSTALL.to_string()),
                        None => return Err("argument 'auto_install' must be boolean".to_string()),
                    },
                    "scope" if v.as_str() == Some("local") => {}
                    "scope" => return Err(MCP_LOCAL_ONLY.to_string()),
                    other => {
                        return Err(format!(
                            "unexpected argument {:?}; allowed: [\"auto_install\", \"scope\", \"task\"]",
                            other
                        ));
                    }
                }
            }
        }
        other => return Err(format!("unknown tool {:?}", other)),
    }

    Ok(())
}
