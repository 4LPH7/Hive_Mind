//! Commands of the learning loop: the ledger and its scores, playbooks, traces, codices, quarantine and lint rules.

use super::Done;
use crate::subcommands::*;
use ai_hive::common::{validate_slug, HiveConfig};
use ai_hive::ledger::{resolve_agent, resolve_session};
use std::fs;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::exit;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Read a user-supplied input file (delta, codex or handoff record) and name it on failure,
/// so a missing file is not reported as a bare `Os { code: 2, kind: NotFound }`.
fn read_input(path: &Path, command: &str) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| {
        format!(
            "{command}: cannot read {}: {e} (create the file first, in an earlier step)",
            path.display()
        )
    })
}

fn print_proposals(files: &[PathBuf]) {
    for p in files {
        println!("  proposal written to: {}", p.display());
    }
}

pub fn ledger(cfg: HiveConfig, a: LedgerArgs) -> Done {
    match a.command {
        Some(LedgerCommands::Score(args)) => return ledger_score(cfg, args),
        Some(LedgerCommands::ScoreRun(args)) => return ledger_score_run(cfg, args),
        None => {}
    }
    let entries = ai_hive::ledger::read_ledger(&cfg.ledger, a.tail, a.project.as_deref())?;
    if a.coverage {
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
    if entries.is_empty() {
        println!("ledger: no entries in {}", cfg.ledger.display());
    }
    for e in entries {
        println!(
            "{} [{}] {} project={} hits={} bullets={} ({:.1}ms) - query={:?}",
            e.ts,
            e.agent,
            e.event,
            e.project,
            e.hits.len(),
            e.injected_bullets.len(),
            e.duration_ms,
            e.query
        );
    }
    Ok(())
}

fn ledger_score(cfg: HiveConfig, a: ScoreArgs) -> Done {
    let res = ai_hive::scoring::score_session(
        &cfg.ledger,
        &cfg.vault,
        a.session.as_deref(),
        a.exit_code,
        a.project.as_deref(),
        a.repo.as_deref(),
        &a.via,
    )?;
    if res.scored {
        println!(
            "ledger score: session={} reward={} (exit_code={}) bullets={} changes={}",
            res.session_id,
            res.reward,
            res.test_exit_code,
            res.bullets.len(),
            res.changes
        );
    } else {
        println!(
            "ledger score: session not scored (session={}): {}",
            res.session_id, res.reason
        );
    }
    Ok(())
}

fn ledger_score_run(cfg: HiveConfig, a: ScoreRunArgs) -> Done {
    let (code, res) = ai_hive::scoring::score_run(
        &cfg.ledger,
        &cfg.vault,
        a.session.as_deref(),
        &a.cmd,
        a.project.as_deref(),
        a.repo.as_deref(),
    )?;
    // stdout belongs to the command: the summary goes to stderr
    if res.scored {
        eprintln!(
            "ledger score-run: session={} exit_code={} recorded ({} cited bullets credit at Stop)",
            res.session_id,
            code,
            res.bullets.len()
        );
    } else {
        eprintln!(
            "ledger score-run: exit_code={code}, not scored (session={}): {}",
            res.session_id, res.reason
        );
    }
    exit(code);
}

pub fn mine(cfg: HiveConfig, a: MineArgs) -> Done {
    let res = ai_hive::miner::mine_gaps(&cfg.ledger, &cfg.vault, a.min_count, a.dry_run)?;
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
    Ok(())
}

pub fn ace(cfg: HiveConfig, cmd: AceCommands) -> Done {
    match cmd {
        AceCommands::Apply { scope, ops_file } => {
            let delta = match ops_file {
                Some(path) => read_input(&path, "ace apply")?,
                None => std::io::read_to_string(std::io::stdin())?,
            };
            let ops = ai_hive::ace::parse_delta(&delta)?;
            let changed = ai_hive::ace::apply_recorded(&cfg.vault, &cfg.ledger, &scope, &ops)?;
            println!("ace: applied {changed} changes to {scope}");
        }
        AceCommands::Show { scope, task } => ace_show(&cfg, scope, &task.unwrap_or_default()),
        AceCommands::Approve { scope, yes } => ace_approve(&cfg, &scope, yes)?,
        // a hook never fails the session: errors are reported, exit stays 0
        AceCommands::HookStart { scope } => {
            if let Some(out) = ai_hive::hooks::start(&cfg, &hook_input(), scope.as_deref()) {
                println!("{out}");
            }
        }
        AceCommands::HookTool => {
            if let Err(e) = ai_hive::hooks::tool(&cfg, &hook_input()) {
                eprintln!("ace: tool call not noted: {e}");
            }
        }
        AceCommands::HookStop { scope } => {
            if let Some(out) = ai_hive::hooks::stop(&cfg, &hook_input(), scope.as_deref()) {
                println!("{out}");
            }
        }
    }
    Ok(())
}

/// The hook JSON a client pipes to a hook; nothing when stdin is a terminal (a manual run).
pub fn hook_input() -> ai_hive::hooks::HookInput {
    let mut buf = String::new();
    if !std::io::stdin().is_terminal() {
        let _ = std::io::stdin().read_to_string(&mut buf);
    }
    ai_hive::hooks::HookInput::parse(&buf)
}

fn ace_show(cfg: &HiveConfig, scope: String, task: &str) {
    let mut scopes = vec!["global".to_string()];
    if scope != "global" {
        scopes.push(scope);
    }
    let limit = ai_hive::ace::INJECT_LIMIT;
    let rows = ai_hive::ace::select(&cfg.vault, &cfg.ledger, &scopes, task, limit);
    for e in ai_hive::ace::left_out(&cfg.vault, &scopes) {
        println!("(lessons missing here: {e})");
    }
    if rows.is_empty() {
        println!("(empty playbook)");
    } else {
        println!("{}", ai_hive::ace::format_rows(&rows));
    }
}

fn ace_approve(cfg: &HiveConfig, scope: &str, yes: bool) -> Result<(), String> {
    let found = ai_hive::ace::approve_with_lock(&cfg.vault, scope, yes)?;
    let n = found.len();
    if yes && n > 0 {
        // the one way to a proven lesson without evidence, so `hive audit` shows who took it
        let slug = ai_hive::common::slugify(scope);
        let refs = found
            .iter()
            .map(|b| ai_hive::ledger::scoped_ref(&slug, &b.id));
        let refs: Vec<String> = refs.collect();
        let ledger = &cfg.ledger;
        ai_hive::ledger::record(ledger, "approve", &slug, "", &[], &refs, 0.0, None, None);
    }
    for b in &found {
        println!("- [{}] +{}/-{} {}", b.id, b.helpful, b.harmful, b.content);
    }
    match (n, yes) {
        (0, _) => println!("ace: every lesson of {scope} has a state record"),
        (_, true) => println!("ace: recorded {n} lessons of {scope} as canonical"),
        _ => println!(
            "ace: these {n} lessons of {scope} have no state record, so agents see them as UNVERIFIED. If \
             playbook.meta.jsonl was lost, restore it instead. To accept all of them as proven: hive ace approve \
             {scope} --yes"
        ),
    }
    Ok(())
}

pub fn trace(cfg: HiveConfig, cmd: TraceCommands) -> Done {
    let conn = ai_hive::index::open_db(&cfg.db)?.0; // heals a corrupt index
    let now = now();
    match cmd {
        TraceCommands::Add {
            project,
            kind,
            target,
            summary,
        } => {
            let kind = kind.to_ascii_uppercase();
            let (agent, session) = (resolve_agent(None), resolve_session(None));
            let id = ai_hive::trace::add(
                &conn, &project, &kind, &target, &summary, &agent, &session, now,
            )?;
            ai_hive::trace::keep(&cfg.ledger, &project, &kind, &target, &summary);
            println!("trace: {kind} #{id} on {target} ({project})");
            // GOV-04: >= 2 sessions on a DEAD_END / RECENT_FIX drafts an inbox ADD proposal
            print_proposals(&ai_hive::trace::propose(&cfg.vault, &conn, &project, now)?);
        }
        TraceCommands::List { project } => {
            let rules = ai_hive::governance::load_rules(&cfg.vault)?;
            let active = ai_hive::trace::active(&conn, &project, now)?;
            let rows = ai_hive::trace::visible_traces(&rules, active);
            if rows.is_empty() {
                println!("trace: no active traces for {project}");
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
    Ok(())
}

pub fn audit(cfg: HiveConfig, target: &str) -> Done {
    let conn = ai_hive::index::open_db(&cfg.db)?.0; // heals a corrupt index
    let lines = ai_hive::governance::audit(&cfg.vault, &conn, &cfg.ledger, target, now())?;
    println!("{}", lines.join("\n"));
    Ok(())
}

pub fn quarantine(cfg: HiveConfig, a: QuarantineArgs) -> Done {
    use ai_hive::governance as gov;
    if a.list {
        let rules = gov::load_rules(&cfg.vault)?;
        if rules.is_empty() {
            println!("quarantine: no active rules");
        }
        for r in rules {
            let star = |s: String| if s.is_empty() { "*".to_string() } else { s };
            let (session, agent) = (star(r.session), star(r.agent));
            println!(
                "{} session={session} agent={agent} since={} {}",
                r.id, r.since, r.reason
            );
        }
    } else if let Some(id) = a.release {
        if gov::release(&cfg.vault, &id)? > 0 {
            println!("quarantine: released {id}");
        } else {
            println!("quarantine: no rule {id}");
        }
    } else {
        let conn = ai_hive::index::open_db(&cfg.db)?.0; // heals a corrupt index
        let (rule, counts) = gov::quarantine(
            &cfg.vault,
            &conn,
            &a.session,
            &a.agent,
            &a.since,
            &a.reason,
            now(),
        )?;
        let parts = gov::KINDS.iter().map(|k| format!("{k}={}", counts[k]));
        let parts: Vec<String> = parts.collect();
        println!("quarantine: {} {}", rule.id, parts.join(" "));
    }
    Ok(())
}

/// Store a codex or handoff record as this session's, now. Returns the note and the proposals it led to.
fn write_record(
    cfg: &HiveConfig,
    project: &str,
    rec: &ai_hive::codex::Record,
) -> Result<(PathBuf, Vec<PathBuf>), String> {
    let (agent, session) = (resolve_agent(None), resolve_session(None));
    let (vault, db) = (&cfg.vault, &cfg.db);
    ai_hive::codex::write_record(vault, db, project, rec, &agent, &session, &today(), now())
}

pub fn codex(cfg: HiveConfig, cmd: CodexCommands) -> Done {
    let CodexCommands::Write {
        project,
        record_file,
    } = cmd;
    let rec = ai_hive::codex::parse(&read_input(&record_file, "codex write")?)?;
    let (path, proposals) = write_record(&cfg, &project, &rec)?;
    println!(
        "codex: wrote {} ({} dead-end traces)",
        path.display(),
        rec.dead_ends.len()
    );
    print_proposals(&proposals);
    Ok(())
}

pub fn handoff(cfg: HiveConfig, cmd: CodexCommands) -> Done {
    let CodexCommands::Write {
        project,
        record_file,
    } = cmd;
    let rec = ai_hive::codex::parse_handoff(&read_input(&record_file, "handoff write")?)?;
    let (path, proposals) = write_record(&cfg, &project, &rec)?;
    let slug = validate_slug(&project)?;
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
    print_proposals(&proposals);
    Ok(())
}

pub fn verify(cfg: HiveConfig, a: VerifyArgs) -> Done {
    let scope = validate_slug(&a.scope)?;
    let data = fs::read(&a.artifact).map_err(|e| format!("verify: cannot read artifact: {e}"))?;
    if data.iter().all(|b| b.is_ascii_whitespace()) {
        return Err("verify: artifact is empty".into());
    }
    let sha = ai_hive::common::sha256(&data);
    let rec = ai_hive::ace::verify_with_lock(&cfg.vault, &scope, &a.bullet_id, &sha)?;
    let kind = &rec.evidence.last().ok_or("verify: missing evidence")?.kind;
    let note = if kind == "verify" {
        ""
    } else {
        " (a verify needs a different agent and session than the lesson's author)"
    };
    println!(
        "verify: {} counted as {kind}{note}; artifact sha256 {}; state {}, score {}",
        a.bullet_id,
        &sha[..12],
        rec.state,
        ai_hive::quorum::score(&rec)
    );
    Ok(())
}

pub fn ratchet(cfg: HiveConfig, a: RatchetArgs) -> Done {
    use ai_hive::ratchet as rules;
    let vault = &cfg.vault;
    let (agent, session, day) = (resolve_agent(None), resolve_session(None), today());
    match a.cmd {
        Some(RatchetCommands::Accept {
            rule_id,
            target,
            glob,
        }) => {
            let r = rules::accept(vault, &rule_id, target.as_deref(), glob.as_deref())?;
            println!(
                "ratchet: shipped {}: {} files matching {} must not contain `{}`; bullet {} is no longer injected",
                r.id, r.target, r.glob, r.pattern, r.bullet
            );
        }
        Some(RatchetCommands::List) => {
            let shipped = rules::load_rules(vault)?;
            if shipped.is_empty() {
                println!("ratchet: no shipped rules");
            }
            for r in shipped {
                println!("{}  {}  {}  `{}`", r.id, r.target, r.glob, r.pattern);
            }
        }
        Some(RatchetCommands::Release { scope }) => {
            let scopes = rules::scopes(vault, scope)?;
            let entries = ai_hive::ledger::read_ledger(&cfg.ledger, None, None)?;
            let files = rules::propose_release(vault, &scopes, &entries, &agent, &session, &day)?;
            let least = rules::RELEASE_SESSIONS;
            let none = format!(
                "no release candidates (canonical, never helpful, injected in >= {least} sessions)"
            );
            print_drafts(&files, &none);
        }
        None => {
            let scopes = rules::scopes(vault, a.scope)?;
            let files = rules::propose(vault, &scopes, &agent, &session, &day)?;
            print_drafts(
                &files,
                "no new candidates (canonical lessons that ban a `backticked` token)",
            );
        }
    }
    Ok(())
}

/// The rules `hive ratchet` drafted, or why there are none.
fn print_drafts(files: &[PathBuf], none: &str) {
    if files.is_empty() {
        println!("ratchet: {none}");
    }
    for p in files {
        println!("ratchet: proposal written to {}", p.display());
    }
}
