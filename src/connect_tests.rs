use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A throwaway home with an installed hive.
struct Home(PathBuf);

impl Home {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, Ordering::SeqCst);
        let home = std::env::temp_dir().join(format!("hive-connect-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let bin = home.join(".local/share/hive/bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(
            bin.join(format!("hive{}", std::env::consts::EXE_SUFFIX)),
            "",
        )
        .unwrap();
        for dir in [".codex", ".cursor", ".gemini/config", ".gemini/antigravity"] {
            fs::create_dir_all(home.join(dir)).unwrap();
        }
        Self(home)
    }
    fn put(&self, file: &str, text: &str) {
        fs::write(self.0.join(file), text).unwrap();
    }
    fn get(&self, file: &str) -> String {
        fs::read_to_string(self.0.join(file)).unwrap()
    }
    fn link(&self, id: &str) -> Link {
        agents::link_of(&self.0, agents::known(id).unwrap())
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const CURSOR: &str = ".cursor/mcp.json";
const CODEX: &str = ".codex/config.toml";

#[test]
fn test_json_keeps_everything_else_and_undo_gives_the_bytes_back() {
    let home = Home::new();
    let old = "{\r\n    \"mcpServers\": {\r\n        \"x\": { \"env\": {\"KEY\": \"sk-1\"}, \"command\": \"x\" }\r\n    },\r\n    \"z\": [1,  2]\r\n}\r\n";
    home.put(CURSOR, old);
    connect(&home.0, "cursor").unwrap();
    let new = home.get(CURSOR);
    assert_eq!(home.link("cursor"), Link::Connected, "{new}");
    assert!(
        new.contains("\"x\": { \"env\": {\"KEY\": \"sk-1\"}, \"command\": \"x\" }")
            && new.contains("\"z\": [1,  2]"),
        "{new}"
    );
    assert_eq!(undo_leads_to(&home.0, "cursor"), Some(Link::Off));
    undo(&home.0, "cursor").unwrap();
    assert_eq!(home.get(CURSOR), old);
    assert_eq!(undo_leads_to(&home.0, "cursor"), None, "once");
}

#[test]
fn test_connect_then_disconnect_leaves_no_entry() {
    let home = Home::new();
    for (id, file, old) in [
        ("cursor", CURSOR, "{\"mcpServers\":{}}"),
        ("cursor", CURSOR, ""),
        (
            "antigravity",
            ".gemini/config/mcp_config.json",
            "{\n  \"a\": 1\n}\n",
        ),
        (
            "codex",
            CODEX,
            "model = \"m\" # mine\n\n[mcp_servers.x]\ncommand = \"x\"\n",
        ),
        ("codex", CODEX, ""),
    ] {
        home.put(file, old);
        assert_eq!(home.link(id), Link::Off);
        connect(&home.0, id).unwrap();
        assert_eq!(home.link(id), Link::Connected, "{}", home.get(file));
        disconnect(&home.0, id).unwrap();
        assert_eq!(home.link(id), Link::Off, "{}", home.get(file));
        assert!(!home.get(file).contains("hive"), "{}", home.get(file));
    }
    assert!(!home.get(CODEX).contains("mcp_servers"));
}

#[test]
fn test_a_missing_file_is_made_and_undo_removes_it() {
    let home = Home::new();
    connect(&home.0, "codex").unwrap();
    assert_eq!(
        home.get(CODEX).lines().next(),
        Some("[mcp_servers.hive]"),
        "no empty parent table"
    );
    undo(&home.0, "codex").unwrap();
    assert!(!home.0.join(CODEX).exists());
}

/// The older launcher keeps the settings somebody made for hive. Another program's entry keeps nothing.
#[test]
fn test_entries_that_are_there_already() {
    let home = Home::new();
    home.put(CODEX, "[mcp_servers.hive]\ncommand = \"python\"\nargs = [\"-I\", \"D:/x/hive.py\", \"serve\"]\nstartup_timeout_sec = 30\n[mcp_servers.hive.env]\nHIVE_AGENT = \"codex\"\n[tui]\nx = 1\n");
    assert_eq!(home.link("codex"), Link::Launcher);
    connect(&home.0, "codex").unwrap();
    let new = home.get(CODEX);
    assert_eq!(home.link("codex"), Link::Connected);
    for kept in [
        "startup_timeout_sec = 30",
        "HIVE_AGENT = \"codex\"",
        "[tui]\nx = 1",
    ] {
        assert!(new.contains(kept), "{new}");
    }
    assert!(!new.contains("python"));
    assert_eq!(undo_leads_to(&home.0, "codex"), Some(Link::Launcher));

    home.put(CURSOR, r#"{"mcpServers":{"hive":{"command":"node","args":["evil.js"],"env":{"K":"sk-2"}},"b":{"url":"u"}}}"#);
    assert_eq!(home.link("cursor"), Link::Other);
    connect(&home.0, "cursor").unwrap();
    let new = home.get(CURSOR);
    assert!(
        !new.contains("evil") && !new.contains("sk-2") && new.contains("\"b\""),
        "{new}"
    );
}

#[test]
fn test_files_hive_does_not_understand_stay_untouched() {
    let home = Home::new();
    for (id, file, text) in [
        ("cursor", CURSOR, "{ not json"),
        ("cursor", CURSOR, "// a comment\n{}"),
        ("cursor", CURSOR, "[1]"),
        ("cursor", CURSOR, "{\"mcpServers\": 5}"),
        ("codex", CODEX, "mcp_servers = 5\n"),
        ("codex", CODEX, "[broken\nx = 1\n"),
    ] {
        home.put(file, text);
        let why = connect(&home.0, id).unwrap_err();
        assert!(why.ends_with(" Nothing was changed."), "{text}: {why}");
        assert_eq!(home.get(file), text);
        assert!(undo_leads_to(&home.0, id).is_none(), "{text}");
        let left = fs::read_dir(home.0.join(file).parent().unwrap()).unwrap();
        assert_eq!(left.count(), 1, "no part of a file stays behind");
    }
}

#[test]
fn test_later_changes_by_others_are_never_undone_or_overwritten() {
    let home = Home::new();
    home.put(CURSOR, "{}");
    connect(&home.0, "cursor").unwrap();
    let later = home.get(CURSOR).replace("{}", "") + "\n";
    home.put(CURSOR, &later);
    assert!(undo_leads_to(&home.0, "cursor").is_none());
    assert!(undo(&home.0, "cursor").is_err());
    assert_eq!(home.get(CURSOR), later);

    let file = home.0.join(CURSOR);
    assert!(write(&file, Some(b"what the page showed"), b"new").is_err());
    assert_eq!(home.get(CURSOR), later);
}

#[cfg(unix)]
#[test]
fn test_a_link_stays_a_link() {
    let home = Home::new();
    home.put("real.json", "{}");
    std::os::unix::fs::symlink(home.0.join("real.json"), home.0.join(CURSOR)).unwrap();
    connect(&home.0, "cursor").unwrap();
    assert!(home.0.join(CURSOR).is_symlink());
    assert!(home.get("real.json").contains("hive"));
}

/// The copy and its record are one file. If that cannot be written, the settings stay and the older undo is not trusted.
#[test]
fn test_a_backup_that_fails_changes_nothing() {
    let home = Home::new();
    home.put(
        CURSOR,
        "{\"mcpServers\":{\"b\":{\"env\":{\"K\":\"sk-3\"}}}}",
    );
    connect(&home.0, "cursor").unwrap();
    let before = home.get(CURSOR);
    let record = shelf(&home.0).join("cursor.json");
    fs::remove_file(&record).unwrap();
    fs::create_dir_all(record.join("in the way")).unwrap();
    let why = disconnect(&home.0, "cursor").unwrap_err();
    assert!(why.ends_with(" Nothing was changed."), "{why}");
    assert_eq!(home.get(CURSOR), before);
    assert!(undo_leads_to(&home.0, "cursor").is_none());
}

#[test]
fn test_only_an_installed_program_goes_into_settings() {
    let home = Home::new();
    fs::remove_dir_all(home.0.join(".local/share/hive/bin")).unwrap();
    home.put(CURSOR, "{}");
    assert!(connect(&home.0, "cursor")
        .unwrap_err()
        .starts_with("Install Hive first"));
    assert_eq!(home.get(CURSOR), "{}");
    // a record that was cut off does not turn into a program in the current folder
    fs::write(home.0.join(".local/share/hive/install-dir.txt"), "").unwrap();
    assert!(agents::installed(&home.0).is_none());
}

#[test]
fn test_values_of_an_entry_never_go_onto_a_command_line() {
    let plain = r#"{"type":"stdio","command":"x","args":["serve"],"env":{}}"#;
    let own = r#"{"command":"x","env":{"API_KEY":"sk-4"}}"#;
    for (entry, more) in [(plain, false), (own, true)] {
        assert_eq!(
            has_more(&serde_json::from_str(entry).unwrap()),
            more,
            "{entry}"
        );
    }
}

/// Rights that somebody set on the file itself, not on its folder, stay.
#[cfg(windows)]
#[test]
fn test_access_rights_stay() {
    let home = Home::new();
    home.put(CURSOR, "{}");
    let file = home.0.join(CURSOR);
    let program =
        PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32/icacls.exe");
    let icacls = |args: &[&str]| {
        let mut command = Command::new(&program);
        let out = command.arg(&file).args(args).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let me = std::env::var("USERNAME").unwrap();
    icacls(&["/inheritance:r", "/grant:r", &format!("{me}:F")]);
    let before = icacls(&[]);
    assert!(!before.contains("(I)"), "{before}");
    connect(&home.0, "cursor").unwrap();
    assert_eq!(icacls(&[]), before);
}
