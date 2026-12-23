//! Whether each agent on this PC is set up to use hive, read from its own settings file. Read only, and nothing of the file
//! leaves this module but the state of hive's entry: such files hold the keys of other servers.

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

#[derive(Debug, Serialize)]
pub struct AgentState {
    pub id: &'static str,
    pub name: &'static str,
    pub link: Link,
    /// Where its settings are, from the home folder on.
    pub file: &'static str,
    /// Time of its last ledger row, empty when there is none.
    pub seen: String,
    /// The entry to paste, with this program's path.
    pub settings: String,
}

/// (id in `clients`, name, settings file, folder that shows it is installed). For Claude Code the file of its user
/// scope, which counts in every project.
const KNOWN: [(&str, &str, &str, &str); 4] = [
    ("claude", "Claude Code", ".claude.json", ".claude"),
    ("codex", "Codex", ".codex/config.toml", ".codex"),
    (
        "antigravity",
        "Antigravity",
        ".gemini/config/mcp_config.json",
        ".gemini/antigravity",
    ),
    ("cursor", "Cursor", ".cursor/mcp.json", ".cursor"),
];

pub fn detect_all(seen: &BTreeMap<String, String>) -> Vec<AgentState> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    detect_in(&home.map(PathBuf::from).unwrap_or_default(), seen)
}

fn detect_in(home: &Path, seen: &BTreeMap<String, String>) -> Vec<AgentState> {
    let program = installed(home);
    let quoted = Value::from(program.display().to_string().replace('\\', "/")).to_string();
    let settings = |id: &str| {
        let client = crate::clients::CLIENTS.iter().find(|c| c.id == id);
        client.map(|c| c.settings(&quoted)).unwrap_or_default()
    };
    KNOWN
        .iter()
        .map(|&(id, name, file, folder)| AgentState {
            id,
            name,
            link: link(&home.join(file), &home.join(folder)),
            file,
            seen: seen.get(id).cloned().unwrap_or_default(),
            settings: settings(id),
        })
        .collect()
}

/// The program agents should start: the installed one, and this one only when none is. A copy that was started from
/// Downloads would be gone after a clean-up.
fn installed(home: &Path) -> PathBuf {
    let share = home.join(".local").join("share").join("hive");
    let folder = std::fs::read_to_string(share.join("install-dir.txt"));
    let folder = folder.map_or_else(|_| share.join("bin"), PathBuf::from);
    let program = folder.join(format!("hive{}", std::env::consts::EXE_SUFFIX));
    if program.is_file() {
        program
    } else {
        std::env::current_exe().unwrap_or_default()
    }
}

fn link(file: &Path, folder: &Path) -> Link {
    let text = match crate::vault_files::read_optional(file) {
        Ok(Some(text)) => text,
        Ok(None) if folder.is_dir() => return Link::Off,
        Ok(None) => return Link::Absent,
        Err(_) => return Link::Unreadable,
    };
    let toml = file.extension().is_some_and(|e| e == "toml");
    match if toml {
        from_toml(&text)
    } else {
        from_json(&text)
    } {
        Err(()) => Link::Unreadable,
        Ok(None) => Link::Off,
        Ok(Some(command)) => judge(&command),
    }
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
