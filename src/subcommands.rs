//! The `hive` subcommand groups below the top-level `Commands` (split out of main.rs to keep it short).

use ai_hive::VERSION;
use clap::{Parser, Subcommand};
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
    let active_work = idx.note("_meta/active-work.md").unwrap_or_else(|e| {
        println!("graph freshness: not checked: {e}");
        None
    });
    let active_work = active_work.unwrap_or_default();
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
    /// List the lessons of a playbook that have no state record (written before 2.7, or the record was lost)
    Approve {
        scope: String,
        /// Record them as canonical: you vouch for every lesson listed
        #[arg(long)]
        yes: bool,
    },
    /// SessionStart hook: reads the client's hook JSON on stdin (scope defaults to the cwd's project)
    HookStart { scope: Option<String> },
    /// Stop hook: hot-file traces and the ACE checkpoint decision (hook JSON on stdin)
    HookStop { scope: Option<String> },
}

#[derive(Parser)]
#[command(
    name = "hive",
    version = VERSION,
    about = "High-performance shared memory for AI coding agents"
)]
pub struct Cli {
    #[arg(long, global = true)]
    pub vault: Option<PathBuf>,
    #[arg(long, global = true)]
    pub projects: Option<PathBuf>,
    #[arg(long, global = true)]
    pub db: Option<PathBuf>,
    #[arg(long, global = true)]
    pub config: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Install Hive for this user, prepare the vault and print client settings
    Install {
        /// Add a sample note without replacing existing notes
        #[arg(long)]
        demo: bool,
        /// Absolute folder for the Hive executable
        #[arg(long)]
        install_dir: Option<PathBuf>,
        /// Comma-separated client profiles to export beside Hive
        #[arg(long, value_delimiter = ',', value_parser = ["codex","cursor","trae","claude","antigravity","vscode","stdio"])]
        agents: Vec<String>,
    },
    /// Remove the per-user executable and shortcut, keeping all notes and settings
    #[command(visible_alias = "remove")]
    Uninstall,
    /// Open the graphical setup and connection guide
    #[cfg(windows)]
    Setup,
    /// Launch the MCP stdio server (default with piped input)
    Serve {
        #[arg(long)]
        vault: Option<PathBuf>,
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// BM25 search over vault notes
    Search {
        query: String,
        project: Option<String>,
        #[arg(long, default_value = "project")]
        scope: String,
        #[arg(long, default_value = "8")]
        limit: usize,
    },
    /// Code graph from graphify: a ranked neighbourhood, the architecture, or the impact of changes
    Graph {
        repo: String,
        /// neighbourhood: symbols or keywords; architecture: path prefixes; impact: git ref (default HEAD)
        query: Option<String>,
        #[arg(long, default_value = "neighbourhood",
              value_parser = ["neighbourhood", "architecture", "impact"])]
        mode: String,
        #[arg(long, default_value = "15")]
        limit: usize,
    },
    /// Token-budgeted memory pack for a project
    Context {
        project: String,
        task: Option<String>,
        #[arg(long, default_value = "1500")]
        budget: usize,
        /// Return only this handoff envelope (id from `hive handoff write`)
        #[arg(long)]
        handoff: Option<String>,
    },
    /// Report index and graph freshness
    Status,
    /// Vault health against AGENTS.md rules
    Lint {
        vault: Option<PathBuf>,
        #[arg(long)]
        staged: bool,
    },
    /// Commit only these vault paths ("chore(vault): snapshot <n> notes"); never .obsidian, never other changes
    Snapshot {
        #[arg(long, num_args = 1.., required = true)]
        paths: Vec<PathBuf>,
    },
    /// Run golden retrieval evaluation suite (vault from the global --vault)
    Eval {
        golden: Option<PathBuf>,
        /// Golden file (same as the positional argument)
        #[arg(long = "golden")]
        golden_flag: Option<PathBuf>,
        #[arg(short, default_value = "5")]
        k: usize,
        /// Previous --json result to diff per-query ranks against
        #[arg(long)]
        baseline: Option<PathBuf>,
        /// Write the full result as JSON to this file
        #[arg(long)]
        json: Option<PathBuf>,
        /// Search each case's query together with its `rewrites` (multi-query fusion, as agents call it)
        #[arg(long)]
        multi: bool,
    },
    /// Run index, search and graph benchmarks
    Bench,
    /// Replay the ledger and vault through select, credit and staleness; print the ADR 0011 targets.
    /// Read-only, but point HIVE_LEDGER and HIVE_VAULT at copies.
    Replay {
        #[arg(long, default_value = "14")]
        days: i64,
        /// Window end, YYYY-MM-DD (default: the last ledger day)
        #[arg(long)]
        today: Option<String>,
    },
    /// Show recent session telemetry events or score session outcome
    Ledger {
        #[command(subcommand)]
        command: Option<LedgerCommands>,
        #[arg(long)]
        tail: Option<usize>,
        #[arg(long)]
        project: Option<String>,
        /// Print provenance coverage (session id + agent) instead of events
        #[arg(long)]
        coverage: bool,
    },
    /// Print the best installed skill for a task. --scope all also sends the task to the public registry and lists
    /// its candidates (never installed; --auto-install true is refused)
    Skill {
        task: String,
        #[arg(long, default_value = "false", action = clap::ArgAction::Set)]
        auto_install: bool,
        #[arg(long, default_value = "local")]
        scope: String,
    },
    /// Run cross-platform pre-commit quality gate (lint + tests)
    PreCommit,
    /// Mine recurring zero-hit queries and skill misses into inbox proposals
    Mine {
        #[arg(long, default_value = "2")]
        min_count: usize,
        #[arg(long)]
        dry_run: bool,
    },
    /// ACE playbook curator operations
    Ace {
        #[command(subcommand)]
        cmd: AceCommands,
    },
    /// Stigmergic traces: short decaying signals agents leave for each other (writes only hive.sqlite)
    Trace {
        #[command(subcommand)]
        cmd: TraceCommands,
    },
    /// GOV-03: provenance chain of a bullet id, trace:<n> or codex file stem
    Audit { target: String },
    /// GOV-01: reversible quarantine of everything from a session or agent (rules only; items never edited)
    Quarantine {
        #[arg(long, default_value = "")]
        session: String,
        #[arg(long, default_value = "")]
        agent: String,
        /// YYYY-MM-DD, ISO datetime or epoch seconds
        #[arg(long, default_value = "")]
        since: String,
        #[arg(long, default_value = "")]
        reason: String,
        /// Remove the rule with this id
        #[arg(long)]
        release: Option<String>,
        /// Show active rules
        #[arg(long)]
        list: bool,
    },
    /// Session codices: immutable vault notes from hive-ace checkpoint records
    Codex {
        #[command(subcommand)]
        cmd: CodexCommands,
    },
    /// Handoff envelopes: a codex plus status, role, completed items and artifact paths (HAND-01)
    Handoff {
        #[command(subcommand)]
        cmd: CodexCommands,
    },
    /// QUOR-06: record a cross-agent verification of a lesson, backed by an artifact file
    Verify {
        scope: String,
        bullet_id: String,
        artifact: PathBuf,
    },
    /// RATCHET-02: draft lint rules from canonical lessons that ban a `token`; accept ships one
    #[command(args_conflicts_with_subcommands = true)]
    Ratchet {
        #[command(subcommand)]
        cmd: Option<RatchetCommands>,
        /// Playbook scope to scan (default: global and every project playbook)
        scope: Option<String>,
    },
}
