//! Codex note format: rendering, the provenance seal, and tamper checks.

use super::record::Record;

/// (sha256 of body, full note text).
pub fn render(
    project: &str,
    rec: &Record,
    agent: &str,
    session: &str,
    date: &str,
) -> (String, String) {
    let mut body = vec![
        format!("# {}", rec.goal),
        String::new(),
        format!("outcome: {}", rec.outcome),
    ];
    let mut lists = vec![
        ("Files", &rec.files),
        ("Dead ends", &rec.dead_ends),
        ("Invariants", &rec.invariants),
        ("Open threads", &rec.open_threads),
    ];
    let empty = Vec::new();
    if let Some(status) = &rec.status {
        // HAND-01; a plain codex renders byte-identical to v2.6.0
        body.push(format!(
            "handoff: {status} role={}",
            rec.role.as_deref().unwrap_or("")
        ));
        lists.push((
            "Completed",
            rec.completed_plan_items.as_ref().unwrap_or(&empty),
        ));
        lists.push(("Artifacts", rec.artifact_paths.as_ref().unwrap_or(&empty)));
    }
    body.push(String::new());
    for (title, list) in lists {
        body.push(format!("## {title}"));
        if list.is_empty() {
            body.push("- none".to_string());
        }
        body.extend(list.iter().map(|x| format!("- {x}")));
    }
    let body_text = body.join("\n") + "\n";
    let sha = crate::common::sha256(body_text.as_bytes());
    let head = [
        "---".to_string(),
        "type: codex".to_string(),
        format!("project: {project}"),
        format!("agent: {agent}"),
        "status: active".to_string(),
        format!("updated: {date}"),
        format!("source: session {session}"),
        format!("content_sha256: {sha}"),
        format!(
            "provenance_sha256: {}",
            provenance_sha(project, agent, &format!("session {session}"), date, &sha)
        ),
        "---".to_string(),
    ];
    let text = head.join("\n") + "\n" + &body_text;
    (sha, text)
}

/// v2.7.2: binds who/when/which session to the body hash, so editing the session line of a note (for example
/// to slip a quarantined writer's note back into the read path) is detected. Unkeyed: it proves a note was
/// not edited in place, not who wrote it. Byte-identical to `codex.provenance_sha`.
pub fn provenance_sha(
    project: &str,
    agent: &str,
    source: &str,
    updated: &str,
    content_sha: &str,
) -> String {
    crate::common::sha256(
        [project, agent, source, updated, content_sha]
            .join("\n")
            .as_bytes(),
    )
}

/// Frontmatter `key: value` pairs, trimmed (first line `---` skipped).
pub(super) fn head_fields(head: &str) -> std::collections::HashMap<String, String> {
    head.lines()
        .skip(1)
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

/// Frontmatter fields of a note, BOM and CRLF normalized; empty when it has none.
pub(super) fn frontmatter(text: &str) -> std::collections::HashMap<String, String> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let head = text.split_once("\n---\n").map(|(h, _)| h).unwrap_or("");
    head_fields(head)
}

/// True when the note's frontmatter carries a provenance_sha256 seal.
pub fn has_provenance(text: &str) -> bool {
    frontmatter(text).contains_key("provenance_sha256")
}

/// F2: true for an intact, sealed codex whose `status` is `active`. Status is covered by neither hash, so
/// setting `status: archived` keeps the note intact and retires it, open threads included.
pub fn readable(text: &str) -> bool {
    let fields = frontmatter(text);
    verify(text).is_none()
        && fields.contains_key("provenance_sha256")
        && fields.get("status").map(String::as_str) == Some("active")
}

/// CODEX-04: None when the body matches its content_sha256 (and, when present, the frontmatter matches its
/// provenance_sha256), else the reason. CRLF/BOM are normalized first so a git autocrlf checkout does not
/// look like tampering. Notes written before v2.7.2 carry no provenance_sha256 and still verify.
pub fn verify(text: &str) -> Option<String> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let Some((head, body)) = text
        .split_once("\n---\n")
        .filter(|(h, _)| h.starts_with("---"))
    else {
        return Some("frontmatter block missing".to_string());
    };
    let fields = head_fields(head);
    let get = |k: &str| fields.get(k).map(String::as_str).unwrap_or("");
    let stored = get("content_sha256");
    if stored.is_empty() {
        return Some("content_sha256 missing".to_string());
    }
    if stored != crate::common::sha256(body.as_bytes()) {
        return Some(
            "content_sha256 mismatch: body was edited after writing (codices are immutable)"
                .to_string(),
        );
    }
    if let Some(seal) = fields.get("provenance_sha256") {
        let want = provenance_sha(
            get("project"),
            get("agent"),
            get("source"),
            get("updated"),
            stored,
        );
        if *seal != want {
            return Some(
                "provenance_sha256 mismatch: project, agent, source or updated was edited after writing"
                    .to_string(),
            );
        }
    }
    None
}
