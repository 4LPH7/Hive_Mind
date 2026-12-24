//! Whether each agent on this PC is set up to use hive, read from its own settings file. Read only (`connect` writes), and
//! nothing of the file leaves this module but the state of hive's entry: such files hold the keys of other servers.

use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Link {
    /// Starts the hive program.
    Connected,
    /// Starts hive through the Python launcher.
    Launcher,
    /// Has an entry for hive whose program does not exist.
    Broken,
    /// Has an entry named hive that starts something else.
    Other,
    /// The agent is here, without an entry for hive.
    Off,
    /// Its settings cannot be read or parsed.
    Unreadable,
    /// No sign of this agent.
    Absent,
}

/// How hive can change an agent's settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum How {
    /// By editing the file.
    File,
    /// Through the agent's own command.
    Command,
    /// Not at all: the user copies the entry.
    Copy,
}

#[derive(Debug, Serialize)]
pub struct AgentState {
    pub id: &'static str,
    pub name: &'static str,
    pub link: Link,
    pub how: How,
    /// The command that `How::Command` runs.
    pub command: String,
    /// What taking back the last change by hive leads to. None: that is not possible any more.
    pub undo: Option<Link>,
    /// Where its settings are, from the home folder on.
    pub file: &'static str,
    /// Where its settings stop making sense, when they do.
    pub fault: Option<String>,
    /// Time of its last ledger row, empty when there is none.
    pub seen: String,
    /// The entry to paste, with this program's path.
    pub settings: String,
}

pub struct Known {
    /// As in `clients`.
    pub id: &'static str,
    name: &'static str,
    /// Its settings, from the home folder on. For Claude Code those of its user scope, which count in every project.
    pub file: &'static str,
    /// Shows that it is installed.
    folder: &'static str,
}

const KNOWN: [Known; 4] = [
    Known {
        id: "claude",
        name: "Claude Code",
        file: ".claude.json",
        folder: ".claude",
    },
    Known {
        id: "codex",
        name: "Codex",
        file: ".codex/config.toml",
        folder: ".codex",
    },
    Known {
        id: "antigravity",
        name: "Antigravity",
        file: ".gemini/config/mcp_config.json",
        folder: ".gemini/antigravity",
    },
    Known {
        id: "cursor",
        name: "Cursor",
        file: ".cursor/mcp.json",
        folder: ".cursor",
    },
];

/// Any other client, with the entry to paste.
#[derive(Debug, Serialize)]
pub struct Other {
    id: &'static str,
    name: &'static str,
    /// Where the entry goes.
    place: &'static str,
    settings: String,
}

pub fn home() -> PathBuf {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    home.map(PathBuf::from).unwrap_or_default()
}

pub fn known(id: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|k| k.id == id)
}

pub fn link_of(home: &Path, agent: &Known) -> Link {
    link(&home.join(agent.file), &home.join(agent.folder))
}

pub fn how(home: &Path, id: &str) -> How {
    match id {
        "claude" if claude_program(home).is_some() => How::Command,
        "claude" => How::Copy,
        _ => How::File,
    }
}

/// `program` as it stands in settings: forward slashes, in quotes.
fn quoted(home: &Path) -> String {
    Value::from(program(home).display().to_string().replace('\\', "/")).to_string()
}

pub fn detect_all(seen: &BTreeMap<String, String>) -> Vec<AgentState> {
    detect_in(&home(), seen)
}

fn detect_in(home: &Path, seen: &BTreeMap<String, String>) -> Vec<AgentState> {
    let program = quoted(home);
    let settings = |id: &str| {
        let client = crate::clients::CLIENTS.iter().find(|c| c.id == id);
        client.map(|c| c.settings(&program)).unwrap_or_default()
    };
    let state = |k: &'static Known| AgentState {
        id: k.id,
        name: k.name,
        link: link_of(home, k),
        how: how(home, k.id),
        command: format!("claude mcp add --scope user hive -- {program} serve"),
        undo: crate::connect::undo_leads_to(home, k.id),
        file: k.file,
        fault: fault(home, k),
        seen: seen.get(k.id).cloned().unwrap_or_default(),
        settings: settings(k.id),
    };
    KNOWN.iter().map(state).collect()
}

pub fn others() -> Vec<Other> {
    let program = quoted(&home());
    let clients = crate::clients::CLIENTS.iter();
    clients
        .filter(|c| known(c.id).is_none())
        .map(|c| {
            let (name, place) = c.label.split_once(" / ").unwrap_or((c.label, ""));
            Other {
                id: c.id,
                name,
                place,
                settings: c.settings(&program),
            }
        })
        .collect()
}

/// The installed program, the only one that may go into settings: a copy in Downloads lies beside files from anywhere, and is
/// gone after a clean-up.
pub fn installed(home: &Path) -> Option<PathBuf> {
    let share = home.join(".local").join("share").join("hive");
    let folder = crate::install::recorded(&share.join("install-dir.txt"));
    let folder = folder.unwrap_or_else(|| share.join("bin"));
    let program = folder.join(format!("hive{}", std::env::consts::EXE_SUFFIX));
    program.is_file().then_some(program)
}

/// The same to show it, and this program when none is installed.
pub fn program(home: &Path) -> PathBuf {
    installed(home).unwrap_or_else(|| std::env::current_exe().unwrap_or_default())
}

/// Claude Code's own command. Never one that lies beside hive: a download folder can hold anything.
pub fn claude_program(home: &Path) -> Option<PathBuf> {
    let names: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
    };
    let usual = [".local/bin", "AppData/Roaming/npm"].map(|d| home.join(d));
    let program = program(home);
    let own: Vec<&Path> = program.parent().into_iter().collect();
    crate::programs::find(names, &usual, &own)
}

fn link(file: &Path, folder: &Path) -> Link {
    let text = match crate::vault_files::read_optional(file) {
        Ok(Some(text)) => text,
        Ok(None) if folder.is_dir() => return Link::Off,
        Ok(None) => return Link::Absent,
        Err(_) => return Link::Unreadable,
    };
    link_in(&text, file)
}

/// What `text` says, which is the content of `file` or was that before.
pub fn link_in(text: &str, file: &Path) -> Link {
    let toml = file.extension().is_some_and(|e| e == "toml");
    match if toml {
        from_toml(text)
    } else {
        from_json(text)
    } {
        Err(()) => Link::Unreadable,
        Ok(None) => Link::Off,
        Ok(Some(command)) => judge(&command),
    }
}

/// The place of the first mistake in a JSON file. The place only: such a file holds keys, and a mistake can lie in one.
fn fault(home: &Path, agent: &Known) -> Option<String> {
    let text = crate::vault_files::read_optional(&home.join(agent.file)).ok()??;
    let text = text.trim_start_matches('\u{feff}');
    if agent.file.ends_with(".toml") || text.trim().is_empty() {
        return None;
    }
    let wrong = serde_json::from_str::<serde::de::IgnoredAny>(text).err()?;
    Some(format!("line {}, column {}", wrong.line(), wrong.column()))
}

/// The program and arguments of the `hive` entry.
fn from_json(text: &str) -> Result<Option<Vec<String>>, ()> {
    let text = text.trim_start_matches('\u{feff}');
    if text.trim().is_empty() {
        return Ok(None);
    }
    let all: Value = serde_json::from_str(text).map_err(|_| ())?;
    let Some(entry) = all.pointer("/mcpServers/hive") else {
        return Ok(None);
    };
    let words = |v: &Value| match v {
        Value::String(s) => vec![s.clone()],
        Value::Array(a) => a
            .iter()
            .filter_map(|x| x.as_str().map(Into::into))
            .collect(),
        _ => Vec::new(),
    };
    Ok(Some(
        [words(&entry["command"]), words(&entry["args"])].concat(),
    ))
}

fn from_toml(text: &str) -> Result<Option<Vec<String>>, ()> {
    let all = crate::common::parse_toml_config(text);
    let Some(command) = all.get("mcp_servers.hive.command") else {
        return Ok(None);
    };
    let args = all.get("mcp_servers.hive.args").map(String::as_str);
    let mut words = vec![command.replace("\\\\", "\\")];
    // an array in one line, in either kind of quotes
    let quoted = regex::Regex::new(r#""([^"]*)"|'([^']*)'"#).expect("static regex");
    let found = quoted.captures_iter(args.unwrap_or_default());
    words.extend(found.filter_map(|c| Some(c.get(1).or(c.get(2))?.as_str().to_string())));
    Ok(Some(words))
}

fn judge(command: &[String]) -> Link {
    let Some((program, args)) = command.split_first() else {
        return Link::Other;
    };
    let name = |p: &str| {
        let last = p.rsplit(['/', '\\']).next().unwrap_or_default();
        last.to_ascii_lowercase()
    };
    if args.iter().any(|a| name(a) == "hive.py") {
        return Link::Launcher;
    }
    if !matches!(name(program).as_str(), "hive" | "hive.exe") {
        return Link::Other;
    }
    // a bare name is found through PATH, which another program can see differently
    let bare = !program.contains(['/', '\\']);
    if bare || Path::new(program).is_file() {
        Link::Connected
    } else {
        Link::Broken
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_states_of_agents() {
        let home = std::env::temp_dir().join(format!("hive-agents-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        for dir in [".claude", ".codex", ".gemini/config", ".cursor", "bin"] {
            fs::create_dir_all(home.join(dir)).unwrap();
        }
        let exe = home.join("bin/hive.exe");
        fs::write(&exe, "").unwrap();
        let exe = exe.display().to_string().replace('\\', "/");
        let states = |want: [Link; 4]| {
            let seen = BTreeMap::from([("codex".to_string(), "2026-12-23T10:00:00".to_string())]);
            let found = detect_in(&home, &seen);
            assert_eq!(found.iter().map(|a| a.link).collect::<Vec<_>>(), want);
            assert_eq!(found[1].seen, "2026-12-23T10:00:00");
            let shown = serde_json::to_string(&found).unwrap();
            assert!(
                !shown.contains("sk-other"),
                "a key of another server: {shown}"
            );
        };
        states([Link::Off, Link::Off, Link::Absent, Link::Off]);

        let json = |command: &str, args: &str| {
            format!(
                r#"{{"mcpServers":{{"x":{{"env":{{"KEY":"sk-other"}}}},"hive":{{"command":"{command}","args":{args},"env":{{"K":"sk-other"}}}}}}}}"#
            )
        };
        fs::write(home.join(".claude.json"), json(&exe, r#"["serve"]"#)).unwrap();
        fs::write(
            home.join(".codex/config.toml"),
            "[mcp_servers.hive]\ncommand = \"C:\\\\Python\\\\python.exe\"\nargs = [\"-I\", 'D:\\x\\hive.py', \"serve\"]\n[mcp_servers.hive.env]\nK = \"sk-other\"\n",
        )
        .unwrap();
        let gemini = home.join(".gemini/config/mcp_config.json");
        fs::write(&gemini, json("C:/gone/hive.exe", r#"["serve"]"#)).unwrap();
        fs::write(home.join(".cursor/mcp.json"), "{ not json").unwrap();
        states([
            Link::Connected,
            Link::Launcher,
            Link::Broken,
            Link::Unreadable,
        ]);
        let faults: Vec<_> = detect_in(&home, &BTreeMap::new())
            .into_iter()
            .map(|a| a.fault)
            .collect();
        assert_eq!(faults, [None, None, None, Some("line 1, column 3".into())]);

        fs::write(&gemini, json("node", r#"["evil.js"]"#)).unwrap();
        fs::write(home.join(".cursor/mcp.json"), "").unwrap();
        states([Link::Connected, Link::Launcher, Link::Other, Link::Off]);

        // the entry to paste names the installed program, wherever it was put
        let share = home.join(".local/share/hive");
        fs::create_dir_all(&share).unwrap();
        fs::write(
            share.join("install-dir.txt"),
            home.join("bin").display().to_string(),
        )
        .unwrap();
        fs::write(
            home.join("bin")
                .join(format!("hive{}", std::env::consts::EXE_SUFFIX)),
            "",
        )
        .unwrap();
        let pasted = &detect_in(&home, &BTreeMap::new())[0].settings;
        assert!(
            pasted.contains("/bin/hive")
                && pasted.contains(&home.file_name().unwrap().to_string_lossy()[..]),
            "{pasted}"
        );
        let _ = fs::remove_dir_all(&home);
    }
}
