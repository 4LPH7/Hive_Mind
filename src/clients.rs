//! The clients hive knows, in one table: for the installer, for the `agent` of a note, and to tell who is connected. The
//! settings follow each client's own documentation, which docs/setup.md links to.

pub struct Client {
    /// What `install --agents` and the `agent:` line of a note call it.
    pub id: &'static str,
    /// Its name, then ` / ` and where its settings go.
    pub label: &'static str,
    /// Other names it goes by, as `name_in` writes them.
    names: &'static [&'static str],
    /// Its settings for hive; CMD stands for the quoted path of the program.
    settings: &'static str,
}

const COMMON: &str = r#"{"mcpServers":{"hive":{"command":CMD,"args":["serve"]}}}"#;
/// `tools` is needed here: it says which of the server's tools Copilot may use.
const COPILOT: &str =
    r#"{"mcpServers":{"hive":{"type":"stdio","command":CMD,"args":["serve"],"tools":["*"]}}}"#;

/// `find` takes the first that fits: the session files of the first two carry the name of the project, which can be the
/// name of another client, and Cursor calls itself `cursor-vscode`.
pub const CLIENTS: &[Client] = &[
    Client {
        id: "claude",
        label: "Claude Code / .mcp.json",
        names: &[],
        settings: COMMON,
    },
    Client {
        id: "codex",
        label: "Codex / ~/.codex/config.toml",
        names: &[],
        settings: "[mcp_servers.hive]\ncommand = CMD\nargs = [\"serve\"]",
    },
    Client {
        id: "antigravity",
        label: "Antigravity / ~/.gemini/config/mcp_config.json",
        names: &["gemini"],
        settings: COMMON,
    },
    Client {
        id: "cursor",
        label: "Cursor, now Grok Build / ~/.cursor/mcp.json",
        names: &["grok"],
        settings: COMMON,
    },
    Client {
        id: "vscode",
        label: "VS Code / ~/.copilot/mcp-config.json",
        names: &["visual-studio-code"],
        settings: COPILOT,
    },
    Client {
        id: "copilot",
        label: "GitHub Copilot CLI / ~/.copilot/mcp-config.json",
        names: &[],
        settings: COPILOT,
    },
    Client {
        id: "devin",
        label: "Devin Desktop, once Windsurf / ~/.config/devin/mcp_config.json, on Windows %APPDATA%\\devin\\mcp_config.json",
        names: &["windsurf"],
        settings: COMMON,
    },
    Client {
        id: "zed",
        label: "Zed / ~/.config/zed/settings.json, on Windows %APPDATA%\\Zed\\settings.json",
        names: &[],
        settings: r#"{"context_servers":{"hive":{"command":CMD,"args":["serve"]}}}"#,
    },
    Client {
        id: "opencode",
        label: "OpenCode 2 / ~/.config/opencode/opencode.json",
        names: &[],
        settings: r#"{"mcp":{"servers":{"hive":{"type":"local","command":[CMD,"serve"]}}}}"#,
    },
    Client {
        id: "kiro",
        label: "Kiro / ~/.kiro/settings/mcp.json",
        names: &[],
        settings: COMMON,
    },
    Client {
        id: "junie",
        label: "JetBrains Junie / ~/.junie/mcp/mcp.json",
        names: &[],
        settings: COMMON,
    },
    Client {
        id: "trae",
        label: "TRAE / MCP settings under Raw Config (JSON), or .trae/mcp.json in a project",
        names: &[],
        settings: COMMON,
    },
    Client {
        id: OTHER,
        label: "Other MCP clients / stdio command and arguments",
        names: &[],
        settings: r#"{"command":CMD,"args":["serve"]}"#,
    },
];

/// Stands for every client without a row of its own, so it is nobody's name.
const OTHER: &str = "stdio";

impl Client {
    pub fn settings(&self, quoted_program: &str) -> String {
        self.settings.replace("CMD", quoted_program)
    }
}

pub fn ids() -> Vec<&'static str> {
    CLIENTS.iter().map(|c| c.id).collect()
}

/// `hint` in small letters, with a hyphen for everything that is no letter or digit.
fn name_in(hint: &str) -> String {
    let plain = |c: char| match c.to_ascii_lowercase() {
        c if c.is_ascii_alphanumeric() => c,
        _ => '-',
    };
    hint.chars().map(plain).collect()
}

/// The client that `hint` names: what it calls itself over MCP, or the path of its session file.
pub fn find(hint: &str) -> Option<&'static str> {
    let hint = format!("-{}-", name_in(hint));
    let known = CLIENTS.iter().filter(|c| c.id != OTHER);
    known
        .filter(|c| {
            let mut names = c.names.iter().chain([&c.id]);
            names.any(|name| hint.contains(&format!("-{name}-")))
        })
        .map(|c| c.id)
        .next()
}

/// The name for a client hive does not know, from what it calls itself.
pub fn label(hint: &str) -> Option<String> {
    let label: String = name_in(hint).chars().take(40).collect();
    let label = label.trim_matches('-').to_string();
    (!label.is_empty()).then_some(label)
}

/// Can stand in the `agent:` line of a note: `user`, a client from the table, or any other in the same form. Only
/// `unknown` is refused, since it says that nobody could tell.
pub fn is_agent(name: &str) -> bool {
    label(name).is_some_and(|l| l == name) && name != "unknown"
}

/// An agent hive knows. For any other, lint asks to check the spelling.
pub fn is_known_agent(name: &str) -> bool {
    name == "user" || CLIENTS.iter().any(|c| c.id == name && name != OTHER)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names that clients send over MCP, from their source or from
    /// https://github.com/apify/mcp-client-capabilities, and paths of session files.
    #[test]
    fn test_clients_are_recognized() {
        for (hint, id) in [
            ("claude-code", Some("claude")),
            ("claude-ai", Some("claude")),
            ("codex-mcp-client", Some("codex")),
            ("Codex", Some("codex")),
            ("antigravity-client", Some("antigravity")),
            ("Antigravity IDE", Some("antigravity")),
            ("gemini-cli-mcp-client", Some("antigravity")),
            ("cursor-vscode", Some("cursor")),
            ("Visual Studio Code", Some("vscode")),
            ("github-copilot-developer", Some("copilot")),
            ("JetBrains-IU-copilot-intellij", Some("copilot")),
            ("windsurf-client", Some("devin")),
            ("Zed", Some("zed")),
            ("opencode", Some("opencode")),
            ("goose", None),
            ("authorized-client", None),
            ("stdio", None),
            (
                "/home/x/.claude/projects/-home-x-codex-app/1.jsonl",
                Some("claude"),
            ),
            (
                r"C:\Users\x\.codex\sessions\2026\12\23\r.jsonl",
                Some("codex"),
            ),
            (
                "/home/x/.gemini/antigravity/brain/1.jsonl",
                Some("antigravity"),
            ),
            ("/tmp/t.jsonl", None),
        ] {
            assert_eq!(find(hint), id, "{hint}");
        }
    }

    #[test]
    fn test_agent_names() {
        for id in ids().into_iter().filter(|id| *id != OTHER).chain(["user"]) {
            assert!(is_agent(id) && is_known_agent(id), "{id}");
        }
        assert!(is_agent("goose") && !is_known_agent("goose"));
        for bad in [
            "",
            "unknown",
            "Claude",
            "claude code",
            "-x",
            "a\nb",
            &"a".repeat(41),
        ] {
            assert!(!is_agent(bad), "{bad:?}");
        }
    }

    /// The places that cannot read the table name the same clients.
    #[test]
    fn test_docs_and_scripts_know_the_clients() {
        let table = include_str!("../docs/setup.md");
        for id in ids() {
            assert!(
                table.contains(&format!("\n| `{id}` |")),
                "docs/setup.md: {id}"
            );
        }
        let asked = format!("Export guides for {} (", ids().join(", "));
        assert!(
            include_str!("../scripts/setup.cjs").contains(&asked),
            "{asked}"
        );
        // this page builds a command for the released installer, which can be older than the table
        let page = include_str!("../docs/index.html");
        let list = page.split("Object.entries({").nth(1).unwrap();
        let list = list.split("})").next().unwrap();
        for entry in list.split(',') {
            let id = entry.split(':').next().unwrap();
            assert!(ids().contains(&id), "docs/index.html: {id}");
        }
    }
}
