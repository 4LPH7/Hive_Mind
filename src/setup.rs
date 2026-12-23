//! Per-user install. The desktop wizard calls the same command as the npm launcher.
use crate::commands::status;
use crate::subcommands::Cli;
use ai_hive::common::{config_dirs, load_config, set_config};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

fn install_record() -> Result<PathBuf, String> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or("Cannot locate your home folder")?;
    Ok(home.join(".local/share/hive/install-dir.txt"))
}

fn destination() -> Result<PathBuf, String> {
    let record = install_record()?;
    let folder = match fs::read_to_string(&record) {
        Ok(dir) => PathBuf::from(dir),
        Err(e) if e.kind() == io::ErrorKind::NotFound => record.parent().unwrap().join("bin"),
        Err(e) => return Err(e.to_string()),
    };
    quoted(&folder)?;
    Ok(folder.join(format!("hive{}", std::env::consts::EXE_SUFFIX)))
}

fn new_file(path: &Path, contents: &str) -> io::Result<()> {
    fs::create_dir_all(path.parent().unwrap())?;
    match fs::File::create_new(path) {
        Ok(mut file) => file.write_all(contents.as_bytes()),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists && path.is_file() => Ok(()),
        Err(e) => Err(e),
    }
}

fn copy_binary(dest: &Path) -> io::Result<()> {
    let src = std::env::current_exe()?;
    if dest.is_file() && (src == dest || fs::read(&src)? == fs::read(dest)?) {
        return Ok(());
    }
    fs::create_dir_all(dest.parent().unwrap())?;
    // A locked executable or interrupted copy must leave the previous install usable.
    let tmp = dest.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&tmp)?;
    let result = (|| {
        io::copy(&mut fs::File::open(&src)?, &mut file)?;
        file.set_permissions(fs::metadata(src)?.permissions())?;
        drop(file);
        fs::rename(&tmp, dest)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

fn quoted(path: &Path) -> Result<String, String> {
    let s = path.to_str().ok_or("Use a UTF-8 folder name")?;
    if !path.is_absolute() || s.contains(['"', '\r', '\n']) {
        return Err(format!(
            "Choose an absolute folder path without quotes or line breaks: {s}"
        ));
    }
    Ok(serde_json::to_string(&s.replace(std::path::MAIN_SEPARATOR, "/")).unwrap())
}

const CLIENTS: &[(&str, &str)] = &[
    ("codex", "Codex / ~/.codex/config.toml"),
    ("cursor", "Cursor / ~/.cursor/mcp.json"),
    (
        "trae",
        "TRAE / MCP settings, add a local stdio server manually",
    ),
    ("claude", "Claude Code / .mcp.json"),
    (
        "antigravity",
        "Antigravity / ~/.gemini/antigravity/mcp_config.json",
    ),
    ("vscode", "VS Code / .vscode/mcp.json"),
    ("stdio", "Other MCP clients / stdio command and arguments"),
];

fn profiles(dest: &Path, agents: &[String]) -> Result<String, String> {
    let cmd = quoted(dest)?;
    let mut entries = vec![];
    for &(id, label) in CLIENTS {
        if !agents.is_empty() && !agents.iter().any(|a| a == id) {
            continue;
        }
        let server = format!(r#"{{"command":{cmd},"args":["serve"]}}"#);
        let body = match id {
            "codex" => format!("[mcp_servers.hive]\ncommand = {cmd}\nargs = [\"serve\"]"),
            "vscode" => format!(
                r#"{{"servers":{{"hive":{{"type":"stdio","command":{cmd},"args":["serve"]}}}}}}"#
            ),
            "stdio" => server,
            _ => format!(r#"{{"mcpServers":{{"hive":{server}}}}}"#),
        };
        entries.push(format!("{label}\n{body}"));
    }
    Ok(entries.join("\n\n"))
}

pub fn install(cli: Cli) -> Result<(), String> {
    let Some(crate::subcommands::Commands::Install {
        demo,
        install_dir,
        agents,
    }) = cli.command
    else {
        unreachable!()
    };
    let old = destination()?;
    let dest = match install_dir {
        Some(dir) => dir.join(old.file_name().unwrap()),
        None => old.clone(),
    };
    let settings = profiles(&dest, &agents)?;
    if old != dest && old.exists() {
        return Err(format!(
            "Uninstall {} before moving Hive. Your notes will be kept.",
            old.display()
        ));
    }
    if dest.exists() {
        verify_binary(&dest)?;
    }
    if cli.db.is_some() || cli.config.is_some() {
        return Err("Install uses your default configuration. Set db in config.toml.".into());
    }
    let current = load_config(None, None, None, None);
    if let Some(e) = current.config_error {
        return Err(e);
    }
    for (key, chosen, existing) in [
        ("HIVE_VAULT", &cli.vault, &current.vault),
        ("HIVE_PROJECTS", &cli.projects, &current.projects),
    ] {
        if chosen.as_ref().is_some_and(|p| p != existing)
            && (current.config_source.is_some() || std::env::var_os(key).is_some())
        {
            return Err(format!(
                "Existing settings kept. Change {key} or your config.toml first."
            ));
        }
    }
    let cfg = load_config(cli.vault, cli.projects, None, None);
    let vault = quoted(&cfg.vault)?;
    let projects = quoted(&cfg.projects)?;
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
    if demo {
        let today = chrono::Local::now().format("%Y-%m-%d");
        new_file(
            &cfg.vault.join("projects/demo/_memory.md"),
            &format!(
                "---\ntype: project-memory\nproject: demo\nagent: user\nstatus: active\nupdated: {today}\n---\n\
                 # Demo\n\n## What it is\nDemo uses SQLite for local storage.\n"
            ),
        )
        .map_err(|e| format!("Cannot add demo note: {e}"))?;
    }
    let record = install_record()?;
    new_file(&record, dest.parent().unwrap().to_str().unwrap()).map_err(|e| e.to_string())?;
    if destination()? != dest {
        return Err("A different install directory is registered. Run uninstall first.".into());
    }
    copy_binary(&dest).map_err(|e| {
        format!(
            "Cannot install {}: {e}. Close running Hive clients and retry.",
            dest.display()
        )
    })?;
    if !agents.is_empty() {
        let file = dest.with_file_name("hive-connections.txt");
        let text = format!("# Generated Hive connection settings\n{settings}\n");
        if file.exists()
            && !fs::read_to_string(&file)
                .map_err(|e| e.to_string())?
                .starts_with("# Generated Hive connection settings\n")
        {
            return Err(format!(
                "Keeping existing {}. Move it before exporting.",
                file.display()
            ));
        }
        if file.is_symlink() {
            return Err("Refusing to write through a symlink".into());
        }
        fs::write(&file, text).map_err(|e| e.to_string())?;
        println!("Connection guide: {}", file.display());
    }
    set_config(saved.clone());
    status(saved)?;
    println!(
        "\nInstalled Hive {} at {}\n",
        ai_hive::VERSION,
        dest.display()
    );
    let prefix = if cfg!(windows) { "& " } else { "" };
    println!(
        "Check your installation:\n{prefix}{} status",
        quoted(&dest)?
    );
    if demo {
        println!("{prefix}{} context demo", quoted(&dest)?);
    }
    println!(
        "\nMerge one entry into your client settings. Keep existing entries.\n\n{}",
        settings
    );
    println!("\nRestart the client and ask it to call hive_status.");
    Ok(())
}

fn verify_binary(dest: &Path) -> Result<(), String> {
    // Also recognize 2.14.0 installs, which predate the uninstall command.
    let data = fs::read(dest).map_err(|e| e.to_string())?;
    let signature = b"Restart the client and ask it to call hive_status.";
    if !data.windows(signature.len()).any(|part| part == signature) {
        return Err(format!("Unrecognized file, keeping {}", dest.display()));
    }
    Ok(())
}

pub fn uninstall() -> Result<(), String> {
    let dest = destination()?;
    if dest.try_exists().map_err(|e| e.to_string())? {
        verify_binary(&dest)?;
        #[cfg(not(windows))]
        fs::remove_file(&dest).map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    {
        let result = powershell()?
            .args(["-NoProfile", "-Command", include_str!("uninstall.ps1")])
            .env("HIVE_SETUP_DEST", &dest)
            .env(
                "HIVE_SETUP_EXE",
                std::env::current_exe().map_err(|e| e.to_string())?,
            )
            .status()
            .map_err(|e| e.to_string())?;
        if !result.success() {
            return Err("Uninstall incomplete. Close Hive clients and retry.".into());
        }
    }
    println!(
        "Hive uninstalled. Notes, settings and state kept. Remove the Hive entry from each agent."
    );
    Ok(())
}

#[cfg(windows)]
fn powershell() -> Result<std::process::Command, String> {
    let shell = PathBuf::from(std::env::var_os("SystemRoot").ok_or("Missing SystemRoot")?)
        .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    Ok(std::process::Command::new(shell))
}

#[cfg(windows)]
pub fn window() -> Result<(), String> {
    let cfg = load_config(None, None, None, None);
    let dest = destination()?;
    let result = powershell()?
        .args([
            "-NoLogo",
            "-NoProfile",
            "-STA",
            "-Command",
            include_str!("setup.ps1"),
        ])
        .env(
            "HIVE_SETUP_EXE",
            std::env::current_exe().map_err(|e| e.to_string())?,
        )
        .env("HIVE_SETUP_VERSION", ai_hive::VERSION)
        .env("HIVE_SETUP_DEST", &dest)
        .env("HIVE_SETUP_VAULT", cfg.vault)
        .env("HIVE_SETUP_PROJECTS", cfg.projects)
        .env("HIVE_SETUP_CONFIG", cfg.config_source.unwrap_or_default())
        .env("HIVE_SETUP_CLIENTS", profiles(&dest, &[])?)
        .status()
        .map_err(|e| format!("Cannot open Windows PowerShell: {e}"))?;
    if !result.success() {
        return Err("Could not open the setup window. Run hive install from PowerShell.".into());
    }
    Ok(())
}
