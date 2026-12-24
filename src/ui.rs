//! `hive ui`: the app. One page on 127.0.0.1 in a window of its own, there until that window is closed (ADR 0024). Looking at
//! it changes nothing; only a click connects an agent or sets hive up. The MCP server is not part of it and stays on stdio.

mod access;
mod home;
mod http;
mod window;

use crate::common::HiveConfig;
use crate::index::Index;
use crate::{agents, connect, install, programs, scan, update};
use access::Access;
use http::{Request, Response};
use serde::Deserialize;
use std::io::{BufRead, BufReader, Read};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
pub use window::started_by_hand;

/// Without a window: then nobody is looking.
const IDLE: Duration = Duration::from_secs(30 * 60);
/// A window that is only reloaded is back sooner.
const RELOAD: Duration = Duration::from_secs(5);
/// More than a few windows open, six at a time each and one that stays.
const MAX_CONNECTIONS: usize = 64;

/// What the configuration says about the vault.
pub enum Vault {
    Fine,
    /// Nobody has chosen one yet: offer setup.
    Unset,
    /// Why it cannot be used.
    Broken(String),
}

struct App {
    cfg: HiveConfig,
    access: Access,
    /// The index is opened for `Fine` only: a refresh of a vault that is not there would delete every note from the index
    /// that all agents share.
    vault: Vault,
    /// One for the whole run: a new one per request would walk the vault each time.
    index: Mutex<Option<Index>>,
    used: Mutex<Instant>,
    busy: AtomicUsize,
    /// Windows that show the page now.
    windows: AtomicUsize,
    /// One change to this PC at a time, and none is cut off by closing the window.
    work: Mutex<()>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `println!` panics when nobody reads the output any more, and then closing the page would not end the program.
fn say(text: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{text}");
}

const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";
const SVG: &str = "image/svg+xml";
const WOFF: &str = "font/woff";
const TEXT: &str = "text/plain; charset=utf-8";
/// The page. It shares the glass and the fonts with the website.
const FILES: [(&str, &str, &[u8]); 12] = [
    ("/", HTML, include_bytes!("ui/assets/index.html")),
    ("/app.css", CSS, include_bytes!("ui/assets/app.css")),
    ("/glass.js", JS, include_bytes!("../docs/glass.js")),
    ("/scene.js", JS, include_bytes!("ui/assets/scene.js")),
    ("/setup.js", JS, include_bytes!("ui/assets/setup.js")),
    ("/app.js", JS, include_bytes!("ui/assets/app.js")),
    ("/icon.svg", SVG, include_bytes!("../docs/favicon.svg")),
    ("/down.svg", SVG, include_bytes!("ui/assets/down.svg")),
    (
        "/national-park.woff",
        WOFF,
        include_bytes!("../docs/fonts/national-park.woff"),
    ),
    (
        "/national-park-bold.woff",
        WOFF,
        include_bytes!("../docs/fonts/national-park-bold.woff"),
    ),
    // the licenses travel with what they are for
    (
        "/licenses.txt",
        TEXT,
        include_bytes!("../docs/licenses.txt"),
    ),
    (
        "/national-park.txt",
        TEXT,
        include_bytes!("../docs/fonts/NationalPark-OFL.txt"),
    ),
];

/// What a click asks for.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Wish {
    agent: String,
    vault: Option<PathBuf>,
    projects: Option<PathBuf>,
    demo: bool,
    shortcut: bool,
    /// Title of the folder dialog, and the folder it starts in.
    title: String,
    start: String,
    /// No lightning and no motion.
    calm: bool,
    /// What to open: `notes`, `code`, `settings`, `memory` of `project`, or the settings of an `agent`.
    place: String,
    project: String,
    /// What to do about newer versions.
    update: Option<crate::common::Update>,
}

impl App {
    fn new(cfg: HiveConfig, vault: Vault, access: Access) -> Self {
        Self {
            cfg,
            access,
            vault,
            index: Mutex::new(None),
            used: Mutex::new(Instant::now()),
            busy: AtomicUsize::new(0),
            windows: AtomicUsize::new(0),
            work: Mutex::new(()),
        }
    }

    fn respond(&self, req: &Request) -> Response {
        if !self.access.is_our_page(req) {
            return Response::error(403, "This request did not come from the Hive window.");
        }
        if req.method == "GET" {
            if let Some((_, kind, body)) = FILES.iter().find(|(path, ..)| *path == req.path) {
                return Response::new(200, kind, *body);
            }
        }
        if req.method == "POST" && req.path == "/api/session" {
            let code = req.code.as_deref().unwrap_or_default();
            let token = self.access.swap(code, Instant::now());
            *lock(&self.used) = Instant::now();
            return match token {
                Some(token) => Response::json(200, &serde_json::json!({ "token": token })),
                None => Response::error(401, "This link was used or is too old."),
            };
        }
        if req.path.starts_with("/api/") && !self.access.allows(req) {
            return Response::error(401, "Not signed in.");
        }
        *lock(&self.used) = Instant::now();
        let Some(wish) = req.wish() else {
            return Response::error(400, "Hive cannot read this request.");
        };
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/api/home") => self.home(),
            ("POST", "/api/connect") => self.agent(&wish, connect::connect),
            ("POST", "/api/disconnect") => self.agent(&wish, connect::disconnect),
            ("POST", "/api/undo") => self.agent(&wish, connect::undo),
            ("POST", "/api/look") => Response::json(200, &look(&wish)),
            ("POST", "/api/pick") => {
                let _one = lock(&self.work);
                answered(pick_folder(&wish).map(|path| serde_json::json!({ "path": path })))
            }
            ("POST", "/api/setup") => {
                let _one = lock(&self.work);
                answered(set_up(self.folders(wish)).map(|next| serde_json::json!({ "next": next })))
            }
            ("POST", "/api/look-newer") => {
                let _one = lock(&self.work);
                self.after(update::look(&self.cfg).map(|_| ()))
            }
            ("POST", "/api/update") => {
                let _one = lock(&self.work);
                answered(
                    self.update()
                        .map(|next| serde_json::json!({ "next": next })),
                )
            }
            ("POST", "/api/updates") => {
                let _one = lock(&self.work);
                let choice = wish.update.ok_or("Hive does not know this choice.".into());
                self.after(choice.and_then(|c| update::choose(&self.cfg, c)))
            }
            ("POST", "/api/calm") => answered(
                home::keep_calm(wish.calm).map(|()| serde_json::json!({ "calm": wish.calm })),
            ),
            ("POST", "/api/open") => {
                let opened = self.place(&wish).and_then(|path| window::show(&path));
                answered(opened.map(|()| serde_json::json!({ "opened": true })))
            }
            ("POST", "/api/quit") => Response::json(200, &serde_json::json!({ "closed": true })),
            _ => Response::error(404, "There is nothing here."),
        }
    }

    fn home(&self) -> Response {
        match &self.vault {
            Vault::Fine => {}
            Vault::Unset => return Response::json(200, &home::before_setup()),
            Vault::Broken(why) => return Response::json(200, &home::without_vault(why)),
        }
        let mut slot = lock(&self.index);
        if slot.is_none() {
            match Index::new(Some(self.cfg.vault.clone()), Some(self.cfg.db.clone())) {
                Ok(idx) => *slot = Some(idx),
                Err(e) => return Response::error(500, &format!("The index cannot be opened: {e}")),
            }
        }
        let idx = slot.as_mut().expect("opened above");
        Response::json(200, &home::view(&self.cfg, idx))
    }

    /// How things are after a change, or why there was none.
    fn after(&self, change: Result<(), String>) -> Response {
        match change {
            Ok(()) => self.home(),
            Err(why) => Response::error(409, &why),
        }
    }

    /// Install the newest version, then go on in it with the folders of this run.
    fn update(&self) -> Result<Option<String>, String> {
        let ready = matches!(update::news(&self.cfg), Some(update::News::Installed(_)));
        if !ready && update::by_hand(&self.cfg)?.is_none() {
            return Ok(None);
        }
        let mut command = Command::new(install::destination()?);
        for (flag, folder) in [
            ("--vault", &self.cfg.vault),
            ("--projects", &self.cfg.projects),
            ("--db", &self.cfg.db),
        ] {
            command.arg(flag).arg(folder);
        }
        if let Some(config) = &self.cfg.config_source {
            command.arg("--config").arg(config);
        }
        go_on(&mut command).map(Some)
    }

    /// Without a choice on the page, the folders of this run stay: it can have been started with `--vault`.
    fn folders(&self, wish: Wish) -> Wish {
        if wish.vault.is_some() || !matches!(self.vault, Vault::Fine) {
            return wish;
        }
        Wish {
            vault: Some(self.cfg.vault.clone()),
            projects: Some(self.cfg.projects.clone()),
            ..wish
        }
    }

    /// A folder or file that the page names by its role. It can never send a path of its own.
    fn place(&self, wish: &Wish) -> Result<PathBuf, String> {
        let path = match wish.place.as_str() {
            "notes" => Some(self.cfg.vault.clone()),
            "code" => Some(self.cfg.projects.clone()),
            "settings" => self.cfg.config_source.clone(),
            "memory" if crate::common::is_safe_slug(&wish.project) => {
                let project = self.cfg.vault.join("projects").join(&wish.project);
                Some(project.join("_memory.md"))
            }
            "agent" => agents::known(&wish.agent).map(|a| agents::home().join(a.file)),
            _ => None,
        };
        path.filter(|p| p.exists())
            .ok_or_else(|| "This is not there any more.".into())
    }

    /// Change the settings of one agent, then show how things are.
    fn agent(&self, wish: &Wish, change: fn(&Path, &str) -> Result<(), String>) -> Response {
        let _one = lock(&self.work);
        self.after(change(&agents::home(), &wish.agent))
    }
}

fn answered(result: Result<serde_json::Value, String>) -> Response {
    match result {
        Ok(value) => Response::json(200, &value),
        Err(why) => Response::error(409, &why),
    }
}

// ---------------------------------------------------------------- setting hive up

/// What is in the two folders, before anything is made or changed.
fn look(wish: &Wish) -> serde_json::Value {
    let (vault, projects) = (
        wish.vault.clone().unwrap_or_default(),
        wish.projects.clone().unwrap_or_default(),
    );
    let problem = |p: &Path| match install::quoted(p) {
        _ if p.is_file() => Some("This is a file, not a folder.".to_string()),
        Err(_) => Some("Give the full path, such as D:\\Notes.".to_string()),
        Ok(_) => None,
    };
    serde_json::json!({
        "vault": { "place": scan::vault(&vault, false), "problem": problem(&vault) },
        "projects": { "place": scan::folder(&projects), "problem": problem(&projects) },
    })
}

/// Windows' folder dialog, in front of the window. None: it was closed without a choice.
fn pick_folder(wish: &Wish) -> Result<Option<String>, String> {
    let script = "$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
Add-Type -AssemblyName System.Windows.Forms
$front = New-Object Windows.Forms.Form -Property @{ TopMost = $true; ShowInTaskbar = $false; StartPosition = 'CenterScreen'; Opacity = 0 }
$front.Show()
$front.Activate()
$dialog = New-Object Windows.Forms.FolderBrowserDialog -Property @{ Description = $env:HIVE_PICK_TITLE; SelectedPath = $env:HIVE_PICK_START }
if ($dialog.ShowDialog($front) -eq 'OK') { [Console]::Out.Write($dialog.SelectedPath) }
$front.Close()";
    let values = [
        ("HIVE_PICK_TITLE", wish.title.as_str()),
        ("HIVE_PICK_START", wish.start.as_str()),
    ];
    let path = programs::powershell_says(script, &values)?;
    Ok((!path.is_empty()).then_some(path))
}

/// Install, then go on in the installed program: the link to its page. So the first thing it proves is that it works.
fn set_up(wish: Wish) -> Result<String, String> {
    let done = install::install(install::Plan {
        vault: wish.vault,
        projects: wish.projects,
        demo: wish.demo,
        ..Default::default()
    })?;
    #[cfg(windows)]
    if wish.shortcut {
        install::shortcut(&done.program)?;
    }
    go_on(&mut Command::new(&done.program))
}

/// The page of the installed program.
fn go_on(program: &mut Command) -> Result<String, String> {
    let mut child = programs::hidden(program)
        .args(["ui", "--no-open"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("The installed Hive does not start: {e}."))?;
    let output = child.stdout.take().ok_or("The installed Hive is silent.")?;
    let mut lines = BufReader::new(output).lines().map_while(Result::ok);
    lines
        .find(|line| line.starts_with("http://127.0.0.1:"))
        .ok_or_else(|| "The installed Hive did not open its page.".into())
}

// ---------------------------------------------------------------- serving

fn answer(app: &App, mut stream: TcpStream) {
    let req = match http::read(&mut stream) {
        Ok(req) => req,
        Err(status) => {
            let res = Response::error(status, "Hive cannot read this request.");
            let _ = http::write(&mut stream, &res);
            return;
        }
    };
    if req.path == "/api/stay" && app.access.is_our_page(&req) && app.access.allows(&req) {
        return stay(app, stream);
    }
    let res = app.respond(&req);
    let quit = req.path == "/api/quit" && res.status == 200;
    let _ = http::write(&mut stream, &res);
    if quit {
        // the end of the program would cut the answer off: wait until the browser has it
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
        let _ = stream.read(&mut [0u8; 1]);
        end(app, "Hive is closed.");
    }
}

/// The window is open for as long as this request is. The program ends with its last window.
fn stay(app: &App, mut stream: TcpStream) {
    app.windows.fetch_add(1, Ordering::SeqCst);
    if http::write_open(&mut stream).is_ok() && stream.set_read_timeout(None).is_ok() {
        while matches!(stream.read(&mut [0u8; 16]), Ok(n) if n > 0) {}
    }
    app.windows.fetch_sub(1, Ordering::SeqCst);
    std::thread::sleep(RELOAD);
    if app.windows.load(Ordering::SeqCst) == 0 {
        end(app, "Hive was closed with its window.");
    }
}

fn end(app: &App, why: &str) -> ! {
    let _finished = lock(&app.work);
    say(why);
    std::process::exit(0);
}

/// Open the app and serve it until it is closed.
pub fn run(cfg: HiveConfig, vault: Vault, open: bool) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|e| format!("hive ui: no free port on this PC: {e}"))?;
    update::start_if_due(&cfg);
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let (access, code) = Access::new(port)?;
    let app = Arc::new(App::new(cfg, vault, access));

    let watched = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(20));
        let idle = lock(&watched.used).elapsed() > IDLE;
        if idle && watched.busy.load(Ordering::SeqCst) == 0 {
            end(&watched, "Hive closed after 30 minutes without use.");
        }
    });

    // after `#`, so the browser never sends the code in an address
    let url = format!("http://127.0.0.1:{port}/#{code}");
    if open && window::open(&url) {
        say("Hive Mind is open in its own window. Close the window to end it.");
        window::leave_own_console();
    } else {
        say(&format!(
            "Open this link within a minute, it works once:\n{url}"
        ));
    }
    for stream in listener.incoming().flatten() {
        if app.busy.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            app.busy.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let app = app.clone();
        std::thread::spawn(move || {
            // counted down even when a request panics
            struct Done<'a>(&'a AtomicUsize);
            impl Drop for Done<'_> {
                fn drop(&mut self) {
                    self.0.fetch_sub(1, Ordering::SeqCst);
                }
            }
            let _done = Done(&app.busy);
            answer(&app, stream);
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "ui/tests.rs"]
mod tests;
