//! Vault hygiene checks behind `hive lint` (Phase 4). Every check here is a pure helper over the paths and
//! text it needs, so tests run on a synthetic vault. New checks start as WARN; they move to ERROR after triage.

use crate::lint::Finding;
use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

/// Agent notes updated on or after this date without `source:` are ERROR; older ones are WARN (legacy).
pub const SOURCE_ERROR_FROM: &str = "2026-11-23";
pub const SOURCED_PREFIXES: &[&str] = &["projects/", "inbox/"];

static SHA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b[0-9a-f]{7,40}\b").unwrap());
static TRACEABLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix) https?:// | \[\[ | [\w.-]+[/\\][\w.-]
        | \b[\w-]+\.(md|rs|py|ts|js|json|jsonl|toml|ya?ml|txt|cs|ps1)\b
        | \b(session|run)[\s:=\#-]*[\w-]{4,}
        | \b[0-9a-f]{8}-[0-9a-f]{4}-",
    )
    .unwrap()
});

pub fn finding(severity: &str, code: &str, path: &str, message: String) -> Finding {
    Finding {
        severity: severity.to_string(),
        code: code.to_string(),
        path: path.to_string(),
        message,
    }
}

/// Commit shas cited in `text`: 7-40 hex chars with at least one a-f letter (so `1234567` is not a sha).
pub fn shas_in(text: &str) -> Vec<String> {
    SHA.find_iter(text)
        .map(|m| m.as_str().to_lowercase())
        .filter(|s| s.chars().any(|c| c.is_ascii_alphabetic()))
        .collect()
}

/// True when a `source:` value can be traced: a commit sha, a URL, a vault or repo path, a session or run id,
/// or the honest `unknown-legacy`.
pub fn source_verifiable(source: &str) -> bool {
    let s = source.trim();
    s == "unknown-legacy" || !shas_in(s).is_empty() || TRACEABLE.is_match(s)
}

/// `source:` rule for agent notes under projects/ and inbox/ (playbooks are exempt).
pub fn check_source(rel: &str, meta: &HashMap<String, String>) -> Vec<Finding> {
    let by_agent = meta
        .get("agent")
        .is_some_and(|a| !a.is_empty() && a != "user");
    if !by_agent
        || !SOURCED_PREFIXES.iter().any(|p| rel.starts_with(p))
        || rel.ends_with("/playbook.md")
    {
        return Vec::new();
    }
    let source = meta.get("source").map(|s| s.trim()).unwrap_or("");
    if source.is_empty() {
        let updated = meta.get("updated").map(String::as_str).unwrap_or("");
        let (sev, why) = if updated >= SOURCE_ERROR_FROM {
            (
                "ERROR",
                format!("updated {updated}, on or after {SOURCE_ERROR_FROM}"),
            )
        } else {
            (
                "WARN",
                format!("legacy note (updated {updated:?}); backfill a source or `unknown-legacy`"),
            )
        };
        return vec![finding(
            sev,
            "source-missing",
            rel,
            format!("source: required on agent notes: {why}"),
        )];
    }
    if !source_verifiable(source) {
        return vec![finding(
            "WARN",
            "source-unverifiable",
            rel,
            format!("source {source:?} has no sha, URL, path, session/run id or `unknown-legacy`"),
        )];
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn codes(f: &[Finding]) -> Vec<(String, String)> {
        f.iter()
            .map(|f| (f.severity.clone(), f.code.clone()))
            .collect()
    }

    #[test]
    fn test_source_rule_severity_and_format() {
        let p = "projects/demo/adrs/0001-x.md";
        let new = meta(&[("agent", "claude"), ("updated", "2026-11-30")]);
        let old = meta(&[("agent", "claude"), ("updated", "2026-10-01")]);
        let undated = meta(&[("agent", "codex")]);
        let user = meta(&[("agent", "user"), ("updated", "2026-11-30")]);
        let err = vec![("ERROR".to_string(), "source-missing".to_string())];
        let warn = vec![("WARN".to_string(), "source-missing".to_string())];
        assert_eq!(codes(&check_source(p, &new)), err);
        assert_eq!(codes(&check_source(p, &old)), warn);
        assert_eq!(codes(&check_source(p, &undated)), warn);
        assert!(check_source(p, &user).is_empty());
        assert!(check_source("projects/demo/playbook.md", &new).is_empty());
        assert!(check_source("journal/2026-11-30.md", &new).is_empty());

        for good in [
            "commit 9cca895",
            "https://example.com/x",
            "src/lint.rs",
            "[[some-note]]",
            "session 3b57783b",
            "unknown-legacy",
            "README.md",
        ] {
            let m = meta(&[
                ("agent", "claude"),
                ("updated", "2026-11-30"),
                ("source", good),
            ]);
            assert!(check_source(p, &m).is_empty(), "{good}");
        }
        for bad in ["memory", "1234567", "the user told me"] {
            let m = meta(&[
                ("agent", "claude"),
                ("updated", "2026-11-30"),
                ("source", bad),
            ]);
            assert_eq!(
                codes(&check_source(p, &m)),
                vec![("WARN".to_string(), "source-unverifiable".to_string())],
                "{bad}"
            );
        }
    }
}
