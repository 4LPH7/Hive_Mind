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
    let cli = if std::env::args_os().len() <= 1 && ai_hive::ui::started_by_hand() {
        Cli::parse_from(["hive", "ui"])
    } else {
        Cli::parse()
    };
    match cli.command {
        Some(Commands::Uninstall) => return setup::uninstall().map_err(Into::into),
        Some(Commands::Install { .. }) => return setup::install(cli).map_err(Into::into),
        _ => {}
    }
    // nobody has chosen a vault on this PC yet
    let first = cli.vault.is_none() && std::env::var_os("HIVE_VAULT").is_none();
    let cfg = load_config(cli.vault, cli.projects, cli.db, cli.config.as_deref());
    set_config(cfg.clone());
    // needs no vault
    if let Some(Commands::Update { check, auto }) = cli.command {
        return commands::update(&cfg, check, auto);
    }
    let command = cli.command.unwrap_or(Commands::Serve(ServeArgs {
        vault: None,
        db: None,
    }));
    let vault_override = match &command {
        Commands::Serve(a) => a.vault.as_deref(),
        Commands::Lint(a) => a.vault.as_deref(),
        _ => None,
    };
    // the app also opens without a vault: to choose one, or to say what is wrong
    let no_open = match command {
        Commands::Ui { no_open } => Some(no_open),
        Commands::Setup => Some(false),
        _ => None,
    };
    if let Some(no_open) = no_open {
        let vault = if first && cfg.config_source.is_none() {
            ai_hive::ui::Vault::Unset
        } else {
            preflight(&cfg, None)
                .map_or_else(ai_hive::ui::Vault::Broken, |()| ai_hive::ui::Vault::Fine)
        };
        return ai_hive::ui::run(cfg, vault, !no_open).map_err(Into::into);
    }
    if let Err(e) = preflight(&cfg, vault_override) {
        return without_vault(&command, e);
    }
    match command {
        Commands::Install { .. }
        | Commands::Uninstall
        | Commands::Update { .. }
        | Commands::Ui { .. }
        | Commands::Setup => {
            unreachable!()
        }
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
