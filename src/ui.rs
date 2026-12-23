//! `hive ui`: one page on 127.0.0.1, open until it is closed or left alone (ADR 0024). It reads and changes nothing. The
//! MCP server is not part of it and stays on stdio.

mod access;
mod home;
mod http;

use crate::common::HiveConfig;
use crate::index::Index;
use access::Access;
use http::{Request, Response};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const IDLE: Duration = Duration::from_secs(30 * 60);
/// More than a browser opens for this page.
const MAX_CONNECTIONS: usize = 16;

struct App {
    cfg: HiveConfig,
    access: Access,
    /// Why there is no usable vault. The index is never opened then: a refresh of a vault that is not there would delete
    /// every note from the index that all agents share.
    broken: Option<String>,
    /// One for the whole run: a new one per request would walk the vault each time.
    index: Mutex<Option<Index>>,
    used: Mutex<Instant>,
    busy: AtomicUsize,
}

/// `println!` panics when nobody reads the output any more, and then closing the page would not end the program.
fn say(text: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stdout(), "{text}");
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl App {
    fn new(cfg: HiveConfig, broken: Option<String>, access: Access) -> Self {
        Self {
            cfg,
            access,
            broken,
            index: Mutex::new(None),
            used: Mutex::new(Instant::now()),
            busy: AtomicUsize::new(0),
        }
    }

    fn respond(&self, req: &Request) -> Response {
        if !self.access.from_here(req) {
            return Response::error(403, "This request did not come from the Hive page.");
        }
        match (req.method.as_str(), req.path.as_str()) {
            ("GET", "/") => Response::new(200, "text/html", include_str!("ui/assets/index.html")),
            ("GET", "/app.css") => {
                Response::new(200, "text/css", include_str!("ui/assets/app.css"))
            }
            ("GET", "/app.js") => {
                Response::new(200, "text/javascript", include_str!("ui/assets/app.js"))
            }
            ("GET", "/nest.js") => {
                Response::new(200, "text/javascript", include_str!("ui/assets/nest.js"))
            }
            ("POST", "/api/session") => {
                let code = req.code.as_deref().unwrap_or_default();
                match self.access.swap(code, Instant::now()) {
                    Some(token) => {
                        *lock(&self.used) = Instant::now();
                        Response::json(200, &serde_json::json!({ "token": token }))
                    }
                    None => Response::error(401, "This link was used or is too old."),
                }
            }
            (_, path) if path.starts_with("/api/") && !self.access.allows(req) => {
                Response::error(401, "Not signed in.")
            }
            ("GET", "/api/home") => {
                *lock(&self.used) = Instant::now();
                self.home()
            }
            ("POST", "/api/quit") => Response::json(200, &serde_json::json!({ "closed": true })),
            _ => Response::error(404, "There is nothing here."),
        }
    }

    fn home(&self) -> Response {
        if let Some(why) = &self.broken {
            return Response::json(200, &home::without_vault(why));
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
}

fn answer(app: &App, mut stream: TcpStream) {
    let (res, quit) = match http::read(&mut stream) {
        Ok(req) => {
            let res = app.respond(&req);
            let quit = req.path == "/api/quit" && res.status == 200;
            (res, quit)
        }
        Err(status) => (
            Response::error(status, "Hive cannot read this request."),
            false,
        ),
    };
    let _ = http::write(&mut stream, &res);
    if quit {
        // the end of the program would cut the answer off: wait until the browser has it
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
        let _ = std::io::Read::read(&mut stream, &mut [0u8; 1]);
        say("Hive page closed.");
        std::process::exit(0);
    }
}

/// Open the page and serve it until it is closed. `broken` says why the vault cannot be used, if it cannot.
pub fn run(cfg: HiveConfig, broken: Option<String>, open: bool) -> Result<(), String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .map_err(|e| format!("hive ui: no free port on this PC: {e}"))?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let (access, code) = Access::new(port)?;
    let app = Arc::new(App::new(cfg, broken, access));

    let watched = app.clone();
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(20));
        let idle = lock(&watched.used).elapsed() > IDLE;
        if idle && watched.busy.load(Ordering::SeqCst) == 0 {
            say("Hive page closed after 30 minutes without use.");
            std::process::exit(0);
        }
    });

    // after `#`, so the browser never sends the code in an address
    let url = format!("http://127.0.0.1:{port}/#{code}");
    if open && open_browser(&url) {
        say("Hive is open in your browser. Close it there, or press Ctrl+C here.");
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

/// The default browser, through the system's own program by its full path.
#[cfg(windows)]
fn open_browser(url: &str) -> bool {
    let Some(root) = std::env::var_os("SystemRoot") else {
        return false;
    };
    let rundll = std::path::Path::new(&root)
        .join("System32")
        .join("rundll32.exe");
    std::process::Command::new(rundll)
        .args(["url.dll,FileProtocolHandler", url])
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(not(windows))]
fn open_browser(_: &str) -> bool {
    false
}

#[cfg(test)]
#[path = "ui/tests.rs"]
mod tests;
