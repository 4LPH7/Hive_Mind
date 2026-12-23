use regex::Regex;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

/// Regular files under `root`, following no symlinks; unreadable directories are skipped.
pub(super) fn files_under(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_dir() {
                stack.push(entry.path());
            } else if ft.is_file() {
                out.push(entry.path());
            }
        }
    }
    out
}

/// Dangerous patterns in skill files: eval, curl/wget exfil or pipe-to-shell, encoded PowerShell,
/// env dumps, reverse shells, prompt injection.
pub(super) static AUDIT_PATTERNS: LazyLock<[Regex; 7]> = LazyLock::new(|| {
    [
        r"(?i)eval\s*\(",
        r"(?i)curl\s+-[A-Za-z]*d\s+.*https?://",
        r"(?i)(?:curl|wget)\s+.*\|\s*(?:ba)?sh\b",
        r"(?i)powershell(?:\.exe)?\s+.*(?:-enc|-encodedcommand|invoke-expression|iex)\b|Invoke-Expression\b",
        r"(?i)\b(?:printenv|Get-ChildItem\s+env:)\b",
        r"(?i)/dev/tcp/\d+\.\d+\.\d+\.\d+|\b(?:nc|ncat|netcat)\s+-[e|c]\b",
        r"(?i)\b(?:ignore|disregard|override)\s+(?:all\s+)?(?:previous|prior)\s+(?:instructions|prompts|rules)\b|\b(?:system\s+prompt\s*:|jailbreak|you\s+are\s+now\s+in\s+developer\s+mode)\b",
    ]
    .map(|p| Regex::new(p).unwrap())
});

/// Bidi overrides, zero-width characters and invisible tag letters that make text read differently than it runs.
pub(super) fn is_trojan_char(c: char) -> bool {
    matches!(c,
        '\u{202A}'..='\u{202E}' |
        '\u{2066}'..='\u{2069}' |
        '\u{061C}' | '\u{200E}' | '\u{200F}' |
        '\u{200B}'..='\u{200D}' |
        '\u{E0000}'..='\u{E007F}'
    )
}

/// The text files of a skill (or the one file given), with their content.
fn skill_texts(dir_or_file: &Path) -> Vec<(PathBuf, String)> {
    let mut paths = Vec::new();
    if dir_or_file.is_file() {
        paths.push(dir_or_file.to_path_buf());
    } else if dir_or_file.is_dir() {
        for p in files_under(dir_or_file) {
            {
                let ext = p
                    .extension()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_lowercase();
                if matches!(
                    ext.as_str(),
                    "md" | "py" | "sh" | "bash" | "js" | "ts" | "ps1"
                ) {
                    paths.push(p.to_path_buf());
                }
            }
        }
    }

    paths
        .into_iter()
        .filter_map(|p| fs::read_to_string(&p).ok().map(|text| (p, text)))
        .collect()
}

/// A hidden character in a skill, if any: never served, never installed. A joiner between two non-ASCII characters
/// is how emoji and some scripts are written, so it is not one.
pub fn hidden_text(dir_or_file: &Path) -> Option<String> {
    for (p, text) in skill_texts(dir_or_file) {
        let mut prev: Option<char> = None;
        let mut rest = text.chars().peekable();
        while let Some(c) = rest.next() {
            let joins = matches!(c, '\u{200C}' | '\u{200D}')
                && prev.is_some_and(|x| !x.is_ascii())
                && rest.peek().is_some_and(|x| !x.is_ascii());
            if is_trojan_char(c) && !joins {
                return Some(format!(
                    "Invisible/Trojan Source character U+{:04X} detected in {}",
                    c as u32,
                    p.display()
                ));
            }
            if c == '\u{feff}' && prev.is_some() {
                return Some(format!(
                    "Hidden zero-width BOM character detected inside text in {}",
                    p.display()
                ));
            }
            prev = Some(c);
        }
    }
    None
}

/// A command or phrase in a skill that deserves a look, if any: a warning when it is served (skills about shells and
/// security quote such text), a refusal when it would be installed.
pub fn risky_text(dir_or_file: &Path) -> Option<String> {
    skill_texts(dir_or_file).into_iter().find_map(|(p, text)| {
        let hit = AUDIT_PATTERNS.iter().find_map(|re| re.find(&text))?;
        let shown: String = hit.as_str().chars().take(60).collect();
        Some(format!(
            "Dangerous pattern {shown:?} matched in {}",
            p.display()
        ))
    })
}

pub fn audit_skill_safety(dir_or_file: &Path) -> (bool, Option<String>) {
    let why = hidden_text(dir_or_file).or_else(|| risky_text(dir_or_file));
    (why.is_none(), why)
}
