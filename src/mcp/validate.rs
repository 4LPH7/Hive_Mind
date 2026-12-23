//! Argument validation and bounds for MCP tool calls.

use crate::index::MAX_SEARCH_LIMIT;
use serde_json::Value;

/// Max chars of free text (task, query) an MCP caller may send.
pub const MAX_TEXT_CHARS: usize = 4000;
/// Max chars of an identifier (project, handoff id, search scope).
pub const MAX_ID_CHARS: usize = 128;
/// Max chars of an argument that may hold a path or a URL.
pub const MAX_PATH_CHARS: usize = 1024;
/// Max chars of a proposed note and of its title.
pub const MAX_NOTE_CHARS: usize = 8000;
pub const MAX_TITLE_CHARS: usize = 120;
/// Smallest `budget` accepted; values are then clamped to MIN_BUDGET..=MAX_BUDGET.
pub const MIN_BUDGET_ARG: i64 = 0;
pub const MIN_BUDGET: usize = 100;
pub const MAX_BUDGET: usize = 20_000;
pub const DEFAULT_BUDGET: usize = 1500;
/// Smallest `limit` accepted; larger values are clamped to MAX_SEARCH_LIMIT.
pub const MIN_LIMIT: i64 = 1;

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

/// Most `rewrites` one hive_search call may carry (the query is the fourth phrasing).
pub const MAX_REWRITES: usize = crate::fusion::MAX_QUERIES - 1;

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

/// Checks the arguments of a tool against its own schema in `tool_list`, so the two cannot disagree. Large integers pass:
/// callers clamp them.
pub fn validate_tool_args(name: &str, args: &Value) -> Result<(), String> {
    let tools = super::tool_list();
    let tool = tools
        .as_array()
        .into_iter()
        .flatten()
        .find(|t| t["name"] == name);
    let schema = &tool.ok_or_else(|| format!("unknown tool {name:?}"))?["inputSchema"];
    let given = args.as_object().ok_or_else(|| {
        let got = if args.is_null() { "null" } else { "non-object" };
        format!("arguments must be a JSON object, got {got}")
    })?;
    let required = schema["required"].as_array().into_iter().flatten();
    for key in required.filter_map(Value::as_str) {
        if given.get(key).is_none_or(Value::is_null) {
            return Err(format!("missing required argument '{key}'"));
        }
    }
    for (key, value) in given {
        match schema["properties"].get(key) {
            Some(rule) => check(key, value, rule)?,
            None => {
                let known = schema["properties"].as_object();
                let known: Vec<&String> = known.into_iter().flat_map(|p| p.keys()).collect();
                return Err(format!("unexpected argument {key:?}; allowed: {known:?}"));
            }
        }
    }
    Ok(())
}

/// One value against its part of a schema: the keywords that `tool_list` uses.
fn check(key: &str, v: &Value, rule: &Value) -> Result<(), String> {
    let limit = |keyword: &str| rule[keyword].as_u64().and_then(|n| usize::try_from(n).ok());
    let over = |n: usize, max: Option<usize>| max.is_some_and(|max| n > max);
    match rule["type"].as_str() {
        Some("string") => {
            let text = v
                .as_str()
                .ok_or_else(|| format!("argument '{key}' must be string"))?;
            let (n, max) = (text.chars().count(), limit("maxLength"));
            if over(n, max) {
                return Err(format!(
                    "argument '{key}' is {n} chars; max {}",
                    max.unwrap_or(0)
                ));
            }
            match rule["enum"].as_array() {
                Some(allowed) if !allowed.contains(v) => Err(format!(
                    "argument '{key}' must be one of {}, got {v}",
                    rule["enum"]
                )),
                _ => Ok(()),
            }
        }
        Some("integer") => match rule["minimum"].as_i64() {
            _ if !v.is_i64() && !v.is_u64() => Err(format!("argument '{key}' must be integer")),
            Some(min) if v.as_i64().is_some_and(|n| n < min) => {
                Err(format!("argument '{key}' must be >= {min}, got {v}"))
            }
            _ => Ok(()),
        },
        Some("array") => {
            let list = || format!("argument '{key}' must be an array");
            let items = v.as_array().ok_or_else(list)?;
            let (n, max) = (items.len(), limit("maxItems"));
            if over(n, max) {
                return Err(format!(
                    "argument '{key}' has {n} items; max {}",
                    max.unwrap_or(0)
                ));
            }
            let one = format!("{key}[]");
            items
                .iter()
                .try_for_each(|i| check(&one, i, &rule["items"]))
        }
        _ => Ok(()),
    }
}
