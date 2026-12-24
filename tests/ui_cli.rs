//! `hive ui` as a browser sees it, against the real binary in a throwaway home.

use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

struct Page {
    child: Child,
    port: u16,
    code: String,
}

impl Drop for Page {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn lab(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("hive_ui_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("home")).unwrap();
    fs::create_dir_all(root.join("projects")).unwrap();
    root
}

fn hive(root: &Path) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_hive"));
    for var in ["USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA"] {
        cmd.env(var, root.join("home"));
    }
    cmd.env_remove("XDG_CONFIG_HOME")
        // no real agent command can be found and run
        .env("PATH", root.join("home"))
        .env("HIVE_VAULT", root.join("vault"))
        .env("HIVE_PROJECTS", root.join("projects"))
        .env("HIVE_DB", root.join("hive.sqlite"))
        .env("HIVE_LEDGER", root.join("ledger.jsonl"))
        .env("HIVE_ACE_STATE", root.join("ace.json"));
    cmd
}

fn open(root: &Path) -> Page {
    open_as(&mut hive(root))
}

fn open_as(command: &mut Command) -> Page {
    let mut child = command
        .args(["ui", "--no-open"])
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let link = lines
        .find_map(|l| {
            l.unwrap()
                .strip_prefix("http://127.0.0.1:")
                .map(String::from)
        })
        .expect("a link");
    let (port, code) = link.split_once("/#").unwrap();
    Page {
        port: port.parse().unwrap(),
        code: code.into(),
        child,
    }
}

impl Page {
    /// (status, whole answer)
    fn ask(&self, method: &str, path: &str, headers: &str) -> (u16, String) {
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        let host = format!("Host: 127.0.0.1:{}\r\n", self.port);
        write!(stream, "{method} {path} HTTP/1.1\r\n{host}{headers}\r\n").unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        (answer[9..12].parse().unwrap(), answer)
    }

    /// A click: (status, answer).
    fn click(
        &self,
        token: &str,
        action: &str,
        data: serde_json::Value,
    ) -> (u16, serde_json::Value) {
        let hex: String = data
            .to_string()
            .bytes()
            .map(|b| format!("%{b:02X}"))
            .collect();
        let (status, answer) = self.ask("POST", action, &format!("{token}X-Hive-Data: {hex}\r\n"));
        (status, body(&answer))
    }

    fn sign_in(&self) -> String {
        let (status, answer) = self.ask(
            "POST",
            "/api/session",
            &format!("X-Hive-Code: {}\r\n", self.code),
        );
        assert_eq!(status, 200, "{answer}");
        let token = answer.split("\"token\":\"").nth(1).unwrap();
        format!(
            "Authorization: Bearer {}\r\n",
            token.split('"').next().unwrap()
        )
    }
}

fn body(answer: &str) -> serde_json::Value {
    serde_json::from_str(answer.split_once("\r\n\r\n").unwrap().1).unwrap()
}

#[test]
fn test_page_from_sign_in_to_quit() {
    let root = lab("full");
    let project = root.join("vault/projects/demo");
    fs::create_dir_all(&project).unwrap();
    let note = |kind: &str, date: &str, title: &str| {
        format!("---\ntype: {kind}\nproject: demo\nagent: claude\nstatus: active\nupdated: {date}\nsource: x\n---\n# {title}\n")
    };
    fs::write(
        project.join("_memory.md"),
        note("project-memory", "2026-12-01", "<img src=x>"),
    )
    .unwrap();
    fs::write(
        project.join("later.md"),
        note("note", "2026-12-05", "Later"),
    )
    .unwrap();
    fs::write(project.join("bad.md"), [0xff, 0xfe, 0x00]).unwrap();

    let mut page = open(&root);
    let (status, html) = page.ask("GET", "/", "");
    assert_eq!(status, 200);
    assert!(html.contains("default-src 'none'") && html.contains("frame-ancestors 'none'"));
    assert_eq!(page.ask("GET", "/api/home", "").0, 401);

    let token = page.sign_in();
    let again = format!("X-Hive-Code: {}\r\n", page.code);
    assert_eq!(page.ask("POST", "/api/session", &again).0, 401, "one use");

    let (status, home) = page.ask("GET", "/api/home", &token);
    assert_eq!(status, 200, "{home}");
    let body = body(&home);
    assert_eq!(body["health"]["notes"], 2);
    assert_eq!(body["health"]["unreadable"][0], "projects/demo/bad.md");
    assert_eq!(body["projects"][0]["slug"], "demo");
    assert_eq!(body["projects"][0]["newer"], 1);
    assert!(!home.contains("<img"), "no text of a note: {home}");
    assert!(
        !root.join("ledger.jsonl").exists(),
        "looking leaves no trace"
    );

    let evil = format!("{token}Origin: https://evil.test\r\n");
    assert_eq!(page.ask("POST", "/api/quit", &evil).0, 403);
    assert_eq!(page.ask("POST", "/api/quit", &token).0, 200);
    assert!(page.child.wait().unwrap().success());
    drop(page);
    let _ = fs::remove_dir_all(&root);
}

/// With the vault gone (an unplugged disk, a typo), a refresh would delete every note from the shared index.
#[test]
fn test_page_without_a_vault_leaves_the_index_alone() {
    let root = lab("gone");
    fs::create_dir_all(root.join("vault")).unwrap();
    fs::write(root.join("vault/a.md"), "# Gearbox\n").unwrap();
    assert!(hive(&root).arg("status").output().unwrap().status.success());
    fs::rename(root.join("vault"), root.join("moved")).unwrap();
    let before = fs::read(root.join("hive.sqlite")).unwrap();

    let page = open(&root);
    let (status, home) = page.ask("GET", "/api/home", &page.sign_in());
    assert_eq!(status, 200);
    assert!(home.contains("is not a folder"), "{home}");
    drop(page);
    assert_eq!(fs::read(root.join("hive.sqlite")).unwrap(), before);
    let _ = fs::remove_dir_all(&root);
}

/// Nothing is chosen yet: the first page suggests folders, sets hive up there and hands over to the installed program, which
/// then connects an agent. The real Start menu stays out of it.
#[test]
fn test_first_start() {
    let root = lab("first");
    let (notes, code, home) = (root.join("My notes"), root.join("code"), root.join("home"));
    fs::create_dir_all(notes.join("projects/demo")).unwrap();
    fs::create_dir_all(home.join("obsidian")).unwrap();
    fs::create_dir_all(home.join(".codex")).unwrap();
    fs::write(notes.join("projects/demo/_memory.md"), "# Mine\n").unwrap();
    let list = serde_json::json!({ "vaults": { "a": { "path": notes } } });
    fs::write(home.join("obsidian/obsidian.json"), list.to_string()).unwrap();
    let mut first = hive(&root);
    for var in ["HIVE_VAULT", "HIVE_PROJECTS"] {
        first.env_remove(var);
    }
    let mut page = open_as(&mut first);
    let token = page.sign_in();
    let start = body(&page.ask("GET", "/api/home", &token).1);
    assert_eq!(
        start["setup"]["vaults"][0]["path"],
        notes.display().to_string()
    );
    assert_eq!(start["setup"]["vaults"][0]["count"], 1);
    assert!(
        !root.join("hive.sqlite").exists(),
        "no index before there is a vault"
    );

    let seen = page.click(
        &token,
        "/api/look",
        serde_json::json!({ "vault": "notes", "projects": code }),
    );
    assert!(seen.1["vault"]["problem"].is_string() && seen.1["projects"]["problem"].is_null());
    let relative = serde_json::json!({ "vault": "notes", "projects": code });
    assert_eq!(page.click(&token, "/api/setup", relative).0, 409);
    assert!(!home.join(".config/hive/config.toml").exists());

    let wish = serde_json::json!({ "vault": notes, "projects": code, "demo": true });
    let (status, next) = page.click(&token, "/api/setup", wish);
    assert_eq!(status, 200, "{next}");
    let link = next["next"]
        .as_str()
        .unwrap()
        .strip_prefix("http://127.0.0.1:")
        .unwrap();
    let (port, one_time) = link.split_once("/#").unwrap();
    let installed = Installed {
        port: port.parse().unwrap(),
        code: one_time.into(),
    };
    let demo = fs::read_to_string(notes.join("projects/demo/_memory.md")).unwrap();
    assert_eq!(demo, "# Mine\n", "a note that is there stays");
    assert_eq!(page.ask("POST", "/api/quit", &token).0, 200);
    page.child.wait().unwrap();

    // from here on it is the installed program
    let token = installed.page(|p| p.sign_in());
    let home_page = installed.page(|p| body(&p.ask("GET", "/api/home", &token).1));
    assert_eq!(home_page["folders"]["installed"], true, "{home_page}");
    assert_eq!(home_page["health"]["notes"], 1);
    let codex = serde_json::json!({ "agent": "codex" });
    let (status, after) = installed.page(|p| p.click(&token, "/api/connect", codex.clone()));
    assert_eq!(
        (status, &after["agents"][1]["link"]),
        (200, &"connected".into())
    );
    assert_eq!(after["agents"][1]["undo"], "off", "where undo leads");
    let settings = fs::read_to_string(home.join(".codex/config.toml")).unwrap();
    assert!(
        settings.contains(".local/share/hive/bin/hive"),
        "{settings}"
    );
    assert_eq!(
        installed
            .page(|p| p.click(&token, "/api/undo", codex.clone()))
            .0,
        200
    );
    assert!(!home.join(".codex/config.toml").exists());
    // the page names a place by its role, never by a path
    for wish in [
        serde_json::json!({ "place": "memory", "project": "../.." }),
        serde_json::json!({ "place": "memory", "project": "nobody" }),
        serde_json::json!({ "place": "C:\\Windows" }),
    ] {
        let (status, _) = installed.page(|p| p.click(&token, "/api/open", wish.clone()));
        assert_eq!(status, 409, "{wish}");
    }
    // motion off is remembered by hive: the page has another address next time
    for calm in [true, false] {
        let wish = serde_json::json!({ "calm": calm });
        assert_eq!(
            installed.page(|p| p.click(&token, "/api/calm", wish)).0,
            200
        );
        let now = installed.page(|p| body(&p.ask("GET", "/api/home", &token).1));
        assert_eq!(now["calm"], calm);
    }
    let nobody = serde_json::json!({ "agent": "../../x" });
    assert_eq!(
        installed
            .page(|p| p.click(&token, "/api/connect", nobody))
            .0,
        409
    );
    assert_eq!(
        installed.page(|p| p.ask("POST", "/api/quit", &token)).0,
        200
    );
    std::thread::sleep(std::time::Duration::from_millis(300));
    let _ = fs::remove_dir_all(&root);
}

/// A page whose program this test did not start itself.
struct Installed {
    port: u16,
    code: String,
}

impl Installed {
    fn page<T>(&self, act: impl FnOnce(&Page) -> T) -> T {
        let child = Command::new(env!("CARGO_BIN_EXE_hive"))
            .arg("--version")
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        act(&Page {
            child,
            port: self.port,
            code: self.code.clone(),
        })
    }
}

/// Closing the window closes the request that it keeps open, and hive ends with it.
#[test]
fn test_hive_ends_with_its_window() {
    let root = lab("window");
    fs::create_dir_all(root.join("vault")).unwrap();
    let mut page = open(&root);
    let token = page.sign_in();
    let window = |page: &Page| {
        let mut stream = TcpStream::connect(("127.0.0.1", page.port)).unwrap();
        write!(
            stream,
            "GET /api/stay HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n{token}\r\n",
            page.port
        )
        .unwrap();
        let mut head = [0u8; 12];
        stream.read_exact(&mut head).unwrap();
        assert_eq!(&head, b"HTTP/1.1 200");
        stream
    };
    let first = window(&page);
    drop(first);
    let again = window(&page); // only reloaded
    std::thread::sleep(std::time::Duration::from_secs(6));
    assert!(
        page.child.try_wait().unwrap().is_none(),
        "the window is still open"
    );
    drop(again);
    assert!(page.child.wait().unwrap().success());
    let _ = fs::remove_dir_all(&root);
}

/// Windows takes a library from the folder of the program first, and that can be a download folder.
#[cfg(all(windows, target_env = "msvc"))]
#[test]
fn test_the_program_needs_no_library_beside_it() {
    let exe = fs::read(env!("CARGO_BIN_EXE_hive")).unwrap();
    let text = String::from_utf8_lossy(&exe).to_ascii_uppercase();
    for library in ["VCRUNTIME140", "MSVCP140.DLL", "API-MS-WIN-CRT"] {
        assert!(!text.contains(library), "{library}");
    }
}
