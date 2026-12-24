//! Finds a newer Hive on GitHub and installs it: `hive update`, the window, and once a day by itself. This is the only code
//! in hive that goes online. It reads the latest release of this repository and sends nothing of yours.
//!
//! A look by itself happens in a process of its own (`hive update --auto`), so it cannot disturb an MCP server. What it
//! finds goes into `update.json` beside the index, and everybody else only reads that file.

use crate::ace::PlaybookLock;
use crate::common::{sha256, HiveConfig, Update};
use crate::{install, programs};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Leads on to the page of the latest release. The API would say more, but answers only 60 times an hour per address, and an
/// office or a whole village can share one.
const LATEST: &str = "https://github.com/4LPH7/Hive_Mind/releases/latest";
const FILES: &str = "https://github.com/4LPH7/Hive_Mind/releases/download";
/// There are downloads for this kind of PC only.
const DOWNLOADS: bool = cfg!(all(windows, target_arch = "x86_64"));
const DAY: u64 = 24 * 3600;
/// After a look that failed, for example without a connection.
const RETRY: u64 = 3600;
const MAX_CHECKSUM: u64 = 4096;
const MAX_PROGRAM: u64 = 200 * 1024 * 1024;

/// Three numbers. Whatever GitHub answers, only these are passed on to a person or an agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    fn parse(text: &str) -> Option<Self> {
        let number = |part: &str| {
            let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            digits.then(|| part.parse().ok()).flatten()
        };
        let parts: Option<Vec<u32>> = text.split('.').map(number).collect();
        Some(Self(parts?.try_into().ok()?))
    }

    fn running() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self([0; 3]))
    }

    /// A new major version can need a step by hand, so it is only recommended.
    fn same_major(self, other: Self) -> bool {
        self.0[0] == other.0[0]
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [major, minor, patch] = self.0;
        write!(f, "{major}.{minor}.{patch}")
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum News {
    /// Released, but not installed.
    Available(Version),
    /// Installed, while this process still runs an older one.
    Installed(Version),
}

/// What the last look found.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct State {
    /// Hive does not look by itself before this time (seconds since 1970).
    next: u64,
    latest: String,
    installed: String,
}

impl State {
    fn read(file: &Path) -> Self {
        let text = std::fs::read_to_string(file).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn write(&self, file: &Path) -> Result<(), String> {
        let text = serde_json::to_string(self).map_err(|e| e.to_string())?;
        install::put(file, &text).map_err(|e| format!("Cannot write {}: {e}", file.display()))
    }

    /// A time too far ahead comes from a clock that was wrong.
    fn due(&self, now: u64) -> bool {
        now >= self.next || self.next > now + DAY
    }

    fn news(&self, running: Version) -> Option<News> {
        let newer = |text: &str| Version::parse(text).filter(|v| *v > running);
        let (latest, installed) = (newer(&self.latest), newer(&self.installed));
        match (latest, installed) {
            (Some(l), i) if i.is_none_or(|i| l > i) => Some(News::Available(l)),
            (_, Some(i)) => Some(News::Installed(i)),
            _ => None,
        }
    }
}

fn state_file(db: &Path) -> PathBuf {
    db.with_file_name("update.json")
}

fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs())
}

// ---------------------------------------------------------------- GitHub

/// The address of the latest release, and the one that the files of all releases start with. A debug build knows none, so
/// `cargo test` never goes online; a test can name its own server. A release build has no such switch.
fn source() -> Option<(String, String)> {
    if cfg!(debug_assertions) {
        let test = std::env::var("HIVE_TEST_RELEASES").ok()?;
        return Some((format!("{test}/latest"), format!("{test}/download")));
    }
    Some((LATEST.into(), FILES.into()))
}

/// Windows has had curl.exe since 2018; it checks certificates with those of Windows.
fn curl(url: &str, more: &[&str]) -> Result<Vec<u8>, String> {
    let root = std::env::var_os("SystemRoot").ok_or("Missing SystemRoot")?;
    let curl = Path::new(&root).join("System32").join("curl.exe");
    let only = if cfg!(debug_assertions) {
        "=http,https"
    } else {
        "=https"
    };
    let out = programs::hidden(&mut Command::new(curl))
        // first, or a .curlrc could switch the certificate check off
        .arg("-q")
        .args(["--silent", "--show-error", "--fail"])
        // for redirects too
        .args(["--proto", only])
        .args(["--connect-timeout", "15", "--max-time", "600"])
        .args(more)
        .args(["--url", url])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Cannot start Windows' curl.exe: {e}"))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        return Err(format!("GitHub cannot be reached: {}", why.trim()));
    }
    Ok(out.stdout)
}

/// A file.
fn get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let limit = limit.to_string();
    curl(url, &["--location", "--max-filesize", &limit])
}

/// Where a page leads on to, without going there.
fn leads_to(url: &str) -> Result<String, String> {
    let to = curl(url, &["--output", "NUL", "--write-out", "%{redirect_url}"])?;
    Ok(String::from_utf8_lossy(&to).into_owned())
}

/// The version at the end of `.../releases/tag/v3.2.0`.
fn version_in(page: &str) -> Option<Version> {
    Version::parse(page.rsplit_once("/releases/tag/v")?.1)
}

/// From a line such as `<64 digits>  hive.exe`.
fn checksum_in(file: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(file).ok()?;
    let sum = text.split_whitespace().next()?.to_ascii_lowercase();
    (sum.len() == 64 && sum.bytes().all(|b| b.is_ascii_hexdigit())).then_some(sum)
}

fn file_name(version: Version) -> String {
    format!("hive-{version}-x86_64-pc-windows-msvc.exe")
}

// ---------------------------------------------------------------- looking and installing

type Get<'a> = &'a (dyn Fn(&str, u64) -> Result<Vec<u8>, String> + Sync);
type LeadsTo<'a> = &'a (dyn Fn(&str) -> Result<String, String> + Sync);
type Proof<'a> = &'a (dyn Fn(&Path, Version) -> Result<(), String> + Sync);

/// One look, with everything it touches, so that tests can give it other things to touch.
struct Updater<'a> {
    state: PathBuf,
    running: Version,
    /// The program that agents start.
    program: PathBuf,
    source: (String, String),
    leads_to: LeadsTo<'a>,
    get: Get<'a>,
    proof: Proof<'a>,
}

impl Updater<'_> {
    fn new(cfg: &HiveConfig) -> Result<Self, String> {
        let source = source().filter(|_| DOWNLOADS);
        Ok(Self {
            state: state_file(&cfg.db),
            running: Version::running(),
            program: install::destination()?,
            source: source.ok_or(
                "There is no download for this build. Get the new source code and build it, as docs/setup.md says.",
            )?,
            leads_to: &leads_to,
            get: &get,
            proof: &prove,
        })
    }

    fn lock(&self, wait: u64) -> Result<PlaybookLock, String> {
        let folder = self.state.parent().map_or(Ok(()), std::fs::create_dir_all);
        folder.map_err(|e| format!("Cannot write beside {}: {e}", self.state.display()))?;
        PlaybookLock::acquire(&self.state, Duration::from_secs(wait))
            .map_err(|_| "Another Hive is updating right now. Try again in a minute.".into())
    }

    /// Ask GitHub, and note it before and after: without a connection the next start does not try again at once.
    fn look(&self, now: u64) -> Result<Version, String> {
        let mut state = State::read(&self.state);
        state.next = now + RETRY;
        state.write(&self.state)?;
        let found = version_in(&(self.leads_to)(&self.source.0)?)
            .ok_or("GitHub names no latest version that Hive understands.")?;
        state.next = now + DAY;
        state.latest = found.to_string();
        state.write(&self.state)?;
        Ok(found)
    }

    /// Download, check, try it out, and only then put it in place.
    fn install(&self, version: Version) -> Result<(), String> {
        install::verify_binary(&self.program)?;
        let url = format!("{}/v{version}/{}", self.source.1, file_name(version));
        let sum = checksum_in(&(self.get)(&format!("{url}.sha256"), MAX_CHECKSUM)?)
            .ok_or_else(|| format!("Release {version} has no checksum. Nothing was changed."))?;
        // an old window can ask for what is there already
        let there = std::fs::read(&self.program).map_err(|e| e.to_string())?;
        if sha256(&there) != sum {
            self.replace(version, &url, &sum)?;
        }
        let mut state = State::read(&self.state);
        state.installed = version.to_string();
        state.write(&self.state)
    }

    fn replace(&self, version: Version, url: &str, sum: &str) -> Result<(), String> {
        let bytes = (self.get)(url, MAX_PROGRAM)?;
        if sha256(&bytes) != sum {
            return Err("The download does not match its checksum. Nothing was changed.".into());
        }
        let staged = self.state.with_file_name("hive-update.exe");
        let done = std::fs::write(&staged, &bytes)
            .map_err(|e| format!("Cannot write {}: {e}", staged.display()))
            .and_then(|()| (self.proof)(&staged, version))
            .and_then(|()| {
                install::copy_binary(&staged, &self.program)
                    .map_err(|e| format!("Cannot replace {}: {e}", self.program.display()))
            });
        let _ = std::fs::remove_file(&staged);
        done
    }

    /// The daily look. `may_install`: this is a released program in its install folder, and its owner wants it.
    fn by_itself(&self, may_install: bool, now: u64) -> Result<(), String> {
        let _one = self.lock(0)?;
        if !State::read(&self.state).due(now) {
            return Ok(()); // another one was faster
        }
        let found = self.look(now)?;
        if may_install && found > self.running && found.same_major(self.running) {
            self.install(found)?;
        }
        Ok(())
    }

    /// Somebody asked for it, so a new major version is fine too.
    fn by_hand(&self, now: u64) -> Result<Option<Version>, String> {
        let _one = self.lock(60)?;
        let found = self.look(now)?;
        if found <= self.running {
            return Ok(None);
        }
        self.install(found)?;
        Ok(Some(found))
    }
}

/// It is a hive, it starts on this PC, and it is the version it should be.
fn prove(program: &Path, version: Version) -> Result<(), String> {
    install::verify_binary(program)?;
    let out = programs::hidden(&mut Command::new(program))
        .arg("--version")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("The new version does not start: {e}. Nothing was changed."))?;
    let says = String::from_utf8_lossy(&out.stdout);
    if !out.status.success() || !says.starts_with(&format!("hive {version}+")) {
        return Err("The new version does not start as it should. Nothing was changed.".into());
    }
    Ok(())
}

// ---------------------------------------------------------------- for the rest of hive

/// Look in the background when a day has passed. Only the installed program does that: never a copy or a build of your own.
pub fn start_if_due(cfg: &HiveConfig) {
    if cfg.update == Update::Off
        || !DOWNLOADS
        || source().is_none()
        || !State::read(&state_file(&cfg.db)).due(now())
        || !install::is_this()
    {
        return;
    }
    let Ok(program) = std::env::current_exe() else {
        return;
    };
    let mut command = Command::new(program);
    command
        .arg("--db")
        .arg(&cfg.db)
        .args(["update", "--auto"])
        .env("HIVE_UPDATE", cfg.update.word());
    // what fails here is tried again later, and `hive update` says why
    let _ = programs::apart(&mut command).spawn();
}

/// `hive update --auto`.
pub fn by_itself(cfg: &HiveConfig) -> Result<(), String> {
    if cfg.update == Update::Off {
        return Ok(());
    }
    let own_build = crate::VERSION.ends_with("-dirty") || crate::VERSION.ends_with("+unknown");
    let may_install = cfg.update == Update::Auto && install::is_this() && !own_build;
    Updater::new(cfg)?.by_itself(may_install, now())
}

/// Ask GitHub now. None: this is the newest version.
pub fn look(cfg: &HiveConfig) -> Result<Option<Version>, String> {
    let updater = Updater::new(cfg)?;
    let _one = updater.lock(60)?;
    let found = updater.look(now())?;
    Ok((found > updater.running).then_some(found))
}

/// Install the newest version now. None: this is the newest version.
pub fn by_hand(cfg: &HiveConfig) -> Result<Option<Version>, String> {
    let updater = Updater::new(cfg)?;
    if !install::is_this() {
        return Err(format!(
            "This is not the installed Hive, which belongs at {}. Update that one, or install Hive first.",
            updater.program.display()
        ));
    }
    updater.by_hand(now())
}

/// `hive install` put this version in place.
pub fn installed(db: &Path) {
    let file = state_file(db);
    let mut state = State::read(&file);
    state.installed = Version::running().to_string();
    let _ = state.write(&file);
}

pub fn news(cfg: &HiveConfig) -> Option<News> {
    source()?; // a debug build does not take part
    State::read(&state_file(&cfg.db)).news(Version::running())
}

/// The same in a sentence, for a person or an agent. Nothing about new releases when looking for them is off.
pub fn tell(cfg: &HiveConfig) -> Option<String> {
    let running = Version::running();
    match news(cfg)? {
        News::Available(_) if cfg.update == Update::Off => None,
        News::Available(new) => {
            let program = install::destination().and_then(|p| install::quoted(&p));
            let program = program.unwrap_or_else(|_| "hive".into());
            Some(format!(
                "Hive {new} is available, this is {running}. To install it, run {program} update, or open Hive Mind from the Start menu."
            ))
        }
        News::Installed(new) => Some(format!(
            "Hive {new} is installed, but this agent still runs {running}. Restart the agent to use the new version."
        )),
    }
}

/// What the window shows. None: this program cannot replace itself.
#[derive(Serialize)]
pub struct Shown {
    choice: Update,
    /// A newer one.
    version: Option<String>,
    /// It is installed, and only this window still runs the old one.
    ready: bool,
}

pub fn shown(cfg: &HiveConfig) -> Option<Shown> {
    if !DOWNLOADS || source().is_none() || !install::is_this() {
        return None;
    }
    // it can have changed since this window was opened
    let choice = crate::common::load_config(None, None, None, cfg.config_source.as_deref()).update;
    let news = news(cfg);
    Some(Shown {
        choice,
        version: news.map(|n| match n {
            News::Available(v) | News::Installed(v) => v.to_string(),
        }),
        ready: matches!(news, Some(News::Installed(_))),
    })
}

/// Keep the choice in config.toml.
pub fn choose(cfg: &HiveConfig, update: Update) -> Result<(), String> {
    if std::env::var_os("HIVE_UPDATE").is_some_and(|v| !v.is_empty()) {
        return Err("The environment variable HIVE_UPDATE decides this. Change it there.".into());
    }
    let first = || {
        crate::common::config_dirs()
            .first()
            .map(|d| d.join("config.toml"))
    };
    let file = cfg.config_source.clone().or_else(first);
    let file = file.ok_or("There is no place for a config file.")?;
    crate::connect::rewrite(&file, |text| with_choice(text, update.word())).map_err(|why| {
        format!(
            "{why} Write update = \"{}\" into {} yourself.",
            update.word(),
            file.display()
        )
    })
}

fn with_choice(text: &str, word: &str) -> Result<String, String> {
    use toml_edit::{value, DocumentMut, Item};
    let parsed = text.parse::<DocumentMut>();
    let mut doc = parsed.map_err(|_| "Your config.toml is not valid TOML.")?;
    let hive = doc.get_mut("hive").and_then(Item::as_table_like_mut);
    match hive.filter(|t| t.contains_key("update")) {
        Some(table) => table.insert("update", value(word)),
        None => doc.insert("update", value(word)),
    };
    let new = doc.to_string();
    // read back as hive reads it
    let read = crate::common::parse_toml_config;
    let mut wanted = read(text);
    wanted.insert("update".into(), word.into());
    if read(&new) != wanted {
        return Err("Hive would have changed more than this choice.".into());
    }
    Ok(new)
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
