//! Source-size guard: every `src/**/*.rs` file must stay within 800 lines unless it is on the allowlist.
//! An allowlisted file is capped at its recorded line count, so the allowlist can only shrink: a file may
//! be split or trimmed, never grown. Entries whose file is back under the limit are removed in a follow-up.

use std::fs;
use std::path::{Path, PathBuf};

const MAX_LINES: usize = 800;

/// Over-limit files and the line count each may not exceed. Never raise a count; delete an entry once its
/// file is at or under `MAX_LINES`.
const ALLOWLIST: &[(&str, usize)] = &[
    ("src/ace.rs", 1914),
    ("src/codex.rs", 1127),
    ("src/main.rs", 893),
    ("src/mcp/tools.rs", 823),
    ("src/quorum.rs", 945),
    ("src/scoring.rs", 893),
    ("src/skill.rs", 1173),
];

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read src directory") {
        let path = entry.expect("directory entry").path();
        if path.is_dir() {
            collect_rs(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

fn key_for(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .expect("path under repository root")
        .to_string_lossy()
        .replace('\\', "/")
}

#[test]
fn src_files_stay_under_line_limit() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    collect_rs(&root.join("src"), &mut files);
    files.sort();

    let mut violations = Vec::new();
    for file in &files {
        let key = key_for(root, file);
        let lines = fs::read_to_string(file)
            .expect("read source file")
            .lines()
            .count();
        let cap = ALLOWLIST
            .iter()
            .find(|(path, _)| *path == key)
            .map_or(MAX_LINES, |(_, cap)| *cap);
        if lines > cap {
            violations.push(format!("{key}: {lines} lines (limit {cap})"));
        }
    }
    assert!(
        violations.is_empty(),
        "source files over the line limit; split them into submodules:\n{}",
        violations.join("\n")
    );

    for (path, _) in ALLOWLIST {
        assert!(
            root.join(path).is_file(),
            "allowlist entry {path} does not exist; remove it"
        );
    }
}
