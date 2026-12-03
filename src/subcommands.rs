//! The `hive` subcommand groups below the top-level `Commands` (split out of main.rs to keep it short).

use clap::Subcommand;
use std::path::PathBuf;

/// `hive status`: config source and ledger path, notes indexed, then graph freshness per active project.
pub fn status(cfg: ai_hive::common::HiveConfig) -> Result<(), String> {
    println!("{}", ai_hive::common::config_summary(&cfg));
    let mut idx = ai_hive::index::Index::new(Some(cfg.vault), Some(cfg.db.clone()))?;
    idx.refresh(false)?;
    let total: i64 = idx
        .conn
        .query_row("SELECT count(*) FROM notes", [], |r| r.get(0))
        .unwrap_or(0);
    println!(
        "vault {}: {} notes indexed ({})",
        idx.vault.display(),
        total,
        cfg.db.display()
    );
    let active_work = idx.note("_meta/active-work.md");
    for line in ai_hive::mcp::graph_coverage(&active_work, ai_hive::mcp::resolve_repo_graph) {
        println!("{line}");
    }
    Ok(())
}

/// The hook JSON a client pipes to a hook; nothing when stdin is a terminal (a manual run).
pub fn hook_input() -> ai_hive::hooks::HookInput {
    use std::io::{IsTerminal, Read};
    let mut buf = String::new();
    if !std::io::stdin().is_terminal() {
        let _ = std::io::stdin().read_to_string(&mut buf);
    }
    ai_hive::hooks::HookInput::parse(&buf)
}

/// Read a user-supplied input file (delta, codex or handoff record) and name it on failure,
/// so a missing file is not reported as a bare `Os { code: 2, kind: NotFound }`.
pub fn read_input(path: &std::path::Path, command: &str) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| {
        format!(
            "{command}: cannot read {}: {e} (create the file first, in an earlier step)",
            path.display()
        )
    })
}

#[derive(Subcommand, Debug)]
pub enum RatchetCommands {
    /// Ship a proposed rule (human step): appends it to _meta/ratchet_rules.jsonl
    Accept {
        rule_id: String,
        #[arg(long, value_parser = ["vault", "repo"])]
        target: Option<String>,
        #[arg(long)]
        glob: Option<String>,
    },
    /// List shipped rules
    List,
    /// RATCHET-03: propose retiring canonical lessons injected in >= 20 sessions and never tagged helpful
    Release { scope: Option<String> },
}

#[derive(Subcommand, Debug)]
pub enum CodexCommands {
    /// Write codices/<project>/YYYY-MM-DD-<sha8>.md from a JSON record file; dead ends become DEAD_END traces
    Write {
        project: String,
        record_file: PathBuf,
    },
}

#[derive(Subcommand, Debug)]
pub enum TraceCommands {
    /// Leave a trace: kind is DEAD_END, RECENT_FIX or HOT_FILE
    Add {
        project: String,
        kind: String,
        target: String,
        summary: String,
    },
    /// Show active traces for a project, strongest first
    List { project: String },
}

#[derive(Subcommand, Debug)]
pub enum LedgerCommands {
    /// Score a session outcome against test exit code and git diff
    Score {
        #[arg(long)]
        session: Option<String>,
        #[arg(long, default_value = "0")]
        exit_code: i32,
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        repo: Option<PathBuf>,
        /// always `manual`: a hand-run score never counts as an outcome for ADR 0011 decisions 6 and 7.
        /// Trusted rows come only from `hive pre-commit` and `hive ledger score-run`, which run the tests
        #[arg(long, default_value = "manual", value_parser = ["manual"])]
        via: String,
    },
    /// Run a test command and record its real exit code (and the command) as this session's trusted outcome;
    /// exits with the command's exit code. A hive command (`hive`, `ace`) is refused: nothing runs or records.
    /// What scripts/testcache.py calls
    ScoreRun {
        #[arg(long)]
        session: Option<String>,
        #[arg(long)]
        project: Option<String>,
        /// repo whose HEAD the outcome is recorded at (default: the current directory)
        #[arg(long)]
        repo: Option<PathBuf>,
        /// the test command, after `--`
        #[arg(last = true, required = true)]
        cmd: Vec<String>,
    },
}

#[derive(Subcommand)]
pub enum AceCommands {
    /// Merge JSON delta ops into a playbook
    Apply {
        scope: String,
        ops_file: Option<PathBuf>,
    },
    /// Show bullets that hive_context would inject
    Show { scope: String, task: Option<String> },
    /// SessionStart hook: reads the client's hook JSON on stdin (scope defaults to the cwd's project)
    HookStart { scope: Option<String> },
    /// Stop hook: hot-file traces and the ACE checkpoint decision (hook JSON on stdin)
    HookStop { scope: Option<String> },
}
