//! `hive install` and `hive uninstall`. The app installs through the same library code.
use crate::commands::status;
use crate::subcommands::{Cli, Commands};
use ai_hive::common::set_config;
use ai_hive::install::{destination, quoted, verify_binary, Plan};

pub fn install(cli: Cli) -> Result<(), String> {
    let Some(Commands::Install {
        demo,
        install_dir,
        agents,
    }) = cli.command
    else {
        unreachable!()
    };
    if cli.db.is_some() || cli.config.is_some() {
        return Err("Install uses your default configuration. Set db in config.toml.".into());
    }
    let done = ai_hive::install::install(Plan {
        vault: cli.vault,
        projects: cli.projects,
        install_dir,
        agents,
        demo,
    })?;
    if let Some(guide) = &done.guide {
        println!("Connection guide: {}", guide.display());
    }
    set_config(done.config.clone());
    status(done.config)?;
    println!(
        "\nInstalled Hive {} at {}\n",
        ai_hive::VERSION,
        done.program.display()
    );
    let prefix = if cfg!(windows) { "& " } else { "" };
    let program = quoted(&done.program)?;
    println!("Check your installation:\n{prefix}{program} status");
    if demo {
        println!("{prefix}{program} context demo");
    }
    println!(
        "\nMerge one entry into your client settings. Keep existing entries.\n\n{}",
        done.settings
    );
    println!("\nRestart the client and ask it to call hive_status.");
    Ok(())
}

pub fn uninstall() -> Result<(), String> {
    let dest = destination()?;
    if dest.try_exists().map_err(|e| e.to_string())? {
        verify_binary(&dest)?;
        #[cfg(not(windows))]
        std::fs::remove_file(&dest).map_err(|e| e.to_string())?;
    }
    #[cfg(windows)]
    {
        let result = ai_hive::programs::powershell(include_str!("uninstall.ps1"))?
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
