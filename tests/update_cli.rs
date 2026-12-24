//! An update as it happens on a PC: the installed program, Windows' curl.exe, and a server on this PC in place of GitHub.
//! Only a debug build can be given another server.
#![cfg(all(windows, target_arch = "x86_64"))]

use sha2::{Digest, Sha256};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

const NEW: &str = "3.99.9";
/// How long this GitHub thinks about its answer.
const SLOW: Duration = Duration::from_secs(4);

/// This hive, except that it says it is version `NEW`.
fn newer_hive() -> Vec<u8> {
    let mut exe = fs::read(env!("CARGO_BIN_EXE_hive")).unwrap();
    let old = format!("{}+", env!("CARGO_PKG_VERSION"));
    // the same length: what is too long for the number comes off the commit
    let at: Vec<usize> = (0..exe.len() - 32)
        .filter(|&i| exe[i..].starts_with(old.as_bytes()))
        .collect();
    assert!(!at.is_empty());
    for i in at {
        let new = format!("{NEW}+");
        exe[i..i + new.len()].copy_from_slice(new.as_bytes());
    }
    exe
}

fn serve(program: Vec<u8>) -> String {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let name = format!("hive-{NEW}-x86_64-pc-windows-msvc.exe");
    let sum = format!("{:x}  {name}\n", Sha256::digest(&program));
    let (sum, program) = (sum.into_bytes(), Arc::new(program));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (sum, program, name) = (sum.clone(), program.clone(), name.clone());
            std::thread::spawn(move || answer(stream, &sum, &program, &name));
        }
    });
    address
}

fn answer(mut stream: TcpStream, sum: &[u8], program: &[u8], name: &str) {
    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
    let first = lines.next().unwrap().unwrap();
    for line in lines.map_while(Result::ok) {
        if line.is_empty() {
            break;
        }
    }
    let path = first.split(' ').nth(1).unwrap();
    let (head, body): (&str, &[u8]) = if path == "/latest" {
        std::thread::sleep(SLOW);
        (
            concat!("302 Found\r\nLocation: /releases/tag/v", "3.99.9"),
            b"<html>",
        )
    } else if path == format!("/download/v{NEW}/{name}.sha256") {
        ("200 OK", sum)
    } else if path == format!("/download/v{NEW}/{name}") {
        ("302 Found\r\nLocation: /elsewhere", b"") // as GitHub does
    } else if path == "/elsewhere" {
        ("200 OK", program)
    } else {
        ("404 Not Found", b"")
    };
    let length = body.len();
    let _ = write!(
        stream,
        "HTTP/1.1 {head}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
    );
    let _ = stream.write_all(body);
}

struct Pc {
    root: PathBuf,
    server: String,
}

impl Pc {
    fn new(name: &str, program: Vec<u8>) -> Self {
        let root = std::env::temp_dir().join(format!("hive_update_{name}_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("vault")).unwrap();
        let pc = Self {
            root,
            server: serve(program),
        };
        let mut install = pc.hive(Path::new(env!("CARGO_BIN_EXE_hive")));
        let done = install.arg("install").output().unwrap();
        assert!(done.status.success(), "{done:?}");
        pc
    }

    fn hive(&self, program: &Path) -> Command {
        let mut cmd = Command::new(program);
        for var in ["USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA"] {
            cmd.env(var, &self.root);
        }
        cmd.env_remove("XDG_CONFIG_HOME")
            .env_remove("HIVE_UPDATE")
            .env("HIVE_VAULT", self.root.join("vault"))
            .env("HIVE_PROJECTS", self.root.join("projects"))
            .env("HIVE_DB", self.root.join("state/hive.sqlite"))
            .env("HIVE_LEDGER", self.root.join("ledger.jsonl"))
            .env("HIVE_TEST_RELEASES", &self.server);
        cmd
    }

    fn installed(&self) -> Command {
        self.hive(&self.root.join(".local/share/hive/bin/hive.exe"))
    }

    fn state(&self) -> serde_json::Value {
        let text = fs::read(self.root.join("state/update.json")).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }
}

impl Drop for Pc {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn said(command: &mut Command) -> String {
    let out = command.output().unwrap();
    let text = [out.stdout, out.stderr].concat();
    String::from_utf8_lossy(&text).into_owned()
}

/// An agent starts hive, hive looks for a new version, and the agent goes on with the old one meanwhile.
#[test]
fn test_an_update_while_an_agent_runs() {
    let pc = Pc::new("agent", newer_hive());
    let mut agent = pc
        .installed()
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut to = agent.stdin.take().unwrap();
    let mut from = BufReader::new(agent.stdout.take().unwrap());
    let mut call = |tool: &str, args: serde_json::Value| {
        let params = serde_json::json!({ "name": tool, "arguments": args });
        let ask = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": params });
        writeln!(to, "{ask}").unwrap();
        let mut line = String::new();
        from.read_line(&mut line).unwrap();
        line
    };
    let context = || serde_json::json!({ "project": "demo" });
    assert!(!call("hive_context", context()).contains(NEW));

    // a build with changes that are not committed never replaces itself, only a released one does
    let version = said(pc.installed().arg("--version"));
    let released = !version.contains("-dirty") && !version.contains("unknown");
    let key = if released { "installed" } else { "latest" };
    let start = Instant::now();
    while pc.state()[key] != NEW {
        assert!(start.elapsed().as_secs() < 60, "{}", pc.state());
        std::thread::sleep(Duration::from_millis(100));
    }
    let news = if released {
        format!("Hive {NEW} is installed")
    } else {
        format!("Hive {NEW} is available")
    };
    assert!(call("hive_context", context()).contains(&news));
    assert!(!call("hive_context", context()).contains(NEW), "said once");
    assert!(call("hive_status", serde_json::json!({})).contains(&news));

    let done = said(pc.installed().arg("update"));
    assert!(done.contains(&format!("Hive {NEW} is installed")), "{done}");
    let version = said(pc.installed().arg("--version"));
    assert!(version.starts_with(&format!("hive {NEW}+")), "{version}");
    let status = call("hive_status", serde_json::json!({}));
    assert!(status.contains("Restart the agent"), "{status}");
    drop(to);
    let _ = from.read_to_end(&mut Vec::new());
    agent.wait().unwrap();
}

/// The look goes on alone: an agent that closes hive does not wait for GitHub.
#[test]
fn test_a_look_does_not_hold_the_agent_up() {
    let pc = Pc::new("pipes", newer_hive());
    let serve = |update: &str| {
        let start = Instant::now();
        let mut hive = pc.installed();
        let hive = hive.arg("serve").env("HIVE_UPDATE", update);
        assert!(hive.stdin(Stdio::null()).output().unwrap().status.success());
        start.elapsed()
    };
    // the first start of a new file can take seconds: a virus scanner reads it
    let (first, off) = (serve("off"), serve("off"));
    let start = Instant::now();
    let notify = serve("notify");
    eprintln!("first {first:?}, off {off:?}, notify {notify:?}");
    assert!(notify < SLOW / 2, "off {off:?}, notify {notify:?}");
    // it was started all the same; let it finish before its folder goes away
    while pc.state()["latest"] != NEW {
        assert!(start.elapsed().as_secs() < 60, "{}", pc.state());
        std::thread::sleep(Duration::from_millis(100));
    }
    std::thread::sleep(Duration::from_secs(2));
}

#[test]
fn test_off_and_copies_never_look_by_themselves() {
    let pc = Pc::new("off", b"not a program".to_vec());
    let asked = || pc.state()["next"].as_u64().unwrap_or(0) > 0;
    let mut off = pc.installed();
    said(
        off.arg("serve")
            .env("HIVE_UPDATE", "off")
            .stdin(Stdio::null()),
    );
    said(
        pc.installed()
            .args(["update", "--auto"])
            .env("HIVE_UPDATE", "off"),
    );
    let mut copy = pc.hive(Path::new(env!("CARGO_BIN_EXE_hive")));
    said(copy.arg("serve").stdin(Stdio::null()));
    std::thread::sleep(Duration::from_millis(700));
    assert!(!asked());

    // by hand it works all the same, and a file that is no hive changes nothing
    let mut check = pc.installed();
    let found = said(check.args(["update", "--check"]).env("HIVE_UPDATE", "off"));
    assert!(
        found.contains(&format!("Hive {NEW} is available")),
        "{found}"
    );
    let refused = said(pc.installed().arg("update"));
    assert!(refused.contains("Unrecognized file"), "{refused}");
    let version = said(pc.installed().arg("--version"));
    assert!(version.contains(env!("CARGO_PKG_VERSION")), "{version}");
}
