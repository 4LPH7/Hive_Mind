//! Reading a vault: the one walk over its files, and the small files hive keeps its trust decisions in. A leaf.

use serde::de::DeserializeOwned;
use std::fs;
use std::path::{Path, PathBuf};

/// Folders never indexed, at any depth: tool state, runtimes, attachments and note templates.
pub const SKIP_DIRS: &[&str] = &[
    ".git",
    ".obsidian",
    ".claude",
    ".agents",
    ".trash",
    "Python",
    "_attachments",
    "node_modules",
    "_template",
    ".claude-flow",
];
/// Vault-layout folders skipped only at the vault root: a project's own `graph/` or `templates/` notes are
/// content (they were silently dropped before 2.10).
pub const ROOT_SKIP_DIRS: &[&str] = &["graph", "templates"];

/// True for a folder the vault walk must not enter.
pub fn skip_dir(name: &str, at_vault_root: bool) -> bool {
    SKIP_DIRS.contains(&name) || (at_vault_root && ROOT_SKIP_DIRS.contains(&name))
}

/// What a walk over the vault found.
#[derive(Default)]
pub struct Walk {
    pub files: Vec<(PathBuf, fs::Metadata)>,
    /// Links that lead out of the vault. Not followed.
    pub outside: Vec<PathBuf>,
    /// Folders that could not be listed.
    pub unreadable: Vec<PathBuf>,
}

/// Every file under the vault with its metadata. Type and metadata come from the directory entry, which Windows
/// returns with the listing: a separate stat per file cost ~6 s per refresh on a 20k-note vault. Links are not
/// followed: one to a place inside the vault lists that place twice, and two in a loop never end; one that leads
/// out would serve files nobody put in the vault.
pub fn walk(vault: &Path) -> Walk {
    let root = vault.canonicalize().unwrap_or_else(|_| vault.to_path_buf());
    let mut found = Walk::default();
    let mut stack = vec![vault.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let at_root = dir == vault;
        let Ok(entries) = fs::read_dir(&dir) else {
            found.unreadable.push(dir);
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let skipped = skip_dir(&entry.file_name().to_string_lossy(), at_root);
            if entry.file_type().is_ok_and(|t| t.is_symlink()) {
                let leaves = |target: PathBuf| !target.starts_with(&root);
                if !skipped && path.canonicalize().is_ok_and(leaves) {
                    found.outside.push(path);
                }
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_file() {
                found.files.push((path, meta));
            } else if meta.is_dir() && !skipped {
                stack.push(path);
            }
        }
    }
    found
}

/// The text of `path`, None when there is no such file. Any other failure is an error that names the file: one that
/// cannot be read must never look like an empty one.
pub fn read_optional(path: &Path) -> Result<Option<String>, String> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) if e.kind() == std::io::ErrorKind::InvalidData => {
            Err(format!("cannot read {}: it is not UTF-8", path.display()))
        }
        Err(e) => Err(format!("cannot read {}: {e}", path.display())),
    }
}

/// The text of a note, None when it is not UTF-8. UTF-16 can pass for it, with a zero byte after every letter, and then
/// no search and no secret check finds a word.
pub fn note_text(bytes: Vec<u8>) -> Option<String> {
    String::from_utf8(bytes).ok().filter(|t| !t.contains('\0'))
}

/// The rows of a file hive keeps its trust decisions in (lesson states, quarantine and ratchet rules), one JSON value
/// per line. A line that cannot be read, or that `problem` objects to, is an error: skipping it would lift a rule or
/// raise a lesson without a word. The error quotes nothing from the file, because agents get to read it.
pub fn rows<T: DeserializeOwned>(
    path: &Path,
    text: &str,
    problem: impl Fn(&T) -> Option<&'static str>,
) -> Result<Vec<T>, String> {
    let mut rows = Vec::new();
    let lines = text.trim_start_matches('\u{feff}').lines();
    for (i, line) in lines.enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let row = serde_json::from_str::<T>(line);
        let why = match &row {
            Ok(row) => problem(row),
            Err(_) if line.starts_with(['<', '=', '>']) => Some("a merge conflict is not resolved"),
            Err(e) if e.is_data() => Some("a field is missing or has the wrong type"),
            Err(_) => Some("this is not JSON"),
        };
        if let Some(why) = why {
            return Err(format!(
                "{} is damaged at line {}: {why}. Repair the line, or restore the file from git or a backup",
                path.display(),
                i + 1
            ));
        }
        rows.extend(row);
    }
    Ok(rows)
}
