//! What each `hive` command does, one function per command: search, checks and measurements here, everything that writes
//! to the learning loop in `learning`. Each gets the merged configuration and its own arguments and prints its result.

use crate::subcommands::*;
use ai_hive::common::HiveConfig;
use ai_hive::index::Index;
use ai_hive::lint::{format_report, Finding};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::exit;

mod learning;
pub use learning::*;

pub type Done = Result<(), Box<dyn std::error::Error>>;

pub fn serve(cfg: HiveConfig, a: ServeArgs) -> Done {
    ai_hive::update::start_if_due(&cfg);
    ai_hive::mcp::serve(a.vault.or(Some(cfg.vault)), a.db.or(Some(cfg.db)))?;
    Ok(())
}

pub fn update(cfg: &HiveConfig, check: bool, auto: bool) -> Done {
    use ai_hive::update;
    if auto {
        update::by_itself(cfg)?;
        return Ok(());
    }
    let found = if check {
        update::look(cfg)?
    } else {
        update::by_hand(cfg)?
    };
    let running = ai_hive::VERSION;
    match found {
        None => println!("Hive {running} is the newest version."),
        Some(new) if check => {
            println!("Hive {new} is available, this is {running}. `hive update` installs it.")
        }
        Some(new) => {
            println!("Hive {new} is installed. Restart your agents, they run the old version until then.")
        }
    }
    Ok(())
}

pub fn search(cfg: HiveConfig, a: SearchArgs) -> Done {
    let mut idx = Index::new(Some(cfg.vault), Some(cfg.db))?;
    let hits = ai_hive::fusion::search_recorded(
        &mut idx,
        &cfg.ledger,
        &a.query,
        &[],
        &a.project.unwrap_or_default(),
        a.limit,
        &a.scope,
    )?;
    if hits.is_empty() {
        println!("no matching notes");
    }
    for h in hits {
        println!(
            "- {} ({}{}, {}, {}) {}\n  {}",
            h.path,
            h.r#type,
            ai_hive::mcp::unreviewed(&h.path),
            h.status,
            h.updated,
            h.title,
            h.snippet
        );
    }
    Ok(())
}

pub fn graph(cfg: HiveConfig, a: GraphArgs) -> Done {
    let query = a.query.unwrap_or_default();
    let res = match a.mode.as_str() {
        "architecture" => ai_hive::mcp::tool_graph_architecture(&a.repo, &query, a.limit)?,
        "impact" => ai_hive::mcp::tool_graph_impact(&a.repo, &query, a.limit)?,
        _ => {
            let mut idx = Index::new(Some(cfg.vault), Some(cfg.db))?;
            ai_hive::mcp::tool_graph(&mut idx, &a.repo, &query, a.limit, false)?
        }
    };
    println!("{res}");
    Ok(())
}

pub fn context(cfg: HiveConfig, a: ContextArgs) -> Done {
    let mut idx = Index::new(Some(cfg.vault), Some(cfg.db))?;
    let task = a.task.unwrap_or_default();
    let handoff = a.handoff.unwrap_or_default();
    let res = ai_hive::mcp::tool_context(&mut idx, &a.project, &task, &[], a.budget, &handoff)?;
    println!("{res}");
    Ok(())
}

/// Config source and ledger path, notes indexed, then graph freshness per active project.
pub fn status(cfg: HiveConfig) -> Result<(), String> {
    println!("{}", ai_hive::common::config_summary(&cfg));
    if let Some(news) = ai_hive::update::tell(&cfg) {
        println!("{news}");
    }
    let mut idx = Index::new(Some(cfg.vault), Some(cfg.db.clone()))?;
    let health = ai_hive::health::check(&mut idx);
    if let Some(e) = health.index_error {
        return Err(e);
    }
    println!(
        "vault {}: {} notes indexed ({})",
        idx.vault.display(),
        health.notes,
        cfg.db.display()
    );
    let active_work = idx.note("_meta/active-work.md").unwrap_or_else(|e| {
        println!("graph freshness: not checked: {e}");
        None
    });
    let active_work = active_work.unwrap_or_default();
    if !health.unreadable.is_empty() {
        let names = health.unreadable.join(", ");
        println!("not indexed, because they are not UTF-8 text: {names}");
    }
    if health.waiting > 0 {
        let waiting = health.waiting;
        println!("inbox: {waiting} notes that agents proposed wait for you to file or delete them");
    }
    for line in ai_hive::mcp::graph_coverage(&active_work, ai_hive::mcp::resolve_repo_graph) {
        println!("{line}");
    }
    Ok(())
}

/// Print the findings; true when one is an ERROR.
fn print_findings(findings: &[Finding]) -> bool {
    println!("{}", format_report(findings));
    findings.iter().any(|f| f.severity == "ERROR")
}

pub fn lint(cfg: HiveConfig, a: LintArgs) -> Done {
    let vault = a.vault.unwrap_or(cfg.vault);
    let staged = a.staged.then(|| ai_hive::lint::staged_notes(&vault));
    let staged = staged.transpose()?;
    if print_findings(&ai_hive::lint::lint(&vault, staged.as_ref())) {
        exit(1);
    }
    Ok(())
}

pub fn snapshot(cfg: HiveConfig, paths: &[PathBuf]) -> Done {
    match ai_hive::snapshot::snapshot(&cfg.vault, paths) {
        Ok(msg) => println!("{msg}"),
        Err(e) => {
            eprintln!("hive snapshot: {e}");
            exit(1);
        }
    }
    Ok(())
}

pub fn eval(cfg: HiveConfig, a: EvalArgs) -> Done {
    use ai_hive::eval::{evaluate, format_report, load_cases, load_report};
    let mut idx = Index::new(Some(cfg.vault), Some(cfg.db))?;
    let golden = a.golden_flag.or(a.golden);
    let golden = golden.unwrap_or_else(|| PathBuf::from("eval_golden.json"));
    let report = evaluate(&mut idx, &load_cases(&golden)?, a.k, a.multi)?;
    let base = a.baseline.as_deref().map(load_report).transpose()?;
    println!("{}", format_report(&report, base.as_ref()));
    if let Some(out) = a.json {
        let body = serde_json::to_string_pretty(&report)?;
        fs::write(&out, body).map_err(|e| format!("failed writing {}: {}", out.display(), e))?;
    }
    Ok(())
}

pub fn bench(cfg: HiveConfig) -> Done {
    let mut idx = Index::new(Some(cfg.vault), Some(cfg.db))?;
    println!("{}", ai_hive::bench::run_bench(&mut idx)?);
    Ok(())
}

pub fn replay(cfg: HiveConfig, a: ReplayArgs) -> Done {
    let today = a
        .today
        .map(|t| chrono::NaiveDate::parse_from_str(&t, "%Y-%m-%d"))
        .transpose()
        .map_err(|e| format!("replay: bad --today: {e}"))?;
    let report = ai_hive::replay::run(&cfg.ledger, &cfg.vault, a.days, today)?;
    println!("{report}");
    Ok(())
}

pub fn pre_commit(cfg: HiveConfig) -> Done {
    println!("=== [1/2] Running hive lint ===");
    if print_findings(&ai_hive::lint::lint(&cfg.vault, None)) {
        eprintln!("pre-commit: lint failed with errors");
        exit(1);
    }
    // RATCHET-02: shipped repo rules block staged files
    let bad = ai_hive::ratchet::staged_violations(&cfg.vault, Path::new("."))?;
    for (path, line, r) in &bad {
        println!(
            "ERROR ratchet-violation {path}:{line}: `{}` is banned by {}",
            r.pattern, r.id
        );
    }
    if !bad.is_empty() {
        exit(1);
    }

    // the same lookup cargo does: this folder, then its parents
    let cwd = std::env::current_dir()?;
    if !cwd.ancestors().any(|d| d.join("Cargo.toml").is_file()) {
        println!("pre-commit: lint passed; no Cargo.toml here, so no tests were run");
        return Ok(());
    }
    println!("=== [2/2] Running Rust test suite ===");
    let status = ai_hive::programs::command("cargo")
        .args(["test", "--quiet"])
        .status();
    // ADR 0011: a real test run in a Rust repo is this session's outcome signal
    if let (Ok(s), true) = (&status, Path::new("Cargo.toml").is_file()) {
        let code = s.code().unwrap_or(1);
        let (ledger, vault) = (&cfg.ledger, &cfg.vault);
        match ai_hive::scoring::score_session(ledger, vault, None, code, None, None, "pre-commit") {
            Ok(r) if r.scored => println!(
                "pre-commit: outcome recorded for session {} (exit {}; {} cited bullets credit at Stop)",
                r.session_id,
                r.test_exit_code,
                r.bullets.len()
            ),
            Ok(r) => println!("pre-commit: not scored: {}", r.reason),
            Err(e) => eprintln!("pre-commit: scoring skipped: {e}"),
        }
    }
    if !status.is_ok_and(|s| s.success()) {
        eprintln!("pre-commit: cargo test failed");
        exit(1);
    }
    println!("All pre-commit checks passed cleanly.");
    Ok(())
}
