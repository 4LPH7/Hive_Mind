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
        .env("HIVE_VAULT", root.join("vault"))
        .env("HIVE_PROJECTS", root.join("projects"))
        .env("HIVE_DB", root.join("hive.sqlite"))
        .env("HIVE_LEDGER", root.join("ledger.jsonl"))
        .env("HIVE_ACE_STATE", root.join("ace.json"));
    cmd
}

fn open(root: &Path) -> Page {
    let mut child = hive(root)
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
    let body: serde_json::Value =
        serde_json::from_str(home.split_once("\r\n\r\n").unwrap().1).unwrap();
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
