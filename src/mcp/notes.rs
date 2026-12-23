//! The tools for single notes. `hive_note` reads one in full. `hive_propose` adds one to `inbox/`, where the user files or
//! deletes it: that new file is all hive ever writes into a vault for an MCP client.

use crate::common::{frame_untrusted, is_relative_to, sha256, validate_slug};
use crate::index::{parse_note, Index};
use crate::lint::{check_note, links_in, vault_bans, Resolver};
use std::fs;
use std::io::Write;
use std::path::Path;

/// Most characters of a note in one answer. A note of 150 lines, the most lint accepts, fits.
const PAGE_CHARS: usize = 16_000;
/// Open proposals after which hive takes no more, so that a looping agent cannot bury the user.
pub const MAX_PROPOSALS: usize = 50;
const PROPOSAL: &str = "proposal-";

/// The indexed notes that `asked` can mean: a path as search shows it, with or without `:line`, a `[[link]]`, or a name.
fn find_notes(idx: &Index, asked: &str) -> Result<Vec<String>, String> {
    let e = |e: rusqlite::Error| e.to_string();
    let mut stmt = idx.conn.prepare("SELECT path FROM notes").map_err(e)?;
    let rows = stmt.query_map([], |r| r.get(0)).map_err(e)?;
    let paths: Vec<String> = rows.collect::<Result<_, _>>().map_err(e)?;

    let asked = asked.trim().replace('\\', "/");
    let path = match asked.rsplit_once(':') {
        Some((path, line)) if line.parse::<usize>().is_ok() => path,
        _ => &asked,
    };
    if paths.iter().any(|p| p == path) {
        return Ok(vec![path.to_string()]);
    }
    let link = path.trim_start_matches("[[").trim_end_matches("]]");
    let target = links_in(&format!("[[{link}]]")).pop().unwrap_or_default();
    Ok(Resolver::new(&paths).resolve(&target))
}

/// One note, quoted, from `line` on: as much as fits into a page, and how to get the rest.
pub fn tool_note(idx: &mut Index, asked: &str, line: usize) -> Result<String, String> {
    let short: String = asked.chars().take(200).collect();
    // an index that cannot be refreshed still knows most notes, and each is read from its file
    let _ = idx.refresh(false);
    let mut found = find_notes(idx, asked)?;
    if found.is_empty() {
        idx.look_again();
        let _ = idx.refresh(false);
        found = find_notes(idx, asked)?;
    }
    let rel = match found.as_slice() {
        [one] => one.as_str(),
        [] => {
            return Err(format!(
                "no note {short:?}. hive_search shows the paths of notes"
            ))
        }
        many => {
            let some = many[..many.len().min(5)].join(", ");
            return Err(format!(
                "{short:?} fits {} notes, give one path: {some}",
                many.len()
            ));
        }
    };
    if crate::policy::is_playbook(rel) {
        return Err(format!(
            "{rel} holds lessons. hive_context shows those that fit a task and marks the unproven ones"
        ));
    }
    let gone = || format!("{rel} is not there any more");
    let text = idx.note(rel)?.ok_or_else(gone)?;
    let (meta, _, _) = parse_note(&text);
    let record = rel.starts_with("codices/") || meta.get("type").is_some_and(|t| t == "codex");
    if record && !crate::codex::readable(&text) {
        return Err(format!(
            "{rel} is not shown: this session record was edited, is archived or never had a seal"
        ));
    }

    let lines: Vec<&str> = text.lines().collect();
    let first = line.max(1);
    if first > lines.len() {
        return Err(format!("{rel} has {} lines", lines.len()));
    }
    let (mut page, mut room, mut remarks) = (Vec::new(), PAGE_CHARS, Vec::new());
    for text in &lines[first - 1..] {
        let size = text.chars().count() + 1;
        if size > room && page.is_empty() {
            page.push(text.chars().take(PAGE_CHARS).collect());
            remarks.push(format!("line {first} is longer than a page and was cut"));
            break;
        } else if size > room {
            break;
        }
        room -= size;
        page.push(text.to_string());
    }
    let last = first - 1 + page.len();
    if last < lines.len() {
        remarks.push(format!(
            "lines {first} to {last} of {}, the next page starts with line {}",
            lines.len(),
            last + 1
        ));
    } else if first > 1 {
        remarks.push(format!("lines {first} to {last}, the end"));
    }
    if rel.starts_with("inbox/") {
        remarks.push("nobody has reviewed this note yet".to_string());
    }
    let mut shown = frame_untrusted(rel, &meta, &page.join("\n"));
    if !remarks.is_empty() {
        shown.push_str(&format!("\n({})", remarks.join("; ")));
    }
    Ok(shown)
}

/// Files in `inbox/` that `hive_propose` made and nobody has moved or deleted.
pub fn open_proposals(vault: &Path) -> Vec<String> {
    let files = fs::read_dir(vault.join("inbox")).into_iter().flatten();
    let names = files
        .flatten()
        .map(|f| f.file_name().to_string_lossy().into_owned());
    names.filter(|n| n.starts_with(PROPOSAL)).collect()
}

/// Adds a note to `inbox/`. It has to pass the checks that lint has for every note, names who proposed it, and never
/// replaces a file.
pub fn tool_propose(
    vault: &Path,
    project: &str,
    title: &str,
    text: &str,
    source: &str,
) -> Result<String, String> {
    let one_line = |s: &str| {
        let plain: String = s
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        plain.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let project = validate_slug(project)?;
    let title = one_line(title.trim_start().trim_start_matches('#'));
    let (text, source) = (text.trim(), one_line(source));
    for (name, value) in [("title", title.as_str()), ("text", text)] {
        if value.is_empty() {
            return Err(format!("argument '{name}' is empty"));
        }
    }
    if !crate::hygiene::source_verifiable(&source) {
        return Err(
            "argument 'source' must say where this can be checked: a commit SHA, a URL or a file path"
                .to_string(),
        );
    }
    let agent = crate::ledger::resolve_agent(None);
    if !crate::clients::is_agent(&agent) {
        return Err(
            "hive cannot tell which client this is. Set HIVE_AGENT to its name in its MCP settings"
                .to_string(),
        );
    }

    let session = crate::ledger::resolve_session(None);
    let today = chrono::Local::now().format("%Y-%m-%d");
    // in single quotes nothing but a single quote is special to YAML, which Obsidian reads
    let source = source.replace('\'', "\"");
    let note = format!(
        "---\ntype: note\nproject: {project}\nagent: {agent}\nstatus: active\nupdated: {today}\n\
         source: 'session {session} via hive_propose; {source}'\n---\n# {title}\n\n{text}\n"
    );
    let key = sha256(
        serde_json::json!([project, title, text])
            .to_string()
            .as_bytes(),
    );
    let mut words = crate::tokens::alnum_words(&title, 1).join("-");
    words.truncate(40);
    let name = format!(
        "{PROPOSAL}{today}-{}-{}.md",
        words.trim_end_matches('-'),
        &key[..8]
    );
    let rel = format!("inbox/{}", name.replace("--", "-"));

    let (meta, _, body) = parse_note(&note);
    let problems: Vec<String> = check_note(&rel, &note, &meta, &body, &vault_bans(vault)?)
        .into_iter()
        .filter(|f| f.severity == "ERROR" || f.code == "note-too-long")
        .map(|f| f.message)
        .collect();
    if !problems.is_empty() {
        return Err(format!(
            "not proposed, the note breaks a rule: {}",
            problems.join("; ")
        ));
    }

    let open = open_proposals(vault);
    if let Some(same) = open
        .iter()
        .find(|n| n.ends_with(&format!("-{}.md", &key[..8])))
    {
        return Ok(format!("inbox/{same} already proposes exactly this"));
    }
    if open.len() >= MAX_PROPOSALS {
        return Err(format!(
            "not proposed: {} proposals wait in inbox/ already. Ask the user to go through them first",
            open.len()
        ));
    }
    let inbox = vault.join("inbox");
    fs::create_dir_all(&inbox).map_err(|e| format!("cannot use {}: {e}", inbox.display()))?;
    if !is_relative_to(&inbox, vault) {
        return Err("not proposed: inbox/ is a link that leads out of the vault".to_string());
    }
    let path = vault.join(&rel);
    let fail = |e: std::io::Error| format!("cannot write {}: {e}", path.display());
    let mut file = fs::File::create_new(&path).map_err(fail)?;
    if let Err(e) = file.write_all(note.as_bytes()) {
        drop(file);
        let _ = fs::remove_file(&path);
        return Err(fail(e));
    }
    Ok(format!(
        "added {rel}, and changed nothing else. The user files or deletes it. Until then it counts as unreviewed"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The index looks at the vault at most every 2 seconds. A note that is younger than that exists all the same.
    #[test]
    fn test_a_note_written_a_moment_ago_is_found() {
        let dir = std::env::temp_dir().join(format!("hive_note_new_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut idx = Index::new(Some(dir.clone()), Some(dir.join("t.sqlite"))).unwrap();
        assert!(tool_note(&mut idx, "new.md", 1)
            .unwrap_err()
            .contains("no note"));
        fs::write(dir.join("new.md"), "# New").unwrap();
        assert!(tool_note(&mut idx, "new.md", 1)
            .unwrap()
            .ends_with("> # New"));
        drop(idx);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_a_line_longer_than_a_page_is_cut_and_said() {
        let dir = std::env::temp_dir().join(format!("hive_note_wide_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("w.md"),
            format!("# Wide\n{}\nend", "界".repeat(PAGE_CHARS + 1)),
        )
        .unwrap();
        let mut idx = Index::new(Some(dir.clone()), Some(dir.join("t.sqlite"))).unwrap();
        let first = tool_note(&mut idx, "w.md", 1).unwrap();
        assert!(
            first.ends_with("(lines 1 to 1 of 3, the next page starts with line 2)"),
            "{first}"
        );
        let second = tool_note(&mut idx, "w.md", 2).unwrap();
        assert_eq!(second.matches('界').count(), PAGE_CHARS);
        assert!(
            second.contains("line 2 is longer than a page and was cut"),
            "{second}"
        );
        assert!(tool_note(&mut idx, "w.md", 3)
            .unwrap()
            .contains("> end\n(lines 3 to 3, the end)"));
        drop(idx);
        let _ = fs::remove_dir_all(&dir);
    }
}
