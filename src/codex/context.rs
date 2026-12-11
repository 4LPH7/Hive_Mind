//! Task context: dead ends and open threads from codices whose Files overlap the task.

use std::path::{Path, PathBuf};

pub const CONTEXT_MAX_LINES: usize = 6;
pub const CONTEXT_MAX_CODICES: usize = 20;
pub(super) const CONTEXT_KINDS: [(&str, &str); 2] =
    [("Dead ends", "dead end"), ("Open threads", "open thread")];

/// {section title: items} from a codex note's body; `- none` placeholders dropped. Only the body after the
/// frontmatter counts: neither hash covers extra frontmatter lines, so headings planted there are ignored.
pub(super) fn sections(text: &str) -> std::collections::HashMap<String, Vec<String>> {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let body = match text.split_once("\n---\n") {
        Some((head, body)) if head.starts_with("---") => body,
        _ => text.as_str(),
    };
    let mut out: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    let mut cur: Option<String> = None;
    for line in body.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            let title = title.trim().to_string();
            out.entry(title.clone()).or_default();
            cur = Some(title);
        } else if let (Some(c), Some(item)) = (&cur, line.strip_prefix("- ")) {
            if line != "- none" {
                out.get_mut(c).unwrap().push(item.to_string());
            }
        }
    }
    out
}

/// CODEX-03: Dead ends + Open threads from the newest readable codices whose Files overlap the task.
pub fn context_section(vault: &Path, project: &str, task: &str) -> String {
    let want = crate::trace::words(task);
    let folder = vault.join("codices").join(project);
    if want.is_empty() || !folder.is_dir() {
        return String::new();
    }
    let mut notes: Vec<PathBuf> = std::fs::read_dir(&folder)
        .map(|rd| rd.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default();
    notes.retain(|p| p.extension().is_some_and(|x| x == "md"));
    // GOV-02: quarantined codices never reach agents
    let hidden = crate::policy::quarantined_paths(vault, &crate::policy::load_rules(vault));
    notes.retain(|p| {
        p.strip_prefix(vault)
            .map(|r| !hidden.contains(&r.to_string_lossy().replace('\\', "/")))
            .unwrap_or(true)
    });
    notes.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    let mut lines = Vec::new();
    for note in notes.iter().take(CONTEXT_MAX_CODICES) {
        let Ok(text) = std::fs::read_to_string(note) else {
            continue;
        };
        // F2: a hand-written, edited, unsealed or archived codex never reaches agents
        if !super::note::readable(&text) {
            continue;
        }
        let secs = sections(&text);
        let files = secs.get("Files").map(|f| f.join(" ")).unwrap_or_default();
        if crate::trace::words(&files).is_disjoint(&want) {
            continue;
        }
        let stem = note.file_stem().unwrap_or_default().to_string_lossy();
        for (title, kind) in CONTEXT_KINDS {
            for item in secs.get(title).into_iter().flatten() {
                lines.push(format!("- {kind}: {item} ({stem})"));
            }
        }
    }
    lines.truncate(CONTEXT_MAX_LINES);
    if lines.is_empty() {
        return String::new();
    }
    format!(
        "## codex notes for this task (dead ends, open threads)\n{}",
        lines.join("\n")
    )
}
