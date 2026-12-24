//! The command line of `hive`: every command with its arguments and help text. `commands` holds what they do.

use ai_hive::VERSION;
use clap::{builder::PossibleValuesParser, Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Subcommand)]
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

#[derive(Subcommand)]
pub enum CodexCommands {
    /// Write codices/<project>/YYYY-MM-DD-<sha8>.md from a JSON record file; dead ends become DEAD_END traces
    Write {
        project: String,
        record_file: PathBuf,
    },
}

#[derive(Subcommand)]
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

#[derive(Subcommand)]
pub enum LedgerCommands {
    /// Score a session outcome against test exit code and git diff
    Score(ScoreArgs),
    /// Run a test command and record its real exit code (and the command) as this session's trusted outcome;
    /// exits with the command's exit code. A hive command (`hive`, `ace`) is refused: nothing runs or records.
    /// What scripts/testcache.py calls
    ScoreRun(ScoreRunArgs),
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
    /// PostToolUse hook for Codex: notes the call for the Stop hook (hook JSON on stdin)
    HookTool,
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
        #[arg(long, value_delimiter = ',', value_parser = PossibleValuesParser::new(ai_hive::clients::ids()))]
        agents: Vec<String>,
    },
    /// Remove the per-user executable and shortcut, keeping all notes and settings
    #[command(visible_alias = "remove")]
    Uninstall,
    /// Install the newest version from GitHub
    Update {
        /// Only say whether there is one
        #[arg(long)]
        check: bool,
        /// The daily look that hive starts by itself
        #[arg(long, hide = true, conflicts_with = "check")]
        auto: bool,
    },
    /// Open Hive Mind in a window of its own, the same as `hive ui`
    Setup,
    /// Launch the MCP stdio server (default with piped input)
    Serve(ServeArgs),
    /// BM25 search over vault notes
    Search(SearchArgs),
    /// Code graph from graphify: a ranked neighbourhood, the architecture, or the impact of changes
    Graph(GraphArgs),
    /// Token-budgeted memory pack for a project
    Context(ContextArgs),
    /// Open Hive Mind in a window of its own: agents, projects and setup. It listens on this PC only
    Ui {
        /// Print a link that works once instead of opening the window
        #[arg(long)]
        no_open: bool,
    },
    /// Report index and graph freshness
    Status,
    /// Vault health against AGENTS.md rules
    Lint(LintArgs),
    /// Commit only these vault paths ("chore(vault): snapshot <n> notes"); never .obsidian, never other changes
    Snapshot {
        #[arg(long, num_args = 1.., required = true)]
        paths: Vec<PathBuf>,
    },
    /// Run golden retrieval evaluation suite (vault from the global --vault)
    Eval(EvalArgs),
    /// Run index, search and graph benchmarks
    Bench,
    /// Replay the ledger and vault through select, credit and staleness; print the ADR 0011 targets.
    /// Read-only, but point HIVE_LEDGER and HIVE_VAULT at copies.
    Replay(ReplayArgs),
    /// Show recent session telemetry events or score session outcome
    Ledger(LedgerArgs),
    /// Run cross-platform pre-commit quality gate (lint + tests)
    PreCommit,
    /// Mine recurring zero-hit queries into inbox proposals
    Mine(MineArgs),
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
    Quarantine(QuarantineArgs),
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
    Verify(VerifyArgs),
    /// RATCHET-02: draft lint rules from canonical lessons that ban a `token`; accept ships one
    #[command(args_conflicts_with_subcommands = true)]
    Ratchet(RatchetArgs),
}

#[derive(Args)]
pub struct ScoreArgs {
    #[arg(long)]
    pub session: Option<String>,
    #[arg(long, default_value = "0")]
    pub exit_code: i32,
    #[arg(long)]
    pub project: Option<String>,
    #[arg(long)]
    pub repo: Option<PathBuf>,
    /// always `manual`: a hand-run score never counts as an outcome for ADR 0011 decisions 6 and 7.
    /// Trusted rows come only from `hive pre-commit` and `hive ledger score-run`, which run the tests
    #[arg(long, default_value = "manual", value_parser = ["manual"])]
    pub via: String,
}

#[derive(Args)]
pub struct ScoreRunArgs {
    #[arg(long)]
    pub session: Option<String>,
    #[arg(long)]
    pub project: Option<String>,
    /// repo whose HEAD the outcome is recorded at (default: the current directory)
    #[arg(long)]
    pub repo: Option<PathBuf>,
    /// the test command, after `--`
    #[arg(last = true, required = true)]
    pub cmd: Vec<String>,
}

#[derive(Args)]
pub struct ServeArgs {
    #[arg(long)]
    pub vault: Option<PathBuf>,
    #[arg(long)]
    pub db: Option<PathBuf>,
}

#[derive(Args)]
pub struct SearchArgs {
    pub query: String,
    pub project: Option<String>,
    #[arg(long, default_value = "project")]
    pub scope: String,
    #[arg(long, default_value = "8")]
    pub limit: usize,
}

#[derive(Args)]
pub struct GraphArgs {
    pub repo: String,
    /// neighbourhood: symbols or keywords; architecture: path prefixes; impact: git ref (default HEAD)
    pub query: Option<String>,
    #[arg(long, default_value = "neighbourhood",
          value_parser = ["neighbourhood", "architecture", "impact"])]
    pub mode: String,
    #[arg(long, default_value = "15")]
    pub limit: usize,
}

#[derive(Args)]
pub struct ContextArgs {
    pub project: String,
    pub task: Option<String>,
    #[arg(long, default_value = "1500")]
    pub budget: usize,
    /// Return only this handoff envelope (id from `hive handoff write`)
    #[arg(long)]
    pub handoff: Option<String>,
}

#[derive(Args)]
pub struct LintArgs {
    pub vault: Option<PathBuf>,
    #[arg(long)]
    pub staged: bool,
}

#[derive(Args)]
pub struct EvalArgs {
    pub golden: Option<PathBuf>,
    /// Golden file (same as the positional argument)
    #[arg(long = "golden")]
    pub golden_flag: Option<PathBuf>,
    #[arg(short, default_value = "5")]
    pub k: usize,
    /// Previous --json result to diff per-query ranks against
    #[arg(long)]
    pub baseline: Option<PathBuf>,
    /// Write the full result as JSON to this file
    #[arg(long)]
    pub json: Option<PathBuf>,
    /// Search each case's query together with its `rewrites` (multi-query fusion, as agents call it)
    #[arg(long)]
    pub multi: bool,
}

#[derive(Args)]
pub struct ReplayArgs {
    #[arg(long, default_value = "14")]
    pub days: i64,
    /// Window end, YYYY-MM-DD (default: the last ledger day)
    #[arg(long)]
    pub today: Option<String>,
}

#[derive(Args)]
pub struct LedgerArgs {
    #[command(subcommand)]
    pub command: Option<LedgerCommands>,
    #[arg(long)]
    pub tail: Option<usize>,
    #[arg(long)]
    pub project: Option<String>,
    /// Print provenance coverage (session id + agent) instead of events
    #[arg(long)]
    pub coverage: bool,
}

#[derive(Args)]
pub struct MineArgs {
    #[arg(long, default_value = "2")]
    pub min_count: usize,
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Args)]
pub struct QuarantineArgs {
    #[arg(long, default_value = "")]
    pub session: String,
    #[arg(long, default_value = "")]
    pub agent: String,
    /// YYYY-MM-DD, ISO datetime or epoch seconds
    #[arg(long, default_value = "")]
    pub since: String,
    #[arg(long, default_value = "")]
    pub reason: String,
    /// Remove the rule with this id
    #[arg(long)]
    pub release: Option<String>,
    /// Show active rules
    #[arg(long)]
    pub list: bool,
}

#[derive(Args)]
pub struct VerifyArgs {
    pub scope: String,
    pub bullet_id: String,
    pub artifact: PathBuf,
}

#[derive(Args)]
pub struct RatchetArgs {
    #[command(subcommand)]
    pub cmd: Option<RatchetCommands>,
    /// Playbook scope to scan (default: global and every project playbook)
    pub scope: Option<String>,
}
