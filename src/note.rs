//! Frontmatter and body parsing shared by index, policy and codex.

use std::collections::{HashMap, HashSet};
use std::path::Path;

/// The project a note belongs to. Inside `projects/<slug>/` the folder decides, as it does for `hive_context`;
/// elsewhere the header does, and `all` means every project, like `global`.
pub fn project_of(rel: &str, header: Option<&String>) -> String {
    let folder = rel
        .strip_prefix("projects/")
        .and_then(|r| r.split_once('/'));
    if let Some((slug, _)) = folder {
        return crate::common::slugify(slug);
    }
    match crate::common::slugify(header.map_or("", String::as_str)) {
        all if all == "all" => "global".to_string(),
        slug => slug,
    }
}

/// What `hive_context` shows for a project without a `_memory.md`: how to add one, after the names most like `slug`
/// when the vault has no such project, since a misspelled name otherwise looks like an empty memory.
pub fn missing_memory(vault: &Path, slug: &str) -> String {
    let how = "create it from templates/project-memory.md";
    let root = vault.join("projects");
    // likeness: how many neighbouring letter pairs two names share
    let pairs = |s: &str| -> HashSet<(char, char)> { s.chars().zip(s.chars().skip(1)).collect() };
    let want = pairs(slug);
    let mut names: Vec<(usize, String)> = Vec::new();
    if !root.join(slug).is_dir() {
        for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            let name = crate::common::slugify(&e.file_name().to_string_lossy());
            let shared = pairs(&name).intersection(&want).count();
            if shared > 0 && crate::common::is_safe_slug(&name) && e.path().is_dir() {
                names.push((shared, name));
            }
        }
    }
    if names.is_empty() {
        return format!("(none yet: {how})");
    }
    names.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let closest: Vec<String> = names.into_iter().take(5).map(|(_, n)| n).collect();
    format!(
        "(no project {slug:?} in the vault; closest names: {}. For a new project, {how})",
        closest.join(", ")
    )
}

/// The first `# ` heading outside a fenced block, where `# ...` is a comment. Always one line: U+2028 and the like,
/// which `lines` does not split at, become spaces.
fn title(body: &str) -> String {
    let mut fenced = false;
    for line in body.lines() {
        if line.trim_start().starts_with("```") || line.trim_start().starts_with("~~~") {
            fenced = !fenced;
        } else if let Some(text) = line.strip_prefix('#').filter(|_| !fenced) {
            if text.starts_with(char::is_whitespace) && !text.trim().is_empty() {
                return text.split_whitespace().collect::<Vec<_>>().join(" ");
            }
        }
    }
    String::new()
}

pub fn parse_note(text: &str) -> (HashMap<String, String>, String, String) {
    let clean = if let Some(stripped) = text.strip_prefix('\u{feff}') {
        stripped
    } else {
        text
    };

    let mut meta = HashMap::new();
    let mut body = clean;

    if let Some(after) = clean.strip_prefix("---") {
        if let Some(end) = after.find("\n---") {
            let front = &after[..end];
            for line in front.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let key = k.trim();
                    if !key.is_empty()
                        && !key.starts_with(' ')
                        && !key.starts_with('\t')
                        && !key.starts_with('-')
                    {
                        let val = v.trim().trim_matches('\'').trim_matches('"');
                        meta.insert(key.to_string(), val.to_string());
                    }
                }
            }
            body = after[end + 4..].trim_start_matches(['-', '\n', '\r']);
        }
    }

    (meta, title(body), body.to_string())
}
