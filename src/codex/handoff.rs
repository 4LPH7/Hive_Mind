//! Reading handoffs back: integrity-checked loading and the budgeted, framed handoff view.

use super::context::sections;
use super::note::{has_provenance, verify};
use super::record::{role_budget, SEP_TOKENS};
use std::path::{Path, PathBuf};

/// `YYYY-MM-DD-<8 lowercase hex>`, the stem `write` gives a note.
pub fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    b.len() == 19
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 | 10 => *c == b'-',
            0..=9 => c.is_ascii_digit(),
            _ => matches!(c, b'0'..=b'9' | b'a'..=b'f'),
        })
}

/// (goal, outcome, handoff line) from the body lines before its first section.
pub(super) fn body_head(text: &str) -> (String, String, String) {
    let text = text.replace("\r\n", "\n");
    let body = text.split_once("\n---\n").map(|(_, b)| b).unwrap_or("");
    let (mut goal, mut outcome, mut handoff) = (String::new(), String::new(), String::new());
    for line in body.lines() {
        if line.starts_with("## ") {
            break;
        }
        if let Some(g) = line.strip_prefix("# ") {
            goal = g.to_string();
        } else if let Some(o) = line.strip_prefix("outcome: ") {
            outcome = o.to_string();
        } else if let Some(h) = line.strip_prefix("handoff: ") {
            handoff = h.to_string();
        }
    }
    (goal, outcome, handoff)
}

pub(super) fn quoted(title: &str, items: &[String]) -> String {
    if items.is_empty() {
        return String::new();
    }
    let mut lines = vec![format!("> ## {title}")];
    lines.extend(items.iter().map(|x| format!("> - {x}")));
    lines.join("\n")
}

/// (vault-relative path, absolute path, text) after the id, integrity, kind and quarantine checks.
pub(super) fn load_handoff(
    vault: &Path,
    project: &str,
    hid: &str,
) -> Result<(String, PathBuf, String), String> {
    let slug = crate::common::validate_slug(project)?;
    if !valid_id(hid) {
        return Err(format!(
            "handoff: bad id {hid:?} (want YYYY-MM-DD-<sha8> from hive handoff write)"
        ));
    }
    let rel = format!("codices/{slug}/{hid}.md");
    let path = vault.join("codices").join(&slug).join(format!("{hid}.md"));
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Err(format!("handoff: {hid} not found in codices/{slug}"))
        }
        Err(e) => return Err(format!("handoff: cannot read {hid}: {e}")),
    };
    if verify(&text).is_some() {
        return Err(format!(
            "handoff: {hid} integrity check failed; see hive audit {hid}"
        ));
    }
    if body_head(&text).2.is_empty() {
        return Err(format!("handoff: {hid} is a codex, not a handoff"));
    }
    if !has_provenance(&text) {
        return Err(format!(
            "handoff: {hid} has no provenance_sha256 (written before v2.7.2); write it again"
        ));
    }
    let (session, agent, ts) = crate::policy::note_origin(&text);
    let rules = crate::policy::load_rules(vault)?;
    if crate::policy::is_quarantined(&rules, &session, &agent, ts) {
        return Err(format!("handoff: {hid} is quarantined"));
    }
    Ok((rel, path, text))
}

/// HAND-01/02: the framed envelope of one handoff. The core (goal, outcome, handoff line, every dead end and
/// artifact path) is never packed; the rest is packed into min(role budget, budget); a pointer to the
/// immutable vault note is always appended.
pub fn handoff_view(
    vault: &Path,
    project: &str,
    hid: &str,
    budget: usize,
) -> Result<String, String> {
    use crate::common::est_tokens;
    let (rel, path, text) = load_handoff(vault, project, hid)?;
    let (goal, outcome, line) = body_head(&text);
    let (session, agent, _) = crate::policy::note_origin(&text);
    let (meta, _, _) = crate::index::parse_note(&text);
    let secs = sections(&text);
    let get = |t: &str| secs.get(t).cloned().unwrap_or_default();
    let mut core = vec![
        format!("# {goal}"),
        format!("outcome: {outcome}"),
        format!("handoff: {line}"),
    ];
    for title in ["Dead ends", "Artifacts"] {
        core.push(format!("## {title}"));
        let items = get(title);
        if items.is_empty() {
            core.push("- none".to_string());
        }
        core.extend(items.iter().map(|x| format!("- {x}")));
    }
    // frontmatter is not hashed: only plain id characters may reach the unquoted envelope heading
    let or_unknown = |s: &str| {
        let safe: String = s
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || "._-".contains(c) {
                    c
                } else {
                    '?'
                }
            })
            .take(64)
            .collect();
        if safe.is_empty() {
            "unknown".to_string()
        } else {
            safe
        }
    };
    let age = crate::common::note_age(meta.get("updated").map(String::as_str).unwrap_or(""));
    let mut parts = vec![format!(
        "## handoff {hid} from {} (session {}, {age})\n{}",
        or_unknown(&agent),
        or_unknown(&session),
        crate::common::frame_untrusted(&rel, &meta, &core.join("\n"))
    )];
    if get("Artifacts").iter().any(|a| a.starts_with("artifact:")) {
        parts.push(format!(
            "artifact:<sha> items live in {}/<sha>.md",
            crate::artifact::artifacts_dir().display()
        ));
    }
    let pointer = format!(
        "full envelope: {}",
        std::path::absolute(&path).unwrap_or(path).display()
    );
    let role = line
        .split_once("role=")
        .map(|(_, r)| r.trim())
        .unwrap_or("");
    let eff = role_budget(role).unwrap_or(800).min(budget) as i64;
    let room = eff
        - est_tokens(&parts.join("\n\n")) as i64
        - est_tokens(&pointer) as i64
        - SEP_TOKENS as i64;
    let rest: Vec<(&str, String, f64)> = [
        ("Open threads", 0.30),
        ("Invariants", 0.30),
        ("Completed", 0.25),
        ("Files", 0.15),
    ]
    .into_iter()
    .map(|(t, w)| (t, quoted(t, &get(t)), w))
    .collect();
    let whole: Vec<&str> = rest
        .iter()
        .filter(|(_, b, _)| !b.is_empty())
        .map(|(_, b, _)| b.as_str())
        .collect();
    let whole = whole.join("\n\n");
    let packed = if (est_tokens(&whole) as i64) <= room {
        whole // pack() drops sections under 15 tokens even when they fit
    } else if room > 0 {
        let secs: Vec<crate::packer::Section> = rest
            .iter()
            .map(|(n, b, w)| crate::packer::Section {
                name: n,
                text: b,
                weight: *w,
            })
            .collect();
        crate::packer::pack(&secs, room as usize).trim().to_string()
    } else {
        // the role budget yields, never the core
        let names: Vec<&str> = rest
            .iter()
            .filter(|(_, b, _)| !b.is_empty())
            .map(|(n, _, _)| *n)
            .collect();
        if names.is_empty() {
            String::new()
        } else {
            format!("[omitted_sections: {}]", names.join(", "))
        }
    };
    parts.push(packed);
    parts.push(pointer);
    parts.retain(|p| !p.is_empty());
    Ok(parts.join("\n\n"))
}
