//! Puts hive's entry into the settings of an agent and takes it out again, after a click on the page. Only that entry
//! changes. The file as it was is kept, so the last change can be undone byte for byte while nobody else has touched it.

use crate::agents::{self, How, Link};
use crate::common::sha256;
use crate::programs::hidden;
use jsonc_parser::{cst::CstRootNode, json, ParseOptions};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Its entry should start this program, or should be gone.
type Entry<'a> = Option<&'a str>;

pub fn connect(home: &Path, id: &str) -> Result<(), String> {
    let program = agents::installed(home).display().to_string();
    change(home, id, Some(&program.replace('\\', "/")))
}

pub fn disconnect(home: &Path, id: &str) -> Result<(), String> {
    change(home, id, None)
}

fn change(home: &Path, id: &str, entry: Entry) -> Result<(), String> {
    let agent = agents::known(id).ok_or("Hive does not know this agent.")?;
    let file = home.join(agent.file);
    let link = agents::link_of(home, agent);
    if link == Link::Unreadable {
        return Err(unchanged(format!("~/{} cannot be read.", agent.file)));
    }
    match agents::how(home, id) {
        How::Copy => return Err("Hive cannot do this by itself here.".into()),
        How::Command => with_command(home, &file, entry)?,
        How::File => with_file(home, id, &file, entry, link).map_err(unchanged)?,
    }
    let wanted = if entry.is_some() {
        Link::Connected
    } else {
        Link::Off
    };
    match agents::link_of(home, agent) {
        now if now == wanted => Ok(()),
        now => Err(format!(
            "The settings were written, but Hive reads them as {now:?}."
        )),
    }
}

fn unchanged(why: String) -> String {
    format!("{why} Nothing was changed.")
}

/// The file is written as a whole or not at all, so an error means that it still is what it was.
fn with_file(home: &Path, id: &str, file: &Path, entry: Entry, link: Link) -> Result<(), String> {
    let file = real(file)?;
    let old = read(&file)?;
    let text = String::from_utf8(old.clone().unwrap_or_default())
        .map_err(|_| "The file is not UTF-8 text.")?;
    let new = if file.extension().is_some_and(|e| e == "toml") {
        edit_toml(&text, entry, link)?
    } else {
        edit_json(&text, entry, link)?
    };
    keep(home, id, &file, old.as_deref(), new.as_bytes())?;
    write(&file, old.as_deref(), new.as_bytes())
}

// ---------------------------------------------------------------- the two formats

fn edit_json(text: &str, entry: Entry, link: Link) -> Result<String, String> {
    let bom = if text.starts_with('\u{feff}') {
        "\u{feff}"
    } else {
        ""
    };
    let old = text.trim_start_matches('\u{feff}');
    let old = if old.trim().is_empty() { "{}\n" } else { old };
    let root = CstRootNode::parse(old, &ParseOptions::default())
        .map_err(|e| format!("The file is not valid JSON: {e}."))?;
    let top = root
        .object_value()
        .ok_or("The file does not hold a JSON object.")?;
    if let Some(program) = entry {
        let servers = top
            .object_value_or_create("mcpServers")
            .ok_or("mcpServers is not an object.")?;
        match servers.object_value("hive") {
            // somebody else's program: nothing of it belongs to hive
            Some(ours) if link != Link::Other => {
                for (key, value) in [("command", json!(program)), ("args", json!(["serve"]))] {
                    match ours.get(key) {
                        Some(there) => there.set_value(value),
                        None => {
                            ours.append(key, value);
                        }
                    }
                }
            }
            _ => {
                if let Some(there) = servers.get("hive") {
                    there.remove();
                }
                servers.append("hive", json!({ "command": program, "args": ["serve"] }));
            }
        }
    } else if let Some(there) = top.object_value("mcpServers").and_then(|s| s.get("hive")) {
        there.remove();
    }
    let new = root.to_string();
    let (before, after) = (others_json(old)?, others_json(&new)?);
    if before != after {
        return Err("Hive would have changed more than its own entry.".into());
    }
    Ok(format!("{bom}{new}"))
}

/// Everything but hive's entry.
fn others_json(text: &str) -> Result<Value, String> {
    let mut all: Value =
        serde_json::from_str(text).map_err(|e| format!("The file is not plain JSON: {e}."))?;
    if all["mcpServers"].is_null() {
        all["mcpServers"] = Value::Object(Default::default());
    }
    if let Some(servers) = all["mcpServers"].as_object_mut() {
        servers.remove("hive");
    }
    Ok(all)
}

fn edit_toml(text: &str, entry: Entry, link: Link) -> Result<String, String> {
    use toml_edit::{value, Array, DocumentMut, Item, Table};
    let bom = if text.starts_with('\u{feff}') {
        "\u{feff}"
    } else {
        ""
    };
    let old = text.trim_start_matches('\u{feff}');
    let mut doc: DocumentMut = old
        .parse()
        .map_err(|_| "The file is not valid TOML, so Hive does not touch it.")?;
    if let Some(program) = entry {
        let servers = doc.entry("mcp_servers").or_insert_with(|| {
            let mut table = Table::new();
            table.set_implicit(true); // no empty [mcp_servers] line
            Item::Table(table)
        });
        let servers = servers
            .as_table_like_mut()
            .ok_or("mcp_servers is not a table.")?;
        if link == Link::Other {
            servers.remove("hive");
        }
        let hive = servers.entry("hive").or_insert(Item::Table(Table::new()));
        let hive = hive
            .as_table_like_mut()
            .ok_or("mcp_servers.hive is not a table.")?;
        hive.insert("command", value(program));
        hive.insert("args", value(Array::from_iter(["serve"])));
    } else if let Some(servers) = doc
        .get_mut("mcp_servers")
        .and_then(|s| s.as_table_like_mut())
    {
        servers.remove("hive");
    }
    let new = doc.to_string();
    let others = |text: &str| {
        let mut all = crate::common::parse_toml_config(text);
        all.retain(|key, _| !key.starts_with("mcp_servers.hive."));
        all
    };
    if others(old) != others(&new) {
        return Err("Hive would have changed more than its own entry.".into());
    }
    Ok(format!("{bom}{new}"))
}

// ---------------------------------------------------------------- Claude Code changes its own settings

/// Claude Code rewrites its settings while it runs, so only its own command may change them.
fn with_command(home: &Path, file: &Path, entry: Entry) -> Result<(), String> {
    let claude = agents::claude_program(home).ok_or("The claude command is not on this PC.")?;
    let text = crate::vault_files::read_optional(file).map_err(unchanged)?;
    let text = text.unwrap_or_default();
    let all: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    let old = all.pointer("/mcpServers/hive").cloned();
    if old.is_some() {
        let remove = ["mcp", "remove", "--scope", "user", "hive"];
        run(home, &claude, &remove).map_err(unchanged)?;
    }
    let Some(program) = entry else {
        return Ok(());
    };
    let add = [
        "mcp", "add", "--scope", "user", "hive", "--", program, "serve",
    ];
    let Err(why) = run(home, &claude, &add) else {
        return Ok(());
    };
    // the old entry worked or not, but it was theirs: put it back
    let Some(old) = old.map(|o| o.to_string()) else {
        return Err(unchanged(why));
    };
    let back = ["mcp", "add-json", "--scope", "user", "hive", old.as_str()];
    match run(home, &claude, &back) {
        Ok(()) => Err(format!("{why} The entry it had is back.")),
        Err(_) => Err(format!(
            "{why} The old entry is gone too: connect Claude Code again."
        )),
    }
}

fn run(home: &Path, program: &Path, args: &[&str]) -> Result<(), String> {
    let mut child = hidden(&mut Command::new(program))
        .args(args)
        .current_dir(home)
        // hive may itself run under Claude Code
        .env_remove("CLAUDECODE")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Claude Code's command did not start: {e}."))?;
    let status = crate::ledger::wait_bounded(&mut child, Duration::from_secs(60), home)?;
    if status.success() {
        return Ok(());
    }
    Err(format!(
        "Claude Code's command `claude mcp {}` failed.",
        args[1]
    ))
}

// ---------------------------------------------------------------- files

/// Behind a link, the file it points to: writing over the link itself would cut it off.
fn real(file: &Path) -> Result<PathBuf, String> {
    match fs::canonicalize(file) {
        Ok(real) => Ok(real),
        Err(_) if file.is_symlink() => Err(format!("{} is a link to nowhere.", file.display())),
        Err(_) => Ok(file.to_path_buf()),
    }
}

fn read(file: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::read(file) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{} cannot be read: {e}.", file.display())),
    }
}

/// `new` in place of `old`, whole or not at all, and only if the file still is `old`.
fn write(file: &Path, old: Option<&[u8]>, new: &[u8]) -> Result<(), String> {
    let say = |e: io::Error| format!("{} cannot be written: {e}.", file.display());
    let folder = file.parent().ok_or("This file has no folder.")?;
    fs::create_dir_all(folder).map_err(say)?;
    let name = file.file_name().unwrap_or_default().to_string_lossy();
    let part = folder.join(format!(".{name}.hive-{}", std::process::id()));
    let done = (|| {
        let mut out = fs::File::create_new(&part).map_err(say)?;
        out.write_all(new)
            .and_then(|()| out.sync_all())
            .map_err(say)?;
        if let Ok(there) = fs::metadata(file) {
            fs::set_permissions(&part, there.permissions()).map_err(say)?;
        }
        drop(out);
        if read(file)?.as_deref() != old {
            return Err("The file changed in the meantime. Look again, then retry.".into());
        }
        fs::rename(&part, file).map_err(say)
    })();
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done
}

// ---------------------------------------------------------------- undo: only the last change of each agent

#[derive(Serialize, Deserialize)]
struct Kept {
    file: PathBuf,
    /// sha256 of what hive wrote. A file that is anything else by now belongs to somebody's later work.
    after: String,
    /// There was a file before.
    existed: bool,
}

/// Settings of agents can hold keys, so the copy stays in the user's own folder, never in the vault.
fn shelf(home: &Path) -> PathBuf {
    home.join(".local/state/hive/backups")
}

fn keep(home: &Path, id: &str, file: &Path, old: Option<&[u8]>, new: &[u8]) -> Result<(), String> {
    let say = |e: io::Error| format!("No copy of the file could be kept: {e}.");
    let shelf = shelf(home);
    fs::create_dir_all(&shelf).map_err(say)?;
    let kept = Kept {
        file: file.into(),
        after: sha256(new),
        existed: old.is_some(),
    };
    let copy = shelf.join(format!("{id}.before"));
    fs::write(&copy, old.unwrap_or_default()).map_err(say)?;
    #[cfg(unix)]
    fs::set_permissions(&copy, std::os::unix::fs::PermissionsExt::from_mode(0o600)).map_err(say)?;
    let record = serde_json::to_vec(&kept).map_err(|e| e.to_string())?;
    fs::write(shelf.join(format!("{id}.json")), record).map_err(say)
}

fn kept(home: &Path, id: &str) -> Option<(Kept, Vec<u8>)> {
    let record = fs::read(shelf(home).join(format!("{id}.json"))).ok()?;
    let kept: Kept = serde_json::from_slice(&record).ok()?;
    let now = fs::read(&kept.file).ok()?;
    (sha256(&now) == kept.after).then_some((kept, now))
}

/// The state that `undo` brings back. None: there is nothing to undo any more.
pub fn undo_leads_to(home: &Path, id: &str) -> Option<Link> {
    let (kept, _) = kept(home, id)?;
    if !kept.existed {
        return Some(Link::Off);
    }
    let old = fs::read_to_string(shelf(home).join(format!("{id}.before"))).ok()?;
    Some(agents::link_in(&old, &kept.file))
}

pub fn undo(home: &Path, id: &str) -> Result<(), String> {
    let (kept, now) =
        kept(home, id).ok_or("The file changed since then, so Hive does not touch it.")?;
    let copy = shelf(home).join(format!("{id}.before"));
    if kept.existed {
        let old = fs::read(&copy).map_err(|e| format!("The copy cannot be read: {e}."))?;
        write(&kept.file, Some(&now), &old)?;
    } else {
        fs::remove_file(&kept.file).map_err(|e| e.to_string())?;
    }
    for name in [format!("{id}.json"), format!("{id}.before")] {
        let _ = fs::remove_file(shelf(home).join(name));
    }
    Ok(())
}

#[cfg(test)]
#[path = "connect_tests.rs"]
mod tests;
