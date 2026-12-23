use ai_hive::ace::DeltaOps;
use ai_hive::bench::run_bench;
use ai_hive::common::load_config;
use ai_hive::eval::{evaluate, format_report as format_eval, load_cases, load_report};
use ai_hive::index::Index;
use ai_hive::lint::{format_report, lint, staged_notes};
use ai_hive::mcp::{serve, tool_context, tool_graph};
use clap::Parser;
use std::fs;
use std::io::{self, Read};
use std::path::PathBuf;

mod setup;
mod subcommands;
use subcommands::*;

fn main() -> std::process::ExitCode {
    let Err(e) = run() else {
        return std::process::ExitCode::SUCCESS;
    };
    // as written: a `main` that returns the error prints it in debug form, with \" and \n in the text
    eprintln!("Error: {e}");
    std::process::ExitCode::FAILURE
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() <= 1 {
        // Explorer opens a console. MCP clients supply pipes and must never get a GUI.
        #[cfg(windows)]
        if std::io::IsTerminal::is_terminal(&io::stdin()) {
            return setup::window().map_err(Into::into);
        }
        ai_hive::common::preflight(&ai_hive::common::active_config(), None)?;
        return serve(None, None).map_err(|e| e.into());
    } else {
        let cli = Cli::parse();
        match cli.command {
            Some(Commands::Uninstall) => return setup::uninstall().map_err(Into::into),
            Some(Commands::Install { .. }) => return setup::install(cli).map_err(Into::into),
            #[cfg(windows)]
            Some(Commands::Setup) => return setup::window().map_err(Into::into),
            _ => {}
        }
        let cfg = load_config(cli.vault, cli.projects, cli.db, cli.config.as_deref());
        ai_hive::common::set_config(cfg.clone());
        let command = cli.command.unwrap_or(Commands::Serve {
            vault: None,
            db: None,
        });
        let vault_override = match &command {
            Commands::Serve { vault, .. } | Commands::Lint { vault, .. } => vault.as_deref(),
            _ => None,
        };
        if let Err(e) = ai_hive::common::preflight(&cfg, vault_override) {
            // a hook never fails the session; hook-start tells the agent instead, so lost memory is not silent
            match &command {
                Commands::Ace {
                    cmd: AceCommands::HookStart { .. },
                } => {
                    let text = format!("Hive memory is OFF for this session: {e}");
                    println!("{}", ai_hive::hooks::session_context(&hook_input(), text));
                }
                Commands::Ace {
                    cmd: AceCommands::HookStop { .. },
                } => eprintln!("{e}"),
                _ => return Err(e.into()),
            }
            return Ok(());
        }
        match command {
            Commands::Install { .. } | Commands::Uninstall => unreachable!(),
            #[cfg(windows)]
            Commands::Setup => unreachable!(),
            Commands::Serve { vault, db } => {
                serve(vault.or(Some(cfg.vault)), db.or(Some(cfg.db)))?;
            }
            Commands::Search {
                query,
                project,
                scope,
                limit,
            } => {
                let mut idx = Index::new(Some(cfg.vault), Some(cfg.db))?;
                let proj = project.as_deref().unwrap_or("");
                let hits = ai_hive::fusion::search_recorded(
                    &mut idx,
                    &cfg.ledger,
                    &query,
                    &[],
                    proj,
                    limit,
                    &scope,
                )?;
                if hits.is_empty() {
                    println!("no matching notes");
                } else {
                    for h in hits {
                        println!(
                            "- {} ({}, {}, {}) {}\n  {}",
                            h.path, h.r#type, h.status, h.updated, h.title, h.snippet
                        );
                    }
                }
            }
            Commands::Graph {
                repo,
                query,
                mode,
                limit,
            } => {
                let query = query.unwrap_or_default();
                let res = match mode.as_str() {
                    "architecture" => ai_hive::mcp::tool_graph_architecture(&repo, &query, limit)?,
                    "impact" => ai_hive::mcp::tool_graph_impact(&repo, &query, limit)?,
                    _ => {
                        let mut idx = Index::new(Some(cfg.vault), Some(cfg.db))?;
                        tool_graph(&mut idx, &repo, &query, limit, false)?
                    }
                };
                println!("{}", res);
            }
            Commands::Context {
                project,
                task,
                budget,
                handoff,
            } => {
                let mut idx = Index::new(Some(cfg.vault), Some(cfg.db))?;
                let t = task.as_deref().unwrap_or("");
                let h = handoff.as_deref().unwrap_or("");
                let res = tool_context(&mut idx, &project, t, &[], budget, h)?;
                println!("{}", res);
            }
            Commands::Status => status(cfg)?,
            Commands::Lint { vault, staged } => {
                let v = vault.unwrap_or_else(|| cfg.vault.clone());
                let staged = staged.then(|| staged_notes(&v)).transpose()?;
                let findings = lint(&v, staged.as_ref());
                println!("{}", format_report(&findings));
                if findings.iter().any(|f| f.severity == "ERROR") {
                    std::process::exit(1);
                }
            }
            Commands::Snapshot { paths } => match ai_hive::snapshot::snapshot(&cfg.vault, &paths) {
                Ok(msg) => println!("{msg}"),
                Err(e) => {
                    eprintln!("hive snapshot: {e}");
                    std::process::exit(1);
                }
            },
            Commands::Eval {
                golden,
                golden_flag,
                k,
                baseline,
                json,
                multi,
            } => {
                let mut idx = Index::new(Some(cfg.vault), Some(cfg.db))?;
                let golden_p = golden_flag
                    .or(golden)
                    .unwrap_or_else(|| PathBuf::from("eval_golden.json"));
                let report = evaluate(&mut idx, &load_cases(&golden_p)?, k, multi)?;
                let base = baseline.as_deref().map(load_report).transpose()?;
                println!("{}", format_eval(&report, base.as_ref()));
                if let Some(out) = json {
                    let body = serde_json::to_string_pretty(&report)?;
                    fs::write(&out, body)
                        .map_err(|e| format!("failed writing {}: {}", out.display(), e))?;
                }
            }
            Commands::Bench => {
                let mut idx = Index::new(Some(cfg.vault), Some(cfg.db))?;
                let res = run_bench(&mut idx)?;
                println!("{}", res);
            }
            Commands::Replay { days, today } => {
                let today = today
                    .map(|t| chrono::NaiveDate::parse_from_str(&t, "%Y-%m-%d"))
                    .transpose()
                    .map_err(|e| format!("replay: bad --today: {e}"))?;
                println!(
                    "{}",
                    ai_hive::replay::run(&cfg.ledger, &cfg.vault, days, today)?
                );
            }
            Commands::Ledger {
                command,
                tail,
                project,
                coverage,
            } => {
                if coverage && command.is_none() {
                    let entries =
                        ai_hive::ledger::read_ledger(&cfg.ledger, tail, project.as_deref())?;
                    let c = ai_hive::ledger::coverage(&entries);
                    let pct = |n| ai_hive::ledger::Coverage::percent(n, c.total);
                    println!(
                        "ledger coverage: {} events | session_id {:.1}% ({} process-scoped) | agent {:.1}%",
                        c.total,
                        pct(c.with_session),
                        c.fallback_session,
                        pct(c.with_agent)
                    );
                    return Ok(());
                }
                match command {
                    Some(LedgerCommands::Score {
                        session,
                        exit_code,
                        project,
                        repo,
                        via,
                    }) => {
                        let res = ai_hive::scoring::score_session(
                            &cfg.ledger,
                            &cfg.vault,
                            session.as_deref(),
                            exit_code,
                            project.as_deref(),
                            repo.as_deref(),
                            &via,
                        )?;
                        if res.scored {
                            println!(
                                "ledger score: session={} reward={} (exit_code={}) bullets={} skills={} changes={}",
                                res.session_id, res.reward, res.test_exit_code, res.bullets.len(), res.skills.len(), res.changes
                            );
                        } else {
                            println!(
                                "ledger score: session not scored (session={}): {}",
                                res.session_id, res.reason
                            );
                        }
                    }
                    Some(LedgerCommands::ScoreRun {
                        session,
                        project,
                        repo,
                        cmd,
                    }) => {
                        let (code, res) = ai_hive::scoring::score_run(
                            &cfg.ledger,
                            &cfg.vault,
                            session.as_deref(),
                            &cmd,
                            project.as_deref(),
                            repo.as_deref(),
                        )?;
                        // stdout belongs to the command: the summary goes to stderr
                        if res.scored {
                            eprintln!(
                                "ledger score-run: session={} exit_code={} recorded ({} cited bullets credit at Stop)",
                                res.session_id, code, res.bullets.len()
                            );
                        } else {
                            eprintln!(
                                "ledger score-run: exit_code={code}, not scored (session={}): {}",
                                res.session_id, res.reason
                            );
                        }
                        std::process::exit(code);
                    }
                    None => {
                        let entries =
                            ai_hive::ledger::read_ledger(&cfg.ledger, tail, project.as_deref())?;
                        if entries.is_empty() {
                            println!("ledger: no entries in {}", cfg.ledger.display());
                        } else {
                            for e in entries {
                                println!(
                                    "{} [{}] {} project={} hits={} bullets={} ({:.1}ms) - query={:?}",
                                    e.ts, e.agent, e.event, e.project, e.hits.len(), e.injected_bullets.len(), e.duration_ms, e.query
                                );
                            }
                        }
                    }
                }
            }
            Commands::Skill {
                task,
                auto_install,
                scope,
            } => {
                let res = ai_hive::mcp::tool_skill(&task, auto_install, &scope)?;
                println!("{}", res);
            }
            Commands::PreCommit => {
                println!("=== [1/2] Running hive lint ===");
                let findings = lint(&cfg.vault, None);
                println!("{}", format_report(&findings));
                if findings.iter().any(|f| f.severity == "ERROR") {
                    eprintln!("pre-commit: lint failed with errors");
                    std::process::exit(1);
                }
                // RATCHET-02: shipped repo rules block staged files
                let bad =
                    ai_hive::ratchet::staged_violations(&cfg.vault, std::path::Path::new("."))?;
                for (path, line, r) in &bad {
                    println!(
                        "ERROR ratchet-violation {path}:{line}: `{}` is banned by {}",
                        r.pattern, r.id
                    );
                }
                if !bad.is_empty() {
                    std::process::exit(1);
                }

                // the same lookup cargo does: this folder, then its parents
                let cwd = std::env::current_dir()?;
                if !cwd.ancestors().any(|d| d.join("Cargo.toml").is_file()) {
                    println!("pre-commit: lint passed; no Cargo.toml here, so no tests were run");
                    return Ok(());
                }
                println!("=== [2/2] Running Rust test suite ===");
                let status = std::process::Command::new("cargo")
                    .args(["test", "--quiet"])
                    .status();
                // ADR 0011: a real test run in a Rust repo is this session's outcome signal
                if let (Ok(s), true) = (&status, std::path::Path::new("Cargo.toml").is_file()) {
                    match ai_hive::scoring::score_session(
                        &cfg.ledger,
                        &cfg.vault,
                        None,
                        s.code().unwrap_or(1),
                        None,
                        None,
                        "pre-commit",
                    ) {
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
                match status {
                    Ok(s) if s.success() => {
                        println!("All pre-commit checks passed cleanly.");
                    }
                    _ => {
                        eprintln!("pre-commit: cargo test failed");
                        std::process::exit(1);
                    }
                }
            }
            Commands::Mine { min_count, dry_run } => {
                let res = ai_hive::miner::mine_gaps(&cfg.ledger, &cfg.vault, min_count, dry_run)?;
                println!(
                    "mine: {} gaps analyzed, {} clusters, {} proposals generated (dry_run={})",
                    res.total_gaps, res.total_clusters, res.proposals_generated, res.dry_run
                );
                for p in res.proposals {
                    println!(
                        "  proposal: [{}] \"{}\" (count={}) -> {}",
                        p.hash, p.representative, p.count, p.file
                    );
                }
            }
            Commands::Trace { cmd } => {
                if let Some(parent) = cfg.db.parent() {
                    fs::create_dir_all(parent)?;
                }
                let conn = ai_hive::index::open_db(&cfg.db)?.0; // heals a corrupt index
                conn.execute_batch("PRAGMA busy_timeout=10000; PRAGMA journal_mode=WAL;")?;
                let now = chrono::Utc::now().timestamp();
                match cmd {
                    TraceCommands::Add {
                        project,
                        kind,
                        target,
                        summary,
                    } => {
                        let kind = kind.to_ascii_uppercase();
                        let id = ai_hive::trace::add(
                            &conn,
                            &project,
                            &kind,
                            &target,
                            &summary,
                            &ai_hive::ledger::resolve_agent(None),
                            &ai_hive::ledger::resolve_session(None),
                            now,
                        )?;
                        ai_hive::trace::keep(&cfg.ledger, &project, &kind, &target, &summary);
                        println!("trace: {kind} #{id} on {target} ({project})");
                        // GOV-04: >= 2 sessions on a DEAD_END / RECENT_FIX drafts an inbox ADD proposal
                        for p in ai_hive::trace::propose(&cfg.vault, &conn, &project, now)? {
                            println!("  proposal written to: {}", p.display());
                        }
                    }
                    TraceCommands::List { project } => {
                        let rows = ai_hive::trace::visible_traces(
                            &ai_hive::governance::load_rules(&cfg.vault)?,
                            ai_hive::trace::active(&conn, &project, now)?,
                        );
                        if rows.is_empty() {
                            println!("trace: no active traces for {}", project);
                        }
                        for (t, w) in rows {
                            let age_h = (now - t.created_at).max(0) / 3600;
                            println!(
                                "{:<10} {:.2}  {}  {} ({}, {}h ago)",
                                t.kind, w, t.target, t.summary, t.agent, age_h
                            );
                        }
                    }
                }
            }
            Commands::Audit { target } => {
                if let Some(parent) = cfg.db.parent() {
                    fs::create_dir_all(parent)?;
                }
                let conn = ai_hive::index::open_db(&cfg.db)?.0; // heals a corrupt index
                let lines = ai_hive::governance::audit(
                    &cfg.vault,
                    &conn,
                    &cfg.ledger,
                    &target,
                    chrono::Utc::now().timestamp(),
                )?;
                println!("{}", lines.join("\n"));
            }
            Commands::Quarantine {
                session,
                agent,
                since,
                reason,
                release,
                list,
            } => {
                use ai_hive::governance as gov;
                if list {
                    let rules = gov::load_rules(&cfg.vault)?;
                    if rules.is_empty() {
                        println!("quarantine: no active rules");
                    }
                    for r in rules {
                        let star = |s: &str| {
                            if s.is_empty() {
                                "*".to_string()
                            } else {
                                s.to_string()
                            }
                        };
                        println!(
                            "{} session={} agent={} since={} {}",
                            r.id,
                            star(&r.session),
                            star(&r.agent),
                            r.since,
                            r.reason
                        );
                    }
                } else if let Some(id) = release {
                    if gov::release(&cfg.vault, &id)? > 0 {
                        println!("quarantine: released {id}");
                    } else {
                        println!("quarantine: no rule {id}");
                    }
                } else {
                    if let Some(parent) = cfg.db.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    let conn = ai_hive::index::open_db(&cfg.db)?.0; // heals a corrupt index
                    let (rule, counts) = gov::quarantine(
                        &cfg.vault,
                        &conn,
                        &session,
                        &agent,
                        &since,
                        &reason,
                        chrono::Utc::now().timestamp(),
                    )?;
                    let parts: Vec<String> = gov::KINDS
                        .iter()
                        .map(|k| format!("{k}={}", counts[k]))
                        .collect();
                    println!("quarantine: {} {}", rule.id, parts.join(" "));
                }
            }
            Commands::Codex {
                cmd:
                    CodexCommands::Write {
                        project,
                        record_file,
                    },
            } => {
                let rec = ai_hive::codex::parse(&read_input(&record_file, "codex write")?)?;
                let (path, proposals) = ai_hive::codex::write_record(
                    &cfg.vault,
                    &cfg.db,
                    &project,
                    &rec,
                    &ai_hive::ledger::resolve_agent(None),
                    &ai_hive::ledger::resolve_session(None),
                    &chrono::Local::now().format("%Y-%m-%d").to_string(),
                    chrono::Utc::now().timestamp(),
                )?;
                println!(
                    "codex: wrote {} ({} dead-end traces)",
                    path.display(),
                    rec.dead_ends.len()
                );
                for p in proposals {
                    println!("  proposal written to: {}", p.display());
                }
            }
            Commands::Verify {
                scope,
                bullet_id,
                artifact,
            } => {
                let scope = ai_hive::common::validate_slug(&scope)?;
                let data = fs::read(&artifact)
                    .map_err(|e| format!("verify: cannot read artifact: {e}"))?;
                if data.iter().all(|b| b.is_ascii_whitespace()) {
                    return Err("verify: artifact is empty".into());
                }
                let sha = ai_hive::common::sha256(&data);
                let rec = ai_hive::ace::verify_with_lock(&cfg.vault, &scope, &bullet_id, &sha)?;
                let kind = &rec.evidence.last().ok_or("verify: missing evidence")?.kind;
                let note = if kind == "verify" {
                    ""
                } else {
                    " (a verify needs a different agent and session than the lesson's author)"
                };
                println!(
                    "verify: {bullet_id} counted as {kind}{note}; artifact sha256 {}; state {}, score {}",
                    &sha[..12],
                    rec.state,
                    ai_hive::quorum::score(&rec)
                );
            }
            Commands::Ratchet { cmd, scope } => match cmd {
                Some(RatchetCommands::Accept {
                    rule_id,
                    target,
                    glob,
                }) => {
                    let r = ai_hive::ratchet::accept(
                        &cfg.vault,
                        &rule_id,
                        target.as_deref(),
                        glob.as_deref(),
                    )?;
                    println!(
                        "ratchet: shipped {}: {} files matching {} must not contain `{}`; bullet {} is no longer injected",
                        r.id, r.target, r.glob, r.pattern, r.bullet
                    );
                }
                Some(RatchetCommands::List) => {
                    let rules = ai_hive::ratchet::load_rules(&cfg.vault)?;
                    if rules.is_empty() {
                        println!("ratchet: no shipped rules");
                    }
                    for r in rules {
                        println!("{}  {}  {}  `{}`", r.id, r.target, r.glob, r.pattern);
                    }
                }
                Some(RatchetCommands::Release { scope }) => {
                    let written = ai_hive::ratchet::propose_release(
                        &cfg.vault,
                        &ai_hive::ratchet::scopes(&cfg.vault, scope)?,
                        &ai_hive::ledger::read_ledger(&cfg.ledger, None, None)?,
                        &ai_hive::ledger::resolve_agent(None),
                        &ai_hive::ledger::resolve_session(None),
                        &chrono::Local::now().format("%Y-%m-%d").to_string(),
                    )?;
                    if written.is_empty() {
                        println!(
                            "ratchet: no release candidates (canonical, never helpful, injected in >= {} sessions)",
                            ai_hive::ratchet::RELEASE_SESSIONS
                        );
                    }
                    for p in written {
                        println!("ratchet: proposal written to {}", p.display());
                    }
                }
                None => {
                    let scopes = ai_hive::ratchet::scopes(&cfg.vault, scope)?;
                    let written = ai_hive::ratchet::propose(
                        &cfg.vault,
                        &scopes,
                        &ai_hive::ledger::resolve_agent(None),
                        &ai_hive::ledger::resolve_session(None),
                        &chrono::Local::now().format("%Y-%m-%d").to_string(),
                    )?;
                    if written.is_empty() {
                        println!("ratchet: no new candidates (canonical lessons that ban a `backticked` token)");
                    }
                    for p in written {
                        println!("ratchet: proposal written to {}", p.display());
                    }
                }
            },
            Commands::Handoff {
                cmd:
                    CodexCommands::Write {
                        project,
                        record_file,
                    },
            } => {
                let rec =
                    ai_hive::codex::parse_handoff(&read_input(&record_file, "handoff write")?)?;
                let (path, proposals) = ai_hive::codex::write_record(
                    &cfg.vault,
                    &cfg.db,
                    &project,
                    &rec,
                    &ai_hive::ledger::resolve_agent(None),
                    &ai_hive::ledger::resolve_session(None),
                    &chrono::Local::now().format("%Y-%m-%d").to_string(),
                    chrono::Utc::now().timestamp(),
                )?;
                let slug = ai_hive::common::validate_slug(&project)?;
                let role = rec.role.clone().unwrap_or_default();
                let budget = ai_hive::codex::role_budget(&role).unwrap_or(0);
                let core = ai_hive::codex::core_tokens(&rec);
                if core > budget {
                    eprintln!("handoff: core is ~{core} tokens, over the {role} budget {budget}; the rest is dropped on read");
                }
                let id = path.file_stem().unwrap_or_default().to_string_lossy();
                println!(
                    "handoff: wrote codices/{slug}/{id}.md id={id} role={role} core_tokens={core}/{budget} ({} dead-end traces); receiver: hive_context(project=\"{slug}\", handoff=\"{id}\")",
                    rec.dead_ends.len()
                );
                for p in proposals {
                    println!("  proposal written to: {}", p.display());
                }
            }
            Commands::Ace { cmd } => {
                let vault = cfg.vault.clone();
                match cmd {
                    AceCommands::Apply { scope, ops_file } => {
                        let json_str = if let Some(path) = ops_file {
                            read_input(&path, "ace apply")?
                        } else {
                            let mut buf = String::new();
                            io::stdin().read_to_string(&mut buf)?;
                            buf
                        };
                        let ops: DeltaOps = ai_hive::ace::parse_delta(&json_str)?;
                        let changed =
                            ai_hive::ace::apply_recorded(&vault, &cfg.ledger, &scope, &ops)?;
                        println!("ace: applied {} changes to {}", changed, scope);
                    }
                    AceCommands::Show { scope, task } => {
                        let mut scopes = vec!["global".to_string()];
                        if scope != "global" {
                            scopes.push(scope);
                        }
                        let rows = ai_hive::ace::select(
                            &vault,
                            &cfg.ledger,
                            &scopes,
                            task.as_deref().unwrap_or(""),
                            ai_hive::ace::INJECT_LIMIT,
                        );
                        for e in ai_hive::ace::left_out(&vault, &scopes) {
                            println!("(lessons missing here: {e})");
                        }
                        if rows.is_empty() {
                            println!("(empty playbook)");
                        } else {
                            println!("{}", ai_hive::ace::format_rows(&rows));
                        }
                    }
                    AceCommands::Approve { scope, yes } => {
                        let found = ai_hive::ace::approve_with_lock(&vault, &scope, yes)?;
                        let n = found.len();
                        if yes && n > 0 {
                            // the one way to a proven lesson without evidence, so `hive audit` shows who took it
                            let slug = ai_hive::common::slugify(&scope);
                            let refs: Vec<String> = found
                                .iter()
                                .map(|b| ai_hive::ledger::scoped_ref(&slug, &b.id))
                                .collect();
                            ai_hive::ledger::record(
                                &cfg.ledger,
                                "approve",
                                &slug,
                                "",
                                &[],
                                &refs,
                                0.0,
                                None,
                                None,
                            );
                        }
                        for b in &found {
                            println!("- [{}] +{}/-{} {}", b.id, b.helpful, b.harmful, b.content);
                        }
                        match (n, yes) {
                            (0, _) => println!("ace: every lesson of {scope} has a state record"),
                            (_, true) => println!("ace: recorded {n} lessons of {scope} as canonical"),
                            _ => println!(
                                "ace: these {n} lessons of {scope} have no state record, so agents see them as \
                                 UNVERIFIED. If playbook.meta.jsonl was lost, restore it instead. To accept all of \
                                 them as proven: hive ace approve {scope} --yes"
                            ),
                        }
                    }
                    AceCommands::HookStart { scope } => {
                        // a hook never fails the session: errors are reported, exit stays 0
                        let input = hook_input();
                        if let Some(out) = ai_hive::hooks::start(&cfg, &input, scope.as_deref()) {
                            println!("{out}");
                        }
                    }
                    AceCommands::HookStop { scope } => {
                        let input = hook_input();
                        if let Some(out) = ai_hive::hooks::stop(&cfg, &input, scope.as_deref()) {
                            println!("{out}");
                        }
                    }
                }
            }
        }
    }
    Ok(())
}
