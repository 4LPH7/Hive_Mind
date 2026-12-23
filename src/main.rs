use ai_hive::common::{load_config, preflight, set_config};
use clap::Parser;
use std::process::ExitCode;

mod commands;
mod setup;
mod subcommands;
use commands::Done;
use subcommands::*;

fn main() -> ExitCode {
    let Err(e) = run() else {
        return ExitCode::SUCCESS;
    };
    // as written: a `main` that returns the error prints it in debug form, with \" and \n in the text
    eprintln!("Error: {e}");
    ExitCode::FAILURE
}

fn run() -> Done {
    // Explorer opens a console. MCP clients supply pipes and must never get a GUI.
    #[cfg(windows)]
    if std::env::args_os().len() <= 1 && std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        return setup::window().map_err(Into::into);
    }
    let cli = Cli::parse();
    match cli.command {
        Some(Commands::Uninstall) => return setup::uninstall().map_err(Into::into),
        Some(Commands::Install { .. }) => return setup::install(cli).map_err(Into::into),
        #[cfg(windows)]
        Some(Commands::Setup) => return setup::window().map_err(Into::into),
        _ => {}
    }
    let cfg = load_config(cli.vault, cli.projects, cli.db, cli.config.as_deref());
    set_config(cfg.clone());
    let command = cli.command.unwrap_or(Commands::Serve(ServeArgs {
        vault: None,
        db: None,
    }));
    let vault_override = match &command {
        Commands::Serve(a) => a.vault.as_deref(),
        Commands::Lint(a) => a.vault.as_deref(),
        _ => None,
    };
    // the page also opens without a vault, to say what is wrong
    if let Commands::Ui { no_open } = command {
        let broken = preflight(&cfg, None).err();
        return ai_hive::ui::run(cfg, broken, !no_open).map_err(Into::into);
    }
    if let Err(e) = preflight(&cfg, vault_override) {
        return without_vault(&command, e);
    }
    match command {
        Commands::Install { .. } | Commands::Uninstall | Commands::Ui { .. } => unreachable!(),
        #[cfg(windows)]
        Commands::Setup => unreachable!(),
        Commands::Serve(a) => commands::serve(cfg, a),
        Commands::Search(a) => commands::search(cfg, a),
        Commands::Graph(a) => commands::graph(cfg, a),
        Commands::Context(a) => commands::context(cfg, a),
        Commands::Status => commands::status(cfg).map_err(Into::into),
        Commands::Lint(a) => commands::lint(cfg, a),
        Commands::Snapshot { paths } => commands::snapshot(cfg, &paths),
        Commands::Eval(a) => commands::eval(cfg, a),
        Commands::Bench => commands::bench(cfg),
        Commands::Replay(a) => commands::replay(cfg, a),
        Commands::Ledger(a) => commands::ledger(cfg, a),
        Commands::PreCommit => commands::pre_commit(cfg),
        Commands::Mine(a) => commands::mine(cfg, a),
        Commands::Ace { cmd } => commands::ace(cfg, cmd),
        Commands::Trace { cmd } => commands::trace(cfg, cmd),
        Commands::Audit { target } => commands::audit(cfg, &target),
        Commands::Quarantine(a) => commands::quarantine(cfg, a),
        Commands::Codex { cmd } => commands::codex(cfg, cmd),
        Commands::Handoff { cmd } => commands::handoff(cfg, cmd),
        Commands::Verify(a) => commands::verify(cfg, a),
        Commands::Ratchet(a) => commands::ratchet(cfg, a),
    }
}

/// The vault or its config is unusable. A hook never fails the session; hook-start tells the agent instead, so lost
/// memory is not silent.
fn without_vault(command: &Commands, why: String) -> Done {
    let Commands::Ace { cmd } = command else {
        return Err(why.into());
    };
    match cmd {
        AceCommands::HookStart { .. } => {
            let text = format!("Hive memory is OFF for this session: {why}");
            let input = commands::hook_input();
            println!("{}", ai_hive::hooks::session_context(&input, text));
        }
        AceCommands::HookTool | AceCommands::HookStop { .. } => eprintln!("{why}"),
        _ => return Err(why.into()),
    }
    Ok(())
}
