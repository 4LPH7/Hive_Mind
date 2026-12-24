//! Per-user install, for `hive install`, the npm launcher and the app. It only adds: folders, a config file when there is
//! none, and the program itself.

use crate::clients::CLIENTS;
use crate::common::{config_dirs, load_config, HiveConfig};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Plan {
    pub vault: Option<PathBuf>,
    pub projects: Option<PathBuf>,
    pub install_dir: Option<PathBuf>,
    /// Write a guide with the settings for these clients.
    pub agents: Vec<String>,
    pub demo: bool,
}

pub struct Installed {
    pub program: PathBuf,
    pub config: HiveConfig,
    pub guide: Option<PathBuf>,
    /// The settings of the chosen clients, or of all.
    pub settings: String,
}

fn record() -> Result<PathBuf, String> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("Cannot locate your home folder")?;
    Ok(home.join(".local/share/hive/install-dir.txt"))
}

/// The folder in that record. A cut-off or empty one counts as none.
pub fn recorded(record: &Path) -> Option<PathBuf> {
    let dir = PathBuf::from(fs::read_to_string(record).ok()?);
    dir.is_absolute().then_some(dir)
}

/// Where the program is, or will be.
pub fn destination() -> Result<PathBuf, String> {
    let record = record()?;
    let folder = recorded(&record).unwrap_or_else(|| record.parent().unwrap().join("bin"));
    quoted(&folder)?;
    Ok(folder.join(format!("hive{}", std::env::consts::EXE_SUFFIX)))
}

/// This is the installed program, not a copy in Downloads or a build of your own.
pub fn is_this() -> bool {
    let (Ok(here), Ok(place)) = (std::env::current_exe(), destination()) else {
        return false;
    };
    let real = |p: &Path| p.canonicalize().ok();
    here == place || real(&here).is_some_and(|here| real(&place) == Some(here))
}

/// The whole file or nothing: half a config file would count as a choice.
pub(crate) fn put(path: &Path, contents: &str) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    let part = path.with_extension(format!("{}.part", std::process::id()));
    let done = (|| {
        let mut file = fs::File::create(&part)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&part, path)
    })();
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done
}

/// What is there already stays.
fn new_file(path: &Path, contents: &str) -> io::Result<()> {
    if path.is_file() {
        return Ok(());
    }
    if path.try_exists()? {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    put(path, contents)
}

/// Windows locks a program that runs, and agents keep hive running, but it lets one be renamed. So a new version moves the
/// old one aside, and the next install deletes it. An interrupted copy leaves the old one in place.
pub(crate) fn copy_binary(src: &Path, dest: &Path) -> io::Result<()> {
    for old in retired(dest) {
        let _ = fs::remove_file(old);
    }
    if dest.is_file() && (src == dest || fs::read(src)? == fs::read(dest)?) {
        return Ok(());
    }
    fs::create_dir_all(dest.parent().unwrap())?;
    let tmp = dest.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| {
        io::copy(&mut fs::File::open(src)?, &mut file)?;
        file.set_permissions(fs::metadata(src)?.permissions())?;
        drop(file);
        if fs::rename(&tmp, dest).is_ok() {
            return Ok(());
        }
        let aside = dest.with_extension(format!("{}.old", std::process::id()));
        fs::rename(dest, &aside)?;
        fs::rename(&tmp, dest).inspect_err(|_| {
            let _ = fs::rename(&aside, dest);
        })
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

/// `hive.<process>.old` beside the program.
fn retired(dest: &Path) -> Vec<PathBuf> {
    let entries = dest.parent().and_then(|dir| fs::read_dir(dir).ok());
    let ours = |p: &PathBuf| {
        let name = p.file_name().unwrap_or_default().to_string_lossy();
        let middle = name
            .strip_prefix("hive.")
            .and_then(|n| n.strip_suffix(".old"));
        middle.is_some_and(|m| !m.is_empty() && m.bytes().all(|b| b.is_ascii_digit()))
    };
    entries
        .into_iter()
        .flatten()
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(ours)
        .collect()
}

/// As it stands in settings: forward slashes, in quotes.
pub fn quoted(path: &Path) -> Result<String, String> {
    let s = path.to_str().ok_or("Use a UTF-8 folder name")?;
    if !path.is_absolute() || s.contains(['"', '\r', '\n']) {
        return Err(format!(
            "Choose an absolute folder path without quotes or line breaks: {s}"
        ));
    }
    Ok(serde_json::to_string(&s.replace(std::path::MAIN_SEPARATOR, "/")).unwrap())
}

fn profiles(dest: &Path, agents: &[String]) -> Result<String, String> {
    let cmd = quoted(dest)?;
    let wanted = CLIENTS
        .iter()
        .filter(|c| agents.is_empty() || agents.iter().any(|a| a == c.id));
    let entries: Vec<String> = wanted
        .map(|c| format!("{}\n{}", c.label, c.settings(&cmd)))
        .collect();
    Ok(entries.join("\n\n"))
}

pub fn install(plan: Plan) -> Result<Installed, String> {
    let old = destination()?;
    let dest = match &plan.install_dir {
        Some(dir) => dir.join(old.file_name().unwrap()),
        None => old.clone(),
    };
    let settings = profiles(&dest, &plan.agents)?;
    if old != dest && old.exists() {
        return Err(format!(
            "Uninstall {} before moving Hive. Your notes will be kept.",
            old.display()
        ));
    }
    if dest.exists() {
        verify_binary(&dest)?;
    }
    let config = folders(plan.vault, plan.projects)?;
    if plan.demo {
        demo_note(&config.vault).map_err(|e| format!("Cannot add demo note: {e}"))?;
    }
    // Checked above: at the place it named until now is no program any more.
    let (record, folder) = (record()?, dest.parent().unwrap());
    if recorded(&record).as_deref() != Some(folder) {
        put(&record, folder.to_str().unwrap())
            .map_err(|e| format!("Cannot write {}: {e}", record.display()))?;
    }
    let this = std::env::current_exe().map_err(|e| e.to_string())?;
    copy_binary(&this, &dest).map_err(|e| {
        format!(
            "Cannot install {}: {e}. Close running Hive clients and retry.",
            dest.display()
        )
    })?;
    crate::update::installed(&config.db);
    let guide = if plan.agents.is_empty() {
        None
    } else {
        Some(write_guide(&dest, &settings)?)
    };
    Ok(Installed {
        program: dest,
        config,
        guide,
        settings,
    })
}

/// The vault and the projects folder, made if they are missing, and a config file that names them if there is none. An
/// existing choice is never changed here.
fn folders(vault: Option<PathBuf>, projects: Option<PathBuf>) -> Result<HiveConfig, String> {
    let current = load_config(None, None, None, None);
    if let Some(e) = current.config_error {
        return Err(e);
    }
    for (key, chosen, existing) in [
        ("HIVE_VAULT", &vault, &current.vault),
        ("HIVE_PROJECTS", &projects, &current.projects),
    ] {
        if chosen.as_ref().is_some_and(|p| p != existing)
            && (current.config_source.is_some() || std::env::var_os(key).is_some())
        {
            return Err(format!(
                "Existing settings kept. Change {key} or your config.toml first."
            ));
        }
    }
    let cfg = load_config(vault, projects, None, None);
    let (vault, projects) = (quoted(&cfg.vault)?, quoted(&cfg.projects)?);
    for dir in [&cfg.vault, &cfg.projects] {
        fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    }
    if cfg.config_source.is_none() {
        let path = config_dirs()[0].join("config.toml");
        new_file(&path, &format!("vault = {vault}\nprojects = {projects}\n"))
            .map_err(|e| format!("Cannot create {}: {e}", path.display()))?;
    }
    let saved = load_config(None, None, None, None);
    if saved.config_error.is_some() || saved.vault != cfg.vault || saved.projects != cfg.projects {
        return Err(
            "Check your config.toml. Saved folders differ from the selected folders.".into(),
        );
    }
    Ok(saved)
}

fn demo_note(vault: &Path) -> io::Result<()> {
    let today = chrono::Local::now().format("%Y-%m-%d");
    new_file(
        &vault.join("projects/demo/_memory.md"),
        &format!(
            "---\ntype: project-memory\nproject: demo\nagent: user\nstatus: active\nupdated: {today}\n---\n\
             # Demo\n\n## What it is\nDemo uses SQLite for local storage.\n"
        ),
    )
}

fn write_guide(dest: &Path, settings: &str) -> Result<PathBuf, String> {
    const FIRST: &str = "# Generated Hive connection settings\n";
    let file = dest.with_file_name("hive-connections.txt");
    if file.exists()
        && !fs::read_to_string(&file)
            .map_err(|e| e.to_string())?
            .starts_with(FIRST)
    {
        return Err(format!(
            "Keeping existing {}. Move it before exporting.",
            file.display()
        ));
    }
    if file.is_symlink() {
        return Err("Refusing to write through a symlink".into());
    }
    fs::write(&file, format!("{FIRST}{settings}\n")).map_err(|e| e.to_string())?;
    Ok(file)
}

/// Only a hive may be replaced or removed.
pub fn verify_binary(dest: &Path) -> Result<(), String> {
    // Also recognize 2.14.0 installs, which predate the uninstall command.
    let data = fs::read(dest).map_err(|e| e.to_string())?;
    let signature = b"Restart the client and ask it to call hive_status.";
    if !data.windows(signature.len()).any(|part| part == signature) {
        return Err(format!("Unrecognized file, keeping {}", dest.display()));
    }
    Ok(())
}

/// An entry in the user's Start menu that opens the app.
#[cfg(windows)]
pub fn shortcut(program: &Path) -> Result<(), String> {
    let script = "$ErrorActionPreference = 'Stop'
$place = [IO.Path]::Combine([Environment]::GetFolderPath('Programs'), 'Hive Mind.lnk')
$link = (New-Object -ComObject WScript.Shell).CreateShortcut($place)
$link.TargetPath = $env:HIVE_SETUP_DEST
$link.Arguments = 'ui'
$link.Description = 'One memory for all your coding agents'
$link.Save()";
    let program = program.display().to_string();
    crate::programs::powershell_says(script, &[("HIVE_SETUP_DEST", &program)]).map(|_| ())
}
