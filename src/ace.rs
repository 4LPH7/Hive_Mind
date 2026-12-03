use crate::common::validate_slug;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const SECTIONS: &[(&str, &str)] = &[
    ("strategies", "str"),
    ("pitfalls", "pit"),
    ("commands", "cmd"),
    ("conventions", "con"),
];

pub const MAX_BULLET_CHARS: usize = 300;
pub const MAX_ADDS_PER_APPLY: usize = 5;
pub const MAX_BULLETS: usize = 80;
pub const DUP_JACCARD: f64 = 0.75;
pub const PRUNE_MARGIN: i64 = 3;
pub const INJECT_LIMIT: usize = 12;

pub fn get_hostname() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "localhost".to_string())
}

#[cfg(windows)]
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(
            dwDesiredAccess: u32,
            bInheritHandle: i32,
            dwProcessId: u32,
        ) -> *mut std::ffi::c_void;
        fn CloseHandle(hObject: *mut std::ffi::c_void) -> i32;
    }
    unsafe {
        let handle = OpenProcess(0x1000 | 0x00100000, 0, pid);
        if handle.is_null() {
            return false;
        }
        CloseHandle(handle);
        true
    }
}

#[cfg(unix)]
pub fn is_pid_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    unsafe { kill(pid as i32, 0) == 0 }
}

#[derive(Debug)]
pub struct PlaybookLock {
    pub lock_path: PathBuf,
    pub acquired: bool,
}

impl PlaybookLock {
    pub fn acquire(path: &Path, timeout: std::time::Duration) -> Result<Self, String> {
        let lock_path = path.with_extension("lock");
        let start = std::time::Instant::now();
        let pid = std::process::id();
        let hostname = get_hostname();
        let nonce = format!(
            "{:x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
                % 0xffff_ffff
        );
        let now_iso = chrono::Utc::now().to_rfc3339();
        let payload = format!("{}:{}:{}:{}\n", pid, hostname, now_iso, nonce);

        loop {
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&lock_path)
            {
                Ok(mut file) => {
                    if let Err(err) = file.write_all(payload.as_bytes()) {
                        let _ = fs::remove_file(&lock_path);
                        return Err(format!("failed to write lock payload: {}", err));
                    }
                    return Ok(Self {
                        lock_path,
                        acquired: true,
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    // Lock exists, will check age / staleness
                }
                Err(_) => {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                    continue;
                }
            }

            let elapsed = start.elapsed();
            if elapsed > timeout {
                if let Ok(content) = fs::read_to_string(&lock_path) {
                    let parts: Vec<&str> = content.trim().split(':').collect();
                    let lock_host = parts.get(1).copied().unwrap_or("");
                    if !lock_host.is_empty() && lock_host != hostname {
                        return Err(format!("playbook locked by foreign host {}", lock_host));
                    }
                }
                return Err(format!(
                    "could not acquire playbook lock after {:?}: held by {}",
                    timeout,
                    lock_path.display()
                ));
            }

            if elapsed > std::time::Duration::from_millis(500) {
                if let Ok(content) = fs::read_to_string(&lock_path) {
                    let parts: Vec<&str> = content.trim().split(':').collect();
                    let lock_pid = parts
                        .first()
                        .and_then(|p| p.parse::<u32>().ok())
                        .unwrap_or(0);
                    let lock_host = parts.get(1).copied().unwrap_or("");
                    let is_stale = lock_host == hostname && lock_pid > 0 && !is_pid_alive(lock_pid);

                    let age = match lock_path.metadata().and_then(|m| m.modified()) {
                        Ok(m) => std::time::SystemTime::now()
                            .duration_since(m)
                            .unwrap_or(std::time::Duration::ZERO),
                        Err(_) => std::time::Duration::ZERO,
                    };

                    if is_stale || age > timeout {
                        if lock_host != hostname && !is_stale {
                            return Err(format!(
                                "playbook locked by foreign host {} (age {:.1?})",
                                lock_host, age
                            ));
                        }
                        let _ = fs::remove_file(&lock_path);
                        continue;
                    }
                }
            }

            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}

impl Drop for PlaybookLock {
    fn drop(&mut self) {
        if self.acquired {
            let _ = fs::remove_file(&self.lock_path);
        }
    }
}

pub use crate::secrets::{is_secret, scrub_secrets};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Bullet {
    pub id: String,
    #[serde(default)]
    pub seen: i64,
    #[serde(default)]
    pub updated: Option<String>,
    #[serde(default)]
    pub explicit_updated: Option<String>,
    pub helpful: i64,
    pub harmful: i64,
    pub content: String,
}

pub fn bullet_decay(b: &Bullet, today: chrono::NaiveDate) -> i64 {
    if b.helpful > 0 || b.seen < 10 {
        return 0;
    }
    if let Some(up_str) = &b.updated {
        if let Ok(b_date) = chrono::NaiveDate::parse_from_str(up_str, "%Y-%m-%d") {
            let days = (today - b_date).num_days();
            if days > 30 {
                return std::cmp::max(3, (days - 30) / 10 + 1);
            }
        }
    }
    0
}

pub fn tokenize_words(text: &str) -> HashSet<String> {
    crate::tokens::alnum_words(text, 2).into_iter().collect()
}

pub fn jaccard_similarity(a: &str, b: &str) -> f64 {
    let set_a = tokenize_words(a);
    let set_b = tokenize_words(b);
    if set_a.is_empty() || set_b.is_empty() {
        return 0.0;
    }
    let intersection = set_a.intersection(&set_b).count();
    let union = set_a.union(&set_b).count();
    (intersection as f64) / (union as f64)
}

pub fn scope_path(vault: &Path, scope: &str) -> Result<PathBuf, String> {
    let s = validate_slug(scope)?;
    if s == "global" {
        Ok(vault.join("_meta").join("playbook.md"))
    } else {
        Ok(vault.join("projects").join(&s).join("playbook.md"))
    }
}

pub fn parse(text: &str) -> HashMap<String, Vec<Bullet>> {
    let mut sections: HashMap<String, Vec<Bullet>> = HashMap::new();
    for &(name, _) in SECTIONS {
        sections.insert(name.to_string(), Vec::new());
    }

    // compiled once per process: SessionStart parses every playbook on its 5 ms budget
    static RE_LINE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(
            r"^- \[([a-z]{3}-[0-9]{5})\] (?:seen=([0-9]+)(?-u:\s)+)?(?:updated=([0-9]{4}-[0-9]{2}-[0-9]{2})(?-u:\s)+)?helpful=([0-9]+)(?-u:\s)+harmful=([0-9]+)(?-u:\s)+::(?-u:\s)+(.+)$",
        )
        .unwrap()
    });
    static RE_HEADING: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"^##(?-u:\s)+((?-u:\w)+)").unwrap());
    static RE_UP: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"^updated:(?-u:\s)*([0-9]{4}-[0-9]{2}-[0-9]{2})").unwrap()
    });
    let (re_line, re_heading, re_up) = (&*RE_LINE, &*RE_HEADING, &*RE_UP);

    let mut default_updated: Option<String> = None;
    for line in text.lines() {
        if let Some(cap) = re_up.captures(line.trim()) {
            default_updated = Some(cap[1].to_string());
            break;
        }
    }

    let mut current_section: Option<String> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(cap) = re_heading.captures(trimmed) {
            let name = cap[1].to_lowercase();
            if SECTIONS.iter().any(|&(s, _)| s == name) {
                current_section = Some(name);
            } else {
                current_section = None;
            }
            continue;
        }

        if let Some(ref sec) = current_section {
            if let Some(cap) = re_line.captures(trimmed) {
                let id = cap[1].to_string();
                let helpful = cap[4].parse::<i64>().unwrap_or(0);
                let harmful = cap[5].parse::<i64>().unwrap_or(0);
                let seen = cap
                    .get(2)
                    .and_then(|m| m.as_str().parse::<i64>().ok())
                    .unwrap_or(helpful + harmful);
                let explicit_updated = cap.get(3).map(|m| m.as_str().to_string());
                let updated = explicit_updated.clone().or_else(|| default_updated.clone());
                let content = cap[6].trim().to_string();
                sections.get_mut(sec).unwrap().push(Bullet {
                    id,
                    seen,
                    updated,
                    explicit_updated,
                    helpful,
                    harmful,
                    content,
                });
            }
        }
    }

    sections
}

pub fn render(scope: &str, sections: &HashMap<String, Vec<Bullet>>, today: &str) -> String {
    let proj = if scope == "global" { "all" } else { scope };
    let head = format!(
        "---\ntype: note\nproject: {}\nagent: claude\nstatus: active\nupdated: {}\n---\n# Playbook: {}\n\n\
        > ACE playbook. Changed only by `hive ace apply` (skill `hive-ace`).\n\
        > Do not hand-edit: delta merges keep counters and prevent context collapse.\n",
        proj, today, scope
    );

    let mut body = Vec::new();
    for &(name, _) in SECTIONS {
        body.push(format!("\n## {}\n", name));
        if let Some(bullets) = sections.get(name) {
            for b in bullets {
                if let Some(ref up) = b.explicit_updated {
                    body.push(format!(
                        "- [{}] seen={} updated={} helpful={} harmful={} :: {}",
                        b.id,
                        if b.seen > 0 {
                            b.seen
                        } else {
                            b.helpful + b.harmful
                        },
                        up,
                        b.helpful,
                        b.harmful,
                        b.content
                    ));
                } else {
                    body.push(format!(
                        "- [{}] seen={} helpful={} harmful={} :: {}",
                        b.id,
                        if b.seen > 0 {
                            b.seen
                        } else {
                            b.helpful + b.harmful
                        },
                        b.helpful,
                        b.harmful,
                        b.content
                    ));
                }
            }
        }
    }

    format!("{}{}\n", head, body.join("\n"))
}

pub fn load(vault: &Path, scope: &str) -> Result<HashMap<String, Vec<Bullet>>, String> {
    let path = scope_path(vault, scope)?;
    if path.is_file() {
        let content = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        Ok(parse(&content))
    } else {
        let mut sections = HashMap::new();
        for &(name, _) in SECTIONS {
            sections.insert(name.to_string(), Vec::new());
        }
        Ok(sections)
    }
}

pub fn save(
    vault: &Path,
    scope: &str,
    sections: &HashMap<String, Vec<Bullet>>,
    today: Option<&str>,
) -> Result<(), String> {
    let path = scope_path(vault, scope)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let today_str = today
        .map(|t| t.to_string())
        .unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string());
    let rendered = render(scope, sections, &today_str);

    let tmp = path.with_extension("tmp");
    fs::write(&tmp, rendered).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
pub struct AddOp {
    pub section: String,
    pub content: String,
    /// RATCHET-01: commit sha or session id the lesson came from
    #[serde(default)]
    pub failure_ref: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct TagOp {
    pub id: String,
    pub helpful: Option<i64>,
    pub harmful: Option<i64>,
    /// QUOR-02: the session this tag speaks for (`ledger score` credits the scored session). Trusted-only:
    /// never read from a delta, so an agent-written delta cannot forge sessions or test evidence.
    #[serde(skip_deserializing)]
    pub session: Option<String>,
    /// QUOR-02: evidence hint, `test_pass` from a passing scored session. Trusted-only, like `session`.
    #[serde(skip_deserializing)]
    pub evidence: Option<String>,
    /// Compensating tag: subtract helpful/harmful (never below 0) to undo an earlier credit that a later
    /// outcome at the same (session, HEAD) replaced. Trusted-only: a delta can never decrement.
    #[serde(skip_deserializing)]
    pub undo: bool,
    /// When the evidence happened (unix seconds), from the ledger row behind a credit. Trusted-only.
    #[serde(skip_deserializing)]
    pub ts: Option<i64>,
    /// HEAD the credit was earned at (the outcome's repo_sha): keys the `test_pass` evidence it writes or
    /// drops. Trusted-only.
    #[serde(skip_deserializing)]
    pub head: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeltaOps {
    pub add: Option<Vec<AddOp>>,
    pub tag: Option<Vec<TagOp>>,
    pub remove: Option<Vec<String>>,
}

/// Parse a delta in either format: native `{add, tag, remove}` or the `hive-ace` skill / Python format
/// `{operations: [{type: ADD|TAG, ...}], bullet_tags: [{id, tag}]}`. A JSON object with none of these keys
/// is an error, so a format mismatch can never again apply "0 changes" silently.
pub fn parse_delta(json_str: &str) -> Result<DeltaOps, String> {
    let v: serde_json::Value =
        serde_json::from_str(json_str).map_err(|e| format!("invalid JSON: {e}"))?;
    let known = ["add", "tag", "remove", "operations", "bullet_tags"];
    if !v.is_object() || !known.iter().any(|k| v.get(k).is_some()) {
        return Err(format!("delta has none of the keys {known:?}"));
    }
    let mut ops: DeltaOps = serde_json::from_value(serde_json::json!({
        "add": v.get("add"), "tag": v.get("tag"), "remove": v.get("remove"),
    }))
    .map_err(|e| format!("bad native delta: {e}"))?;
    let mut adds = ops.add.take().unwrap_or_default();
    let mut tags = ops.tag.take().unwrap_or_default();
    // a delta only ever adds evidence: zero or negative counts are dropped, never applied as decrements
    for t in tags.iter_mut() {
        t.helpful = t.helpful.filter(|n| *n > 0);
        t.harmful = t.harmful.filter(|n| *n > 0);
    }
    let list = |k: &str| {
        v.get(k)
            .and_then(|x| x.as_array())
            .cloned()
            .unwrap_or_default()
    };
    for op in list("operations").iter().chain(list("bullet_tags").iter()) {
        let field = |k: &str| op.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let kind = op
            .get("type")
            .and_then(|t| t.as_str())
            .unwrap_or("TAG")
            .to_ascii_uppercase();
        match kind.as_str() {
            "ADD" => adds.push(AddOp {
                section: field("section"),
                content: field("content"),
                failure_ref: Some(field("failure_ref")).filter(|r| !r.is_empty()),
            }),
            "TAG" => {
                let num = |k: &str| op.get(k).and_then(|x| x.as_i64()).filter(|n| *n > 0);
                let (helpful, harmful) = match field("tag").as_str() {
                    "helpful" => (Some(1), None),
                    "harmful" => (None, Some(1)),
                    "" => (num("helpful"), num("harmful")), // Python form {id, helpful: n}
                    _ => (None, None),                      // neutral
                };
                if helpful.is_some() || harmful.is_some() {
                    tags.push(TagOp {
                        id: field("id"),
                        helpful,
                        harmful,
                        session: None, // trusted-only fields are dropped at this boundary
                        evidence: None,
                        undo: false,
                        ts: None,
                        head: None,
                    });
                }
            }
            other => return Err(format!("unknown operation type {other:?}")),
        }
    }
    ops.add = (!adds.is_empty()).then_some(adds);
    ops.tag = (!tags.is_empty()).then_some(tags);
    Ok(ops)
}

pub fn apply(sections: &mut HashMap<String, Vec<Bullet>>, ops: &DeltaOps) -> Result<usize, String> {
    apply_reserving(
        sections,
        ops,
        &crate::quorum::MetaMap::new(),
        &mut Vec::new(),
        &mut std::collections::BTreeMap::new(),
    )
}

/// ADR 0011 decision 8: when a playbook is over MAX_BULLETS, keep the most valuable ones and drop the rest,
/// lines kept in place. Value, highest first: quorum state (canonical > quorum > scout), evidence score, net
/// counters (helpful - harmful; what a legacy bullet without evidence has), age (newer, by origin_ts, then
/// by id number). Ids in `fresh` (this apply's ADDs) are never dropped by the apply that added them, so a
/// full playbook still takes a new lesson in place of its least valuable one.
fn enforce_cap(
    sections: &mut HashMap<String, Vec<Bullet>>,
    meta: &crate::quorum::MetaMap,
    fresh: &HashSet<String>,
) {
    let total: usize = sections.values().map(Vec::len).sum();
    if total <= MAX_BULLETS {
        return;
    }
    let rank = |state: &str| match state {
        "canonical" => 3,
        "quorum" => 2,
        "scout" => 1,
        _ => 0,
    };
    let mut ranked: Vec<(u8, f64, i64, i64, &str)> = sections
        .values()
        .flatten()
        .filter(|b| !fresh.contains(&b.id))
        .map(|b| {
            let rec = meta.get(&b.id);
            (
                rank(crate::quorum::state_of(meta, &b.id)),
                rec.map(crate::quorum::score).unwrap_or(0.0),
                b.helpful - b.harmful,
                rec.map(|r| r.origin_ts).unwrap_or(0),
                b.id.as_str(),
            )
        })
        .collect();
    // highest value first; f64 by total_cmp, ids by their number then text, so ties never depend on order
    let num = |id: &str| id.rsplit('-').next().and_then(|n| n.parse::<u64>().ok());
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(b.1.total_cmp(&a.1))
            .then((b.2, b.3).cmp(&(a.2, a.3)))
            .then_with(|| (num(b.4), b.4).cmp(&(num(a.4), a.4)))
    });
    let room = MAX_BULLETS.saturating_sub(total - ranked.len());
    let drop: HashSet<String> = ranked.iter().skip(room).map(|r| r.4.to_string()).collect();
    for bullets in sections.values_mut() {
        bullets.retain(|b| !drop.contains(&b.id));
    }
}

/// `apply`, but new ids also skip every id in `meta` (retired ids from the quorum sidecar are never
/// reissued), and ids an ADD reinforced as a near-duplicate are pushed to `reinforced` (QUOR-03
/// confirmations). `refs` gets each added id's format-checked failure_ref ("" when none) and each reinforced id's
/// ref when one was given (RATCHET-01). The source check is not here: `apply_with_lock` runs `check_adds` first,
/// which refuses every ADD, near-duplicates included, whose ref is not a strict source. `meta` also ranks
/// bullets for the cap (`enforce_cap`).
pub fn apply_reserving(
    sections: &mut HashMap<String, Vec<Bullet>>,
    ops: &DeltaOps,
    meta: &crate::quorum::MetaMap,
    reinforced: &mut Vec<String>,
    refs: &mut std::collections::BTreeMap<String, String>,
) -> Result<usize, String> {
    let mut changed = 0usize;
    let mut fresh: HashSet<String> = HashSet::new();

    // 1. Process TAG
    if let Some(tags) = &ops.tag {
        for t in tags {
            let mut found = false;
            for bullets in sections.values_mut() {
                if let Some(b) = bullets.iter_mut().find(|b| b.id == t.id) {
                    found = true;
                    let sign = if t.undo { -1 } else { 1 };
                    if let Some(h) = t.helpful {
                        b.helpful = (b.helpful + sign * h).max(0);
                        b.seen = b.seen.max(b.helpful + b.harmful);
                        changed += 1;
                    }
                    if let Some(h) = t.harmful {
                        b.harmful = (b.harmful + sign * h).max(0);
                        b.seen = b.seen.max(b.helpful + b.harmful);
                        changed += 1;
                    }
                }
            }
            if !found && !t.undo && t.id.starts_with("skill:") {
                let tag_str = if t.helpful.unwrap_or(0) > 0 {
                    "helpful"
                } else {
                    "harmful"
                };
                let skill_name = &t.id[6..];
                let _ = crate::ledger::record(
                    &crate::ledger::default_ledger_path(),
                    "skill_feedback",
                    skill_name,
                    tag_str,
                    &[],
                    &[],
                    0.0,
                    None,
                    None,
                );
                changed += 1;
            }
        }
    }

    // 2. Process REMOVE
    if let Some(removes) = &ops.remove {
        let remove_set: HashSet<&str> = removes.iter().map(|s| s.as_str()).collect();
        for bullets in sections.values_mut() {
            let before = bullets.len();
            bullets.retain(|b| !remove_set.contains(b.id.as_str()));
            changed += before - bullets.len();
        }
    }

    // 3. Process ADD
    if let Some(adds) = &ops.add {
        let add_slice = if adds.len() > MAX_ADDS_PER_APPLY {
            &adds[..MAX_ADDS_PER_APPLY]
        } else {
            adds.as_slice()
        };

        for a in add_slice {
            let sec_name = a.section.to_lowercase();
            if !SECTIONS.iter().any(|&(s, _)| s == sec_name) {
                continue;
            }
            let content = a.content.trim();
            if content.is_empty() || content.len() > MAX_BULLET_CHARS || is_secret(content) {
                continue;
            }

            let bullets = sections.get_mut(&sec_name).unwrap();

            // Deduplication via Jaccard: reinforce seen counter, NOT helpful
            if let Some(existing) = bullets
                .iter_mut()
                .find(|b| jaccard_similarity(&b.content, content) >= DUP_JACCARD)
            {
                existing.seen += 1;
                reinforced.push(existing.id.clone());
                let r = crate::quorum::valid_failure_ref(a.failure_ref.as_deref().unwrap_or(""));
                if !r.is_empty() {
                    refs.insert(existing.id.clone(), r);
                }
                changed += 1;
                continue;
            }

            // Generate new ID
            let prefix = SECTIONS.iter().find(|&&(s, _)| s == sec_name).unwrap().1;
            let mut next_num = 1;
            for id in bullets.iter().map(|b| &b.id).chain(meta.keys()) {
                if let Some(num_str) = id.strip_prefix(&format!("{}-", prefix)) {
                    if let Ok(num) = num_str.parse::<usize>() {
                        if num >= next_num {
                            next_num = num + 1;
                        }
                    }
                }
            }
            let new_id = format!("{}-{:05}", prefix, next_num);
            let today_str = chrono::Local::now().format("%Y-%m-%d").to_string();
            refs.insert(
                new_id.clone(),
                crate::quorum::valid_failure_ref(a.failure_ref.as_deref().unwrap_or("")),
            );
            fresh.insert(new_id.clone());
            bullets.push(Bullet {
                id: new_id,
                seen: 1,
                updated: Some(today_str),
                explicit_updated: None,
                helpful: 0,
                harmful: 0,
                content: content.to_string(),
            });
            changed += 1;
        }
    }

    // 4. Prune harmful bullets. ADR 0011 decision 6 replaced pruning by decay (gated on `seen`, which
    // injection never moves): an unhelpful canonical bullet now drops to quorum by exposure (`demote_exposed`)
    for bullets in sections.values_mut() {
        bullets.retain(|b| b.harmful < b.helpful + PRUNE_MARGIN);
    }

    // 5. Enforce MAX_BULLETS cap (ADR 0011 decision 8)
    enforce_cap(sections, meta, &fresh);

    Ok(changed)
}

/// The ADDs of `ops` that `apply_reserving` acts on, as (section, add, near_duplicate): a valid section,
/// non-empty secret-free content, within MAX_ADDS_PER_APPLY. `near_duplicate` is true when the content is a
/// Jaccard near-duplicate of a bullet in its section, which reinforces that bullet instead of minting one.
fn eligible_adds<'a>(
    sections: &HashMap<String, Vec<Bullet>>,
    ops: &'a DeltaOps,
) -> Vec<(String, &'a AddOp, bool)> {
    let adds = ops.add.as_deref().unwrap_or_default();
    adds.iter()
        .take(MAX_ADDS_PER_APPLY)
        .filter_map(|a| {
            let sec = a.section.to_lowercase();
            let content = a.content.trim();
            let ok = SECTIONS.iter().any(|&(s, _)| s == sec)
                && !content.is_empty()
                && content.len() <= MAX_BULLET_CHARS
                && !is_secret(content);
            let near_duplicate = ok
                && sections[&sec]
                    .iter()
                    .any(|b| jaccard_similarity(&b.content, content) >= DUP_JACCARD);
            ok.then_some((sec, a, near_duplicate))
        })
        .collect()
}

fn snippet(content: &str) -> String {
    let s: String = content.trim().chars().take(60).collect();
    if s.len() < content.trim().len() {
        format!("{s}...")
    } else {
        s
    }
}

/// ADR 0011 decision 9: the first bullet in any section (SECTIONS order, then playbook order) with the same
/// polarity as `content` and >= MIN_SHARED_ANCHORS shared anchors, as (section, id, shared anchors).
fn duplicate_of(
    sections: &HashMap<String, Vec<Bullet>>,
    content: &str,
) -> Option<(&'static str, String, Vec<String>)> {
    let mine = crate::quorum::anchors(content);
    if mine.len() < crate::quorum::MIN_SHARED_ANCHORS {
        return None;
    }
    let neg = crate::quorum::polarity(content);
    SECTIONS.iter().find_map(|&(name, _)| {
        sections.get(name).into_iter().flatten().find_map(|b| {
            let shared: Vec<String> = crate::quorum::anchors(&b.content)
                .intersection(&mine)
                .cloned()
                .collect();
            (shared.len() >= crate::quorum::MIN_SHARED_ANCHORS
                && crate::quorum::polarity(&b.content) == neg)
                .then(|| (name, b.id.clone(), shared))
        })
    })
}

/// How long one `git cat-file` lookup of a cited commit may take.
const COMMIT_LOOKUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// Ok when commit `sha` is in a repo a lesson may cite for `scope`: the vault's own repo, or the scope's project
/// repo (the folder under `projects` whose slug is the scope). A repo counts only when its root is that folder,
/// so a commit of a repo that merely encloses the vault does not. Git prints shas in lowercase, so an uppercase
/// sha is refused although git would resolve it. Err names the counted repos and why each one failed.
fn commit_found(vault: &Path, projects: &Path, scope: &str, sha: &str) -> Result<(), String> {
    let mut failures = Vec::new();
    if !is_lower_hex(sha) {
        failures.push("the sha is not lowercase hex".to_string());
    } else {
        for (what, repo) in citable_repos(vault, projects, scope) {
            match repo {
                Err(why) => failures.push(format!("{what}: {why}")),
                Ok(dir) => match crate::ledger::git_has_commit(&dir, sha, COMMIT_LOOKUP_TIMEOUT) {
                    Ok(true) => return Ok(()),
                    Ok(false) => {
                        failures.push(format!("{what}: no such commit in {}", dir.display()))
                    }
                    Err(e) => failures.push(format!("{what}: lookup failed: {e}")),
                },
            }
        }
    }
    Err(format!(
        "commit {sha} could not be verified: not in a repo owned by the vault or project ({}); \
         the counted repos are the vault's own repo and the scope's project repo (its folder under \
         the projects root), each a repo root; cite a commit in one of them",
        failures.join("; ")
    ))
}

fn is_lower_hex(sha: &str) -> bool {
    sha.bytes()
        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

/// The repos a lesson may cite for `scope`, each with its folder when that folder is a repo root, else why not.
fn citable_repos(
    vault: &Path,
    projects: &Path,
    scope: &str,
) -> Vec<(&'static str, Result<PathBuf, String>)> {
    let mut repos = vec![("vault", repo_root(vault))];
    let slug = crate::common::slugify(scope);
    if slug != "global" {
        let folder = fs::read_dir(projects).ok().and_then(|rd| {
            rd.flatten().map(|e| e.path()).find(|p| {
                p.is_dir()
                    && p.file_name()
                        .is_some_and(|n| crate::common::slugify(&n.to_string_lossy()) == slug)
            })
        });
        let project = match folder {
            Some(dir) => repo_root(&dir),
            None => Err(format!(
                "no folder for scope {scope} under {}",
                projects.display()
            )),
        };
        repos.push(("project", project));
    }
    repos
}

/// `dir` when git reports `dir` itself as the top of its repo. A folder with no repo, one inside another
/// repo, or a linked worktree (which shares another checkout's object store) is not the root of a repo of
/// its own. Git ignores inherited repo variables and is bounded by `COMMIT_LOOKUP_TIMEOUT`.
fn repo_root(dir: &Path) -> Result<PathBuf, String> {
    repo_root_within(dir, COMMIT_LOOKUP_TIMEOUT)
}

/// `repo_root` with an explicit bound on the git call; a timeout is an error, never a pass.
fn repo_root_within(dir: &Path, timeout: std::time::Duration) -> Result<PathBuf, String> {
    use std::io::Read;
    let not_root = || format!("{} is not the root of a git repo of its own", dir.display());
    // one call: the top-level, the per-checkout git dir and the shared one (equal unless a linked worktree)
    let Ok(mut child) = crate::ledger::git_command(dir)
        .args([
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return Err(not_root());
    };
    let status = crate::ledger::wait_bounded(&mut child, timeout, dir)?;
    let mut stdout = String::new();
    if let Some(mut s) = child.stdout.take() {
        let _ = s.read_to_string(&mut stdout);
    }
    let lines: Vec<&str> = stdout.lines().map(str::trim).collect();
    let [top, git_dir, common_dir] = lines[..] else {
        return Err(not_root());
    };
    if !status.success() || !same_folder(Path::new(top), dir) {
        return Err(not_root());
    }
    if !same_folder(Path::new(git_dir), Path::new(common_dir)) {
        return Err(format!(
            "{} is a linked worktree of another checkout, not a repo of its own",
            dir.display()
        ));
    }
    Ok(dir.to_path_buf())
}

/// Whether `a` and `b` name one folder: canonical, with no `\\?\` prefix and `/` separators, compared
/// case-insensitively on Windows (the 8.3 and long forms of one folder compare equal after canonicalization).
fn same_folder(a: &Path, b: &Path) -> bool {
    fn key(p: &Path) -> Option<String> {
        let canon = fs::canonicalize(p)
            .ok()?
            .to_string_lossy()
            .replace('\\', "/");
        let trimmed = canon
            .strip_prefix("//?/")
            .unwrap_or(canon.as_str())
            .trim_end_matches('/');
        Some(if cfg!(windows) {
            trimmed.to_lowercase()
        } else {
            trimmed.to_string()
        })
    }
    matches!((key(a), key(b)), (Some(x), Some(y)) if x == y)
}

/// Opening of hive's own per-ADD rejection and of the line every rejected apply ends with, written by `check_adds`.
const ADD_REJECTED: &str = "ADD rejected (";
const NOTHING_APPLIED: &str = "ace: nothing was applied";
/// The refusal of every failure_ref that is not a commit sha (`err:`, `session:`, `PR#8`, empty, any other token).
const SOURCE_REFUSED: &str = "only a commit sha is accepted as a lesson source (commit:<7-40 hex>, in the vault or the scope's project repo); to record a failing run, use hive ledger score-run, which counts as credit only";

/// ADR 0011 decisions 7 and 9: every ADD must cite its failure, a new lesson and a near-duplicate that would
/// reinforce a bullet alike; a new lesson must not restate a bullet of any section. The only accepted source is
/// a commit sha that exists in the vault's own repo or the scope's project repo. All problems are reported at once and
/// nothing is applied.
///
/// Threat model: this stops an honest agent from adding an unsourced lesson by mistake. It authenticates
/// nothing: a local agent with shell access can forge a commit or any ledger row. Failing runs are credit only
/// (`hive ledger score-run` records them as outcomes) and never source a lesson. Residual: a commit proves only
/// that it exists, not that it relates to the lesson.
fn check_adds(
    vault: &Path,
    projects: &Path,
    scope: &str,
    sections: &HashMap<String, Vec<Bullet>>,
    ops: &DeltaOps,
) -> Result<(), String> {
    // ADDs run after the delta's REMOVEs (`apply_reserving`): check them against the playbook as they see it
    let mut view = sections.clone();
    for bullets in view.values_mut() {
        bullets.retain(|b| !ops.remove.iter().flatten().any(|r| *r == b.id));
    }
    let sections = &view;
    let mut errors = Vec::new();
    // every eligible ADD is checked, near-duplicates included (they reinforce, but must cite a source too)
    for (sec, a, near_duplicate) in eligible_adds(sections, ops) {
        let r = a.failure_ref.as_deref().unwrap_or("").trim();
        // a near-duplicate is not a restated lesson (it reinforces): only a new ADD gets the duplicate check
        if let Some((dsec, id, shared)) =
            duplicate_of(sections, &a.content).filter(|_| !near_duplicate)
        {
            let shared = shared
                .iter()
                .map(|s| format!("`{s}`"))
                .collect::<Vec<_>>()
                .join(", ");
            errors.push(format!(
                "{ADD_REJECTED}{sec}: \"{}\"): duplicates {id} ({dsec}), same polarity, shares {shared}; \
                 TAG {id} helpful instead of adding a second lesson",
                snippet(&a.content)
            ));
            continue;
        }
        let what = format!("{ADD_REJECTED}{sec}: \"{}\")", snippet(&a.content));
        if !crate::quorum::strict_source(r) {
            errors.push(format!("{what}: failure_ref {r:?}: {SOURCE_REFUSED}"));
            continue;
        }
        if let Some(sha) = crate::quorum::commit_sha(r) {
            if let Err(why) = commit_found(vault, projects, scope, sha) {
                errors.push(format!("{what}: failure_ref {r:?}: {why}"));
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{}\n{NOTHING_APPLIED}; fix the rejected ADDs (or drop them) and apply again",
            errors.join("\n")
        ))
    }
}

/// ADR 0011 decision 6, run by every apply under the playbook lock: canonical bullets of `scope` shown to
/// STALE_EXPOSURES sessions since their last evidence drop to quorum. Counts start at the ledger's deploy
/// marker (written by the first apply that finds none, which then demotes nothing). Only sessions that
/// produced an outcome (`session_scored`) count: without outcomes flowing no bullet could earn evidence, so
/// nothing demotes. At least INJECT_LIMIT canonical bullets stay (`quorum::demote_stale` floor).
fn demote_exposed(
    vault: &Path,
    ledger: &Path,
    scope: &str,
    meta: &crate::quorum::MetaMap,
    live: &HashSet<String>,
) -> (crate::quorum::MetaMap, Vec<String>) {
    let text = fs::read_to_string(ledger).unwrap_or_default();
    let Some(epoch) = crate::exposure::epoch(&text) else {
        crate::ledger::record(
            ledger,
            crate::exposure::EPOCH_EVENT,
            "",
            "ADR 0011 decision 6: exposure staleness counts from here",
            &[],
            &[],
            0.0,
            None,
            None,
        );
        return (meta.clone(), Vec::new());
    };
    let slug = crate::common::slugify(scope);
    let mut scopes = vec!["global".to_string()];
    if slug != "global" {
        scopes.push(slug.clone());
    }
    let books = crate::scoring::load_books(vault, &scopes);
    let scored = crate::scoring::outcome_sessions(&crate::exposure::scored_rows(&text));
    let mut rows = crate::exposure::rows_in(&text, &epoch);
    rows.retain(|r| scored.contains(r.session_id.as_ref()));
    let shown = crate::exposure::exposures(&rows, &books);
    let live: Vec<String> = live.iter().cloned().collect();
    crate::quorum::demote_stale(meta, &live, &epoch, INJECT_LIMIT, |id, since| {
        crate::exposure::shown_since(&shown, &slug, id, since)
    })
}

/// Merge `ops` into `scope` under the playbook lock and keep the quorum sidecar in step. `ledger` is read
/// for the ADR 0011 staleness counts; a missing ledger is an empty one.
pub fn apply_with_lock(
    vault: &Path,
    ledger: &Path,
    scope: &str,
    ops: &DeltaOps,
) -> Result<usize, String> {
    let path = scope_path(vault, scope)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let _lock = PlaybookLock::acquire(&path, std::time::Duration::from_secs(30))?;
    let mut sections = load(vault, scope)?;
    let projects = crate::common::load_config(None, None, None, None).projects;
    check_adds(vault, &projects, scope, &sections, ops)?;
    let ids = |s: &HashMap<String, Vec<Bullet>>| -> std::collections::HashSet<String> {
        s.values().flatten().map(|b| b.id.clone()).collect()
    };
    let before = ids(&sections);
    let meta_file = crate::quorum::meta_path(&path);
    let loaded = crate::quorum::load(&meta_file);
    // an undone (replaced) green credit takes its `test_pass` evidence with it; trusted-only fields, so a
    // delta from an agent never drops evidence
    let drops: Vec<crate::quorum::EvidenceDrop> = ops
        .tag
        .iter()
        .flatten()
        .filter(|t| t.undo)
        .filter_map(|t| {
            Some((
                t.id.clone(),
                t.session.clone()?,
                t.evidence.clone()?,
                t.head.clone()?,
            ))
        })
        .collect();
    let meta = crate::quorum::drop_evidence(&loaded, &drops);
    let dropped = meta != loaded;
    let mut reinforced = Vec::new();
    let mut refs = std::collections::BTreeMap::new();
    let changed = apply_reserving(&mut sections, ops, &meta, &mut reinforced, &mut refs)?;
    save(vault, scope, &sections, None)?;
    // QUOR-01/PROV-04: state + origin sidecar, written under the same lock
    let after = ids(&sections);
    let mut added: Vec<String> = after.difference(&before).cloned().collect();
    let mut pruned: Vec<String> = before.difference(&after).cloned().collect();
    let (session, agent) = (
        crate::ledger::resolve_session(None),
        crate::ledger::resolve_agent(None),
    );
    // QUOR-02 evidence: helpful tags on live bullets
    let evidence: Vec<crate::quorum::Tag> = ops
        .tag
        .iter()
        .flatten()
        .filter(|t| !t.undo && t.helpful.unwrap_or(0) > 0 && after.contains(&t.id))
        .map(|t| crate::quorum::Tag {
            id: t.id.clone(),
            session: t.session.clone().unwrap_or_else(|| session.clone()),
            agent: agent.clone(),
            hint: t.evidence.clone().unwrap_or_default(),
            ts: t.ts,
            head: t.head.clone(),
        })
        // QUOR-03: another session independently proposing the same lesson is a confirmation
        .chain(
            reinforced
                .iter()
                .filter(|id| after.contains(*id))
                .map(|id| crate::quorum::Tag {
                    id: id.clone(),
                    session: session.clone(),
                    agent: agent.clone(),
                    hint: String::new(),
                    ts: None,
                    head: None,
                }),
        )
        .collect();
    // QUOR-04: conflicts inside this playbook gate promotion and are reported; lines are never touched
    let bullets: Vec<(String, String)> = sections
        .values()
        .flatten()
        .map(|b| (b.id.clone(), b.content.clone()))
        .collect();
    let pairs = crate::quorum::conflicts(&bullets);
    let mut meta = meta;
    let touched = !added.is_empty() || !pruned.is_empty() || !evidence.is_empty();
    if touched {
        added.sort();
        pruned.sort();
        let now = chrono::Utc::now().timestamp();
        let base = crate::quorum::cite(
            &crate::quorum::reconcile(&meta, &added, &pruned, &session, &agent, now),
            &refs,
            &added,
        );
        let gates = crate::quorum::gates(&base, &pairs);
        meta = crate::quorum::displace(
            &base,
            &crate::quorum::add_evidence(&base, &evidence, &gates),
            &pairs,
        );
    }
    let (meta, demoted) = demote_exposed(vault, ledger, scope, &meta, &after);
    if !demoted.is_empty() {
        eprintln!(
            "ace: {scope}: {demoted:?} shown to >= {} sessions since their last evidence: now quorum (kept; \
             new evidence promotes them again)",
            crate::quorum::STALE_EXPOSURES
        );
    }
    if touched || dropped || !demoted.is_empty() {
        crate::quorum::save(&meta_file, &meta)?;
    }
    crate::quorum::write_report(
        &vault.join("_meta").join("_conflicts.md"),
        &crate::common::slugify(scope),
        &pairs,
        &meta,
        &chrono::Local::now().format("%Y-%m-%d").to_string(),
    )?;
    Ok(changed)
}

/// QUOR-06: record a cross-agent verification of `bullet_id` backed by an artifact sha256. Counts as `verify`
/// (1.5) only from a different agent and session than the lesson's author, else as the plain kind. Same lock,
/// conflict gates and displacement as `apply_with_lock`. Returns the bullet's updated record.
pub fn verify_with_lock(
    vault: &Path,
    scope: &str,
    bullet_id: &str,
    artifact_sha: &str,
) -> Result<crate::quorum::Meta, String> {
    let path = scope_path(vault, scope)?;
    let _lock = PlaybookLock::acquire(&path, std::time::Duration::from_secs(30))?;
    let sections = load(vault, scope)?;
    let bullets: Vec<(String, String)> = sections
        .values()
        .flatten()
        .map(|b| (b.id.clone(), b.content.clone()))
        .collect();
    if !bullets.iter().any(|(id, _)| id == bullet_id) {
        return Err(format!("verify: no bullet {bullet_id} in {scope}"));
    }
    let meta_file = crate::quorum::meta_path(&path);
    let meta = crate::quorum::load(&meta_file);
    let pairs = crate::quorum::conflicts(&bullets);
    let tag = crate::quorum::Tag {
        id: bullet_id.to_string(),
        session: crate::ledger::resolve_session(None),
        agent: crate::ledger::resolve_agent(None),
        hint: format!("verify:{artifact_sha}"),
        ts: None,
        head: None,
    };
    let gates = crate::quorum::gates(&meta, &pairs);
    let meta = crate::quorum::displace(
        &meta,
        &crate::quorum::add_evidence(&meta, &[tag], &gates),
        &pairs,
    );
    crate::quorum::save(&meta_file, &meta)?;
    crate::quorum::write_report(
        &vault.join("_meta").join("_conflicts.md"),
        &crate::common::slugify(scope),
        &pairs,
        &meta,
        &chrono::Local::now().format("%Y-%m-%d").to_string(),
    )?;
    meta.get(bullet_id)
        .cloned()
        .ok_or_else(|| format!("verify: {bullet_id} has no record"))
}

/// The bullets eligible for exploit slots: only those whose quorum state is injectable (explore slots also
/// reach sourced scouts and quorum bullets, see `select`).
pub fn load_injectable(vault: &Path, scope: &str) -> Result<HashMap<String, Vec<Bullet>>, String> {
    let mut sections = load(vault, scope)?;
    let meta = crate::quorum::load(&crate::quorum::meta_path(&scope_path(vault, scope)?));
    let rules = crate::policy::load_rules(vault); // GOV-02: quarantined bullets never injected
    let shipped = crate::ratchet_rules::load_rules(vault); // RATCHET-02: a shipped lint rule replaced the bullet
    let slug = crate::common::slugify(scope);
    for bullets in sections.values_mut() {
        bullets.retain(|b| {
            crate::quorum::injectable(crate::quorum::state_of(&meta, &b.id))
                && !crate::policy::bullet_hidden(&rules, meta.get(&b.id))
                && !crate::ratchet_rules::retired(&shipped, &slug, &b.id)
        });
    }
    Ok(sections)
}

fn select_tokens(text: &str) -> HashSet<String> {
    crate::tokens::alnum_words(text, 3)
        .into_iter()
        .filter(|w| !crate::tokens::is_stopword(w))
        .collect()
}

/// Global bullets kept for any task, by highest positive net, ties by id.
pub const PINNED_GLOBAL: usize = 2;

/// A bullet selection may show (any state but retired; never quarantined by GOV-02 or replaced by a shipped
/// RATCHET-02 rule), with what selection ranks it by.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub scope: String,
    pub section: String,
    pub bullet: Bullet,
    pub state: String,
    /// quorum evidence score (0 for a legacy bullet without a sidecar record)
    pub score: f64,
    /// false for a RATCHET-01 unsourced scout, which is never shown
    pub sourced: bool,
}

/// Every showable bullet of `scope`, in playbook order.
pub fn candidates(vault: &Path, scope: &str) -> Result<Vec<Candidate>, String> {
    let sections = load(vault, scope)?;
    let meta = crate::quorum::load(&crate::quorum::meta_path(&scope_path(vault, scope)?));
    let rules = crate::policy::load_rules(vault);
    let shipped = crate::ratchet_rules::load_rules(vault);
    let slug = crate::common::slugify(scope);
    let mut out = Vec::new();
    for (name, _) in SECTIONS {
        for b in sections.get(*name).into_iter().flatten() {
            let rec = meta.get(&b.id);
            let state = crate::quorum::state_of(&meta, &b.id);
            if state == "retired"
                || crate::policy::bullet_hidden(&rules, rec)
                || crate::ratchet_rules::retired(&shipped, &slug, &b.id)
            {
                continue;
            }
            out.push(Candidate {
                scope: scope.to_string(),
                section: name.to_string(),
                bullet: b.clone(),
                state: state.to_string(),
                score: rec.map(crate::quorum::score).unwrap_or(0.0),
                sourced: !rec.is_some_and(crate::quorum::unsourced),
            });
        }
    }
    Ok(out)
}

/// (scope, section, bullet) rows across scopes. Exploit first: injectable lessons by net evidence (minus decay),
/// task-term overlap as a multiplier, ties by id; with a task, bullets sharing no content word with it are
/// dropped, except the PINNED_GLOBAL best global ones. Then ADR 0011 decision 5: EXPLORE_SLOTS slots go to
/// the best deterministic UCB score over the last 14 days of exposures (`exposure::explore`). The one
/// selection used by hooks, `ace show` and `hive_context`.
pub fn select(
    vault: &Path,
    ledger: &Path,
    scopes: &[String],
    task: &str,
    limit: usize,
) -> Vec<(String, String, Bullet)> {
    let shown = crate::exposure::recent(ledger, || crate::scoring::load_books(vault, scopes));
    select_at(
        vault,
        scopes,
        task,
        limit,
        chrono::Local::now().date_naive(),
        &shown,
    )
}

/// `select` with a fixed `today` (decay depends on it) and given exposure counts, so a replay is deterministic.
pub fn select_at(
    vault: &Path,
    scopes: &[String],
    task: &str,
    limit: usize,
    today: chrono::NaiveDate,
    shown: &crate::exposure::Counts,
) -> Vec<(String, String, Bullet)> {
    let want = select_tokens(task);
    let mut pool = Vec::new();
    let mut rest = Vec::new();
    for scope in scopes {
        let Ok(cands) = candidates(vault, scope) else {
            continue;
        };
        for c in cands {
            let overlap = want.intersection(&select_tokens(&c.bullet.content)).count() as i64;
            if crate::quorum::injectable(&c.state) {
                let net = c.bullet.helpful - c.bullet.harmful - bullet_decay(&c.bullet, today);
                pool.push(((net + 1) * (1 + overlap), overlap, net, c));
            } else if c.sourced && (want.is_empty() || overlap > 0) {
                rest.push(c);
            }
        }
    }
    if !want.is_empty() {
        let mut globals: Vec<(i64, &str)> = pool
            .iter()
            .filter(|(_, _, net, c)| c.scope == "global" && *net > 0)
            .map(|(_, _, net, c)| (*net, c.bullet.id.as_str()))
            .collect();
        globals.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        let pinned: HashSet<String> = globals
            .into_iter()
            .take(PINNED_GLOBAL)
            .map(|(_, id)| id.to_string())
            .collect();
        pool.retain(|(_, overlap, _, c)| {
            *overlap > 0 || (c.scope == "global" && pinned.contains(&c.bullet.id))
        });
    }
    pool.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.3.bullet.id.cmp(&b.3.bullet.id))
    });
    let mut ranked: Vec<Candidate> = pool.into_iter().map(|(.., c)| c).collect();
    let n_explore = crate::exposure::EXPLORE_SLOTS.min(limit);
    let unpicked = ranked.split_off((limit - n_explore).min(ranked.len()));
    // explore: non-injectable bullets plus unpicked canonical ones that are still rarely shown
    rest.extend(
        unpicked
            .iter()
            .filter(|c| {
                let key = (c.scope.clone(), c.bullet.id.clone());
                shown.get(&key).copied().unwrap_or(0) < crate::exposure::STALE_EXPOSURES
            })
            .cloned(),
    );
    // the whole UCB order once: the explore slots are its head, and slots canonical bullets cannot fill
    // continue down it, so both picks agree
    let order = crate::exposure::explore(&rest, shown, rest.len());
    let same = |a: &Candidate, b: &Candidate| (&a.scope, &a.bullet.id) == (&b.scope, &b.bullet.id);
    let head = &order[..n_explore.min(order.len())];
    // backfill: canonical bullets first, then explorables further down the UCB order
    let refill: Vec<Candidate> = unpicked
        .into_iter()
        .filter(|c| !head.iter().any(|e| same(e, c)))
        .take(limit - ranked.len() - head.len())
        .collect();
    let room = limit - ranked.len() - refill.len();
    let explored: Vec<Candidate> = order
        .iter()
        .filter(|c| !refill.iter().any(|r| same(r, c)))
        .take(room)
        .cloned()
        .collect();
    ranked
        .into_iter()
        .chain(refill)
        .chain(explored)
        .map(|c| (c.scope, c.section, c.bullet))
        .collect()
}

pub fn format_rows(rows: &[(String, String, Bullet)]) -> String {
    rows.iter()
        .map(|(scope, name, b)| {
            format!(
                "- [{}] ({scope}/{name}, +{}/-{}) {}",
                b.id, b.helpful, b.harmful, b.content
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Applies a delta under the playbook lock and records what it did: the ids it added (for provenance) and the
/// playbook's content sha. Returns the number of changes. The CLI and any other caller use this one path.
pub fn apply_recorded(
    vault: &Path,
    ledger: &Path,
    scope: &str,
    ops: &DeltaOps,
) -> Result<usize, String> {
    let ids = |v: &Path| -> HashSet<String> {
        load(v, scope)
            .map(|s| s.values().flatten().map(|b| b.id.clone()).collect())
            .unwrap_or_default()
    };
    let before = ids(vault);
    let changed = apply_with_lock(vault, ledger, scope, ops)?;
    let mut added: Vec<String> = ids(vault).difference(&before).cloned().collect();
    added.sort();
    let content_sha = scope_path(vault, scope)
        .ok()
        .and_then(|p| std::fs::read(p).ok())
        .map(|b| crate::common::sha256(&b))
        .unwrap_or_default();
    let cwd = std::env::current_dir().unwrap_or_default();
    crate::ledger::record_ace_apply(
        ledger,
        scope,
        &added,
        &content_sha,
        &crate::ledger::repo_head(&cwd),
    );
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use crate::quorum::*;
    use std::collections::BTreeMap;

    /// `dir` made a git repo with one empty commit; returns `commit:<short sha>`, a ref ADR 0011 decision 7
    /// accepts for a vault at `dir`.
    pub(crate) fn commit_ref_in(dir: &std::path::Path) -> String {
        std::fs::create_dir_all(dir).unwrap();
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}: {out:?}");
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        git(&[
            "-c",
            "user.name=hive",
            "-c",
            "user.email=hive@test",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ]);
        format!("commit:{}", git(&["rev-parse", "--short", "HEAD"]))
    }

    /// A task filters out bullets that share no content word with it ("the" does not count); the two
    /// highest-net global bullets stay pinned.
    #[test]
    fn test_select_drops_unrelated_bullets_keeps_two_pins() {
        let vault = std::env::temp_dir().join(format!("hive_ace_select_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&vault);
        std::fs::create_dir_all(vault.join("_meta")).unwrap();
        std::fs::write(
            vault.join("_meta").join("playbook.md"),
            "## strategies\n- [str-00003] seen=5 helpful=5 harmful=0 :: Hive ranking of the search results uses a coverage boost\n\
             ## pitfalls\n- [pit-00004] seen=1 helpful=1 harmful=0 :: Caption timing drifts when the subtitle offset is wrong\n\
             ## commands\n- [cmd-00001] seen=9 helpful=9 harmful=0 :: Write scripts to files before running them\n\
             ## conventions\n- [con-00002] seen=8 helpful=8 harmful=0 :: Keep commits small and conventional\n\
             - [con-00005] seen=8 helpful=8 harmful=0 :: Prefer early returns over nesting\n",
        )
        .unwrap();
        let ids = |task: &str| {
            super::select(
                &vault,
                &vault.join("no-ledger.jsonl"),
                &["global".to_string()],
                task,
                super::INJECT_LIMIT,
            )
            .into_iter()
            .map(|(_, _, b)| b.id)
            .collect::<Vec<_>>()
        };
        assert_eq!(
            ids("fix the caption timing"),
            vec!["cmd-00001", "con-00002", "pit-00004"]
        );
        assert_eq!(ids("").len(), 5, "no task, no filter");
        let _ = std::fs::remove_dir_all(&vault);
    }

    /// ADR 0011 decision 5: 9 exploit slots by net, 3 explore slots by UCB over exposures. Sourced scouts and
    /// quorum bullets are explorable, unsourced scouts never; rarely shown bullets rotate in.
    #[test]
    fn test_select_explores_scouts_and_quorum_by_ucb() {
        let vault = std::env::temp_dir().join(format!("hive_ace_explore_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&vault);
        std::fs::create_dir_all(vault.join("_meta")).unwrap();
        let mut md = String::from("## commands\n");
        for i in 1..=12 {
            md += &format!(
                "- [cmd-{i:05}] seen={h} helpful={h} harmful=0 :: command lesson {i}\n",
                h = 20 - i
            );
        }
        md += "## pitfalls\n- [pit-00001] seen=1 helpful=0 harmful=0 :: sourced scout\n\
               - [pit-00002] seen=1 helpful=0 harmful=0 :: unsourced scout\n\
               - [pit-00003] seen=1 helpful=0 harmful=0 :: quorum lesson\n";
        std::fs::write(vault.join("_meta").join("playbook.md"), md).unwrap();
        let ev = r#"[{"session":"sa","agent":"a","kind":"confirm"},{"session":"sb","agent":"a","kind":"self_tag"}]"#;
        std::fs::write(
            vault.join("_meta").join("playbook.meta.jsonl"),
            [
                r#"{"id":"pit-00001","state":"scout","origin_session":"s","origin_agent":"a","origin_ts":1,"failure_ref":"commit:abc1234","evidence":[]}"#.to_string(),
                r#"{"id":"pit-00002","state":"scout","origin_session":"s","origin_agent":"a","origin_ts":1,"failure_ref":"","evidence":[]}"#.to_string(),
                format!(r#"{{"id":"pit-00003","state":"quorum","origin_session":"s","origin_agent":"a","origin_ts":1,"evidence":{ev}}}"#),
            ]
            .join("\n")
                + "\n",
        )
        .unwrap();
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let pick = |shown: &crate::exposure::Counts| {
            super::select_at(&vault, &["global".to_string()], "", 12, today, shown)
                .into_iter()
                .map(|(_, _, b)| b.id)
                .collect::<Vec<_>>()
        };
        let none = crate::exposure::Counts::new();
        let first = pick(&none);
        assert_eq!(first.len(), 12);
        assert_eq!(
            &first[..9],
            (1..=9).map(|i| format!("cmd-{i:05}")).collect::<Vec<_>>()
        );
        assert_eq!(
            &first[9..],
            ["pit-00003", "cmd-00010", "cmd-00011"],
            "no exposures: evidence score, then id"
        );
        assert_eq!(first, pick(&none), "deterministic");
        let key = |id: &str| ("global".to_string(), id.to_string());
        let shown = crate::exposure::Counts::from([
            (key("cmd-00010"), 5),
            (key("cmd-00011"), 5),
            (key("cmd-00012"), 5),
            (key("pit-00003"), 3),
        ]);
        assert_eq!(
            &pick(&shown)[9..],
            ["pit-00001", "pit-00003", "cmd-00010"],
            "never-shown sourced scout first; the unsourced one never"
        );
        let _ = std::fs::remove_dir_all(&vault);
    }

    /// Few canonical bullets (after demotions): the slots they leave are filled by explorable quorum bullets
    /// and sourced scouts in UCB order, so a selection still reaches INJECT_LIMIT when enough exist.
    #[test]
    fn test_select_backfills_from_explorables_when_canonical_runs_short() {
        let vault = std::env::temp_dir().join(format!("hive_ace_backfill_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&vault);
        std::fs::create_dir_all(vault.join("_meta")).unwrap();
        let mut md = String::from("## commands\n");
        let mut meta = Vec::new();
        for i in 1..=20 {
            md += &format!("- [cmd-{i:05}] seen=1 helpful=1 harmful=0 :: command lesson {i}\n");
            if i > 4 {
                let state = if i % 2 == 0 { "quorum" } else { "scout" };
                meta.push(format!(
                    r#"{{"id":"cmd-{i:05}","state":"{state}","origin_session":"s","origin_agent":"a","origin_ts":1,"failure_ref":"commit:abc1234","evidence":[]}}"#
                ));
            }
        }
        std::fs::write(vault.join("_meta").join("playbook.md"), md).unwrap();
        std::fs::write(
            vault.join("_meta").join("playbook.meta.jsonl"),
            meta.join("\n") + "\n",
        )
        .unwrap();
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let key = |id: &str| ("global".to_string(), id.to_string());
        let shown = crate::exposure::Counts::from([(key("cmd-00005"), 9), (key("cmd-00006"), 1)]);
        let pick = || {
            super::select_at(
                &vault,
                &["global".to_string()],
                "",
                INJECT_LIMIT,
                today,
                &shown,
            )
            .into_iter()
            .map(|(_, _, b)| b.id)
            .collect::<Vec<_>>()
        };
        let got = pick();
        assert_eq!(got.len(), INJECT_LIMIT, "{got:?}");
        assert_eq!(
            &got[..4],
            (1..=4).map(|i| format!("cmd-{i:05}")).collect::<Vec<_>>(),
            "canonical first"
        );
        let unique: HashSet<&String> = got.iter().collect();
        assert_eq!(unique.len(), got.len(), "no bullet twice");
        assert!(
            !got.contains(&"cmd-00005".to_string()),
            "most shown: last in UCB order"
        );
        assert_eq!(got, pick(), "deterministic");
        let _ = std::fs::remove_dir_all(&vault);
    }

    #[test]
    fn test_evidence_weights_and_same_session_repeat() {
        let meta = reconcile(
            &MetaMap::new(),
            &["pit-00001".into()],
            &[],
            "sa",
            "claude",
            0,
        );
        let tag = |m: &MetaMap, s: &str, hint: &str| {
            add_evidence(
                m,
                &[Tag {
                    id: "pit-00001".into(),
                    session: s.into(),
                    agent: "claude".into(),
                    hint: hint.into(),
                    ts: None,
                    head: None,
                }],
                &BTreeMap::new(),
            )
        };
        let m = tag(&meta, "sa", "");
        assert_eq!(score(&m["pit-00001"]), 0.35);
        let m = tag(&m, "sa", "");
        assert_eq!(score(&m["pit-00001"]), 0.35);
        let m = tag(&m, "sa", "test_pass");
        assert_eq!(score(&m["pit-00001"]), 1.0);
        let m = tag(&m, "sb", "");
        assert_eq!(score(&m["pit-00001"]), 2.0);
        assert_eq!(sessions(&m["pit-00001"]).len(), 2);
        // Python-form TAG {id, helpful: n, session, evidence} must survive parse_delta
        let d = crate::ace::parse_delta(
            r#"{"operations":[{"type":"TAG","id":"x","helpful":2,"session":"s9","evidence":"test_pass"}]}"#,
        )
        .unwrap();
        let t = &d.tag.unwrap()[0];
        assert_eq!(
            (t.helpful, t.session.as_deref(), t.evidence.as_deref()),
            (Some(2), None, None),
            "trusted-only fields are dropped from deltas"
        );
        let native = crate::ace::parse_delta(
            r#"{"tag":[{"id":"x","helpful":1,"session":"fake","evidence":"test_pass"}]}"#,
        )
        .unwrap();
        assert_eq!(native.tag.unwrap()[0].session, None);
        // anonymous proc- sessions share one bucket at self-tag weight
        let anon = tag(&tag(&meta, "proc-1-a", "test_pass"), "proc-2-b", "");
        assert_eq!(
            (score(&anon["pit-00001"]), state_of(&anon, "pit-00001")),
            (0.35, "scout")
        );
        // QUOR-03 promotion: 2 sessions at 2.0 -> canonical; 2 sessions at 1.35 -> quorum; 1 session never
        assert_eq!(state_of(&m, "pit-00001"), "canonical");
        let q = tag(&tag(&meta, "sa", ""), "sc", "");
        assert_eq!(
            (score(&q["pit-00001"]), state_of(&q, "pit-00001")),
            (1.35, "quorum")
        );
        let one = tag(&tag(&meta, "sa", "test_pass"), "sa", "");
        assert_eq!(state_of(&one, "pit-00001"), "scout");
        assert!(injectable("canonical") && !injectable("scout") && !injectable("retired"));
        let legacy = tag(&MetaMap::new(), "sa", "");
        assert_eq!(
            (state_of(&legacy, "pit-00001"), score(&legacy["pit-00001"])),
            ("canonical", 1.0)
        );
    }

    #[test]
    fn test_apply_with_lock_records_scout_then_retired_without_id_reuse() {
        let vault = std::env::temp_dir().join(format!("hive-quorum-apply-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&vault);
        // ADR 0011 decision 7: ADDs cite a commit sha now (an unsourced ADD is rejected)
        let sha = commit_ref_in(&vault);
        let add = |c: &str| {
            crate::ace::parse_delta(&format!(
                r#"{{"add":[{{"section":"pitfalls","content":"{c}","failure_ref":"{sha}"}}]}}"#
            ))
            .unwrap()
        };
        let ledger = vault.join("ledger.jsonl");
        crate::ace::apply_with_lock(
            &vault,
            &ledger,
            "demo",
            &add("first scout lesson about tokenizer"),
        )
        .unwrap();
        let mf = meta_path(&crate::ace::scope_path(&vault, "demo").unwrap());
        let m = crate::quorum::load(&mf);
        let (id, rec) = m.iter().next().unwrap();
        assert_eq!(rec.state, "scout");
        let id = id.clone();
        let tag = crate::ace::parse_delta(&format!(r#"{{"tag":[{{"id":"{id}","harmful":9}}]}}"#))
            .unwrap();
        crate::ace::apply_with_lock(&vault, &ledger, "demo", &tag).unwrap();
        assert_eq!(state_of(&crate::quorum::load(&mf), &id), "retired");
        crate::ace::apply_with_lock(
            &vault,
            &ledger,
            "demo",
            &add("another unrelated graph cache rule"),
        )
        .unwrap();
        let m = crate::quorum::load(&mf);
        assert_eq!(m.len(), 2, "second ADD got a fresh id: {m:?}");
        let _ = std::fs::remove_dir_all(&vault);
    }

    /// ADR 0011 decision 9: an ADD restating a bullet of another section (same polarity, >= 2 shared anchors)
    /// is rejected naming it; opposite polarity is a QUOR-04 conflict, not a duplicate, and is added.
    #[test]
    fn test_cross_section_duplicate_is_rejected_naming_the_existing_id() {
        let vault = std::env::temp_dir().join(format!("hive-ace-dup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&vault);
        std::fs::create_dir_all(vault.join("_meta")).unwrap();
        std::fs::write(
            vault.join("_meta").join("playbook.md"),
            "## strategies\n- [str-00001] seen=1 helpful=0 harmful=0 :: rebuild with `hive index` before `hive_search` after a pull\n\
             ## commands\n- [cmd-00001] seen=1 helpful=0 harmful=0 :: run `cargo test` with --target-dir set\n",
        )
        .unwrap();
        let ledger = vault.join("ledger.jsonl");
        let sha = commit_ref_in(&vault);
        let add = |sec: &str, c: &str| {
            parse_delta(&format!(
                r#"{{"add":[{{"section":"{sec}","content":"{c}","failure_ref":"{sha}"}}]}}"#
            ))
            .unwrap()
        };
        let err = apply_with_lock(
            &vault,
            &ledger,
            "global",
            &add(
                "commands",
                "call `hive_search` only after `hive index` finished",
            ),
        )
        .unwrap_err();
        assert!(
            err.contains("duplicates str-00001 (strategies), same polarity, shares `hive index`, `hive_search`"),
            "{err}"
        );
        assert!(err.contains("TAG str-00001 helpful"), "{err}");
        // opposite polarity: a conflict for QUOR-04 to report, not a duplicate
        apply_with_lock(
            &vault,
            &ledger,
            "global",
            &add(
                "pitfalls",
                "never call `hive_search` before `hive index` finished",
            ),
        )
        .unwrap();
        // one shared anchor is not enough
        apply_with_lock(
            &vault,
            &ledger,
            "global",
            &add("pitfalls", "`hive index` is slow on a cold disk"),
        )
        .unwrap();
        assert_eq!(super::load(&vault, "global").unwrap()["pitfalls"].len(), 2);
        let _ = std::fs::remove_dir_all(&vault);
    }

    /// ADDs are checked after the delta's REMOVEs, as `apply_reserving` runs them: removing a bullet and adding
    /// its near-duplicate needs a failure_ref (it mints a new bullet), and a rewrite that shares the removed
    /// bullet's anchors is not a duplicate of it.
    #[test]
    fn test_add_checks_see_the_delta_removes() {
        let vault = std::env::temp_dir().join(format!("hive-ace-rm-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&vault);
        std::fs::create_dir_all(vault.join("_meta")).unwrap();
        std::fs::write(
            vault.join("_meta").join("playbook.md"),
            "## strategies\n- [str-00001] seen=1 helpful=0 harmful=0 :: rebuild with `hive index` before `hive_search` after a pull\n",
        )
        .unwrap();
        let ledger = vault.join("ledger.jsonl");
        let near_dup = r#"{"remove":["str-00001"],"add":[{"section":"strategies","content":"rebuild with `hive index` before `hive_search` after every pull"}]}"#;
        let err = apply_with_lock(&vault, &ledger, "global", &parse_delta(near_dup).unwrap())
            .unwrap_err();
        assert!(
            err.contains("ADD rejected (strategies:") && err.contains("failure_ref \"\""),
            "{err}"
        );
        let sha = commit_ref_in(&vault);
        let rewrite = format!(
            r#"{{"remove":["str-00001"],"add":[{{"section":"commands","content":"run `hive index` once, then `hive_search` stays fresh","failure_ref":"{sha}"}}]}}"#
        );
        apply_with_lock(&vault, &ledger, "global", &parse_delta(&rewrite).unwrap()).unwrap();
        let s = super::load(&vault, "global").unwrap();
        assert!(s["strategies"].is_empty());
        assert_eq!(s["commands"][0].id, "cmd-00001");
        let _ = std::fs::remove_dir_all(&vault);
    }

    /// A near-duplicate ADD is checked like a new one: an unsourced, weak, invented, `err:` or session ref is
    /// refused and reinforces nothing; only a commit sha that exists reinforces the bullet. A failing testcache
    /// session is credit only, never a source.
    #[test]
    fn test_near_duplicate_add_needs_a_strict_source() {
        let vault = std::env::temp_dir().join(format!("hive-ace-neardup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&vault);
        std::fs::create_dir_all(vault.join("_meta")).unwrap();
        let book = vault.join("_meta").join("playbook.md");
        std::fs::write(
            &book,
            "## pitfalls\n- [pit-00001] seen=1 helpful=0 harmful=0 :: graph cache goes stale after a rebase\n",
        )
        .unwrap();
        let ledger = vault.join("ledger.jsonl");
        crate::ledger::record_outcome(
            &ledger,
            "global",
            "exit_code=1;reward=-1",
            "s-red",
            "abc",
            "testcache",
            "",
        );
        let near_dup = |r: &str| {
            parse_delta(&format!(
                r#"{{"add":[{{"section":"pitfalls","content":"graph cache goes stale after a git rebase","failure_ref":"{r}"}}]}}"#
            ))
            .unwrap()
        };
        let before = std::fs::read(&book).unwrap();
        for r in [
            "",
            "PR#8",
            "ENOENT",
            "session:s-green",
            "session:s-red",
            "err:9f2c1d0e4a7b",
        ] {
            let err = apply_with_lock(&vault, &ledger, "global", &near_dup(r)).unwrap_err();
            assert!(
                err.contains(
                    "ADD rejected (pitfalls: \"graph cache goes stale after a git rebase\")"
                ) && err.contains("only a commit sha is accepted as a lesson source"),
                "{r}: {err}"
            );
            assert_eq!(
                std::fs::read(&book).unwrap(),
                before,
                "{r}: nothing was reinforced"
            );
        }
        let sha = commit_ref_in(&vault);
        apply_with_lock(&vault, &ledger, "global", &near_dup(&sha)).unwrap();
        assert_eq!(
            super::load(&vault, "global").unwrap()["pitfalls"][0].seen,
            2
        );
        let _ = std::fs::remove_dir_all(&vault);
    }

    /// ADR 0011 decision 7: an ADD with no (or a weak) failure_ref fails the whole delta with a message naming
    /// the one accepted form, a commit sha. A failing session, even one `score-run` recorded, is refused: it is
    /// credit only. A near-duplicate reinforces only with a commit sha.
    #[test]
    fn test_unsourced_add_is_rejected_and_nothing_is_applied() {
        let vault = std::env::temp_dir().join(format!("hive-ace-unsourced-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&vault);
        std::fs::create_dir_all(vault.join("_meta")).unwrap();
        let book = vault.join("_meta").join("playbook.md");
        std::fs::write(&book, "## pitfalls\n- [pit-00001] seen=1 helpful=0 harmful=0 :: graph cache goes stale after a rebase\n").unwrap();
        let ledger = vault.join("ledger.jsonl");
        let red = "exit_code=1;reward=-1";
        crate::ledger::record_outcome(&ledger, "global", red, "s-red", "abc", "testcache", "");
        crate::ledger::record_outcome(&ledger, "global", red, "s-hook", "abc", "hook", "");
        crate::ledger::record_outcome(&ledger, "global", red, "s-pre", "abc", "pre-commit", "");
        crate::ledger::record_outcome(&ledger, "global", red, "s-self", "abc", "manual", "");
        let delta = |r: &str, c: &str| {
            parse_delta(&format!(
                r#"{{"add":[{{"section":"commands","content":"{c}","failure_ref":"{r}"}}],"tag":[{{"id":"pit-00001","helpful":1}}]}}"#
            ))
            .unwrap()
        };
        let before = std::fs::read(&book).unwrap();
        // every non-commit ref is refused, failing sessions of any kind included (credit only, never a source);
        // also an invented sha (not in the vault repo) and all-zero and date-like digits
        for r in [
            "",
            "PR#8",
            "session:s-green",
            "session:s-red",
            "session:s-self",
            "session:s-hook",
            "session:s-pre",
            "commit:0000000",
            "20261202",
            "commit:1234567",
            "err:9f2c1d0e",
            "err:9f2c1d0e4a7b",
            "ERR:9f2c1d0e4a7b",
        ] {
            let err = apply_with_lock(
                &vault,
                &ledger,
                "global",
                &delta(r, "run hive index before search"),
            )
            .unwrap_err();
            assert!(
                err.contains("ADD rejected (commands: \"run hive index before search\")"),
                "{r}: {err}"
            );
            assert!(
                err.contains("only a commit sha is accepted")
                    || err.contains("could not be verified"),
                "{r}: {err}"
            );
            assert!(err.contains("nothing was applied"), "{err}");
            assert_eq!(
                std::fs::read(&book).unwrap(),
                before,
                "the tag was not applied either"
            );
        }
        let err = apply_with_lock(&vault, &ledger, "global", &delta("PR#8", "x")).unwrap_err();
        assert!(err.contains("only a commit sha is accepted"), "{err}");
        assert!(err.contains("hive ledger score-run"), "{err}");
        let err =
            apply_with_lock(&vault, &ledger, "global", &delta("commit:1234567", "x")).unwrap_err();
        assert!(
            err.contains("commit 1234567 could not be verified"),
            "{err}"
        );
        let err =
            apply_with_lock(&vault, &ledger, "global", &delta("session:s-self", "x")).unwrap_err();
        assert!(err.contains("counts as credit only"), "{err}");
        // every err: ref is refused, in any case; a near-duplicate ADD is checked too
        for r in ["err:9f2c1d0e4a7b", "ERR:9f2c1d0e4a7b"] {
            let err = apply_with_lock(
                &vault,
                &ledger,
                "global",
                &delta(r, "err lesson about levers"),
            )
            .unwrap_err();
            assert!(err.contains("only a commit sha is accepted"), "{r}: {err}");
        }
        let near_duplicate = parse_delta(
            r#"{"add":[{"section":"pitfalls","content":"graph cache goes stale after a git rebase","failure_ref":"err:9f2c1d0e4a7b"}]}"#,
        )
        .unwrap();
        let err = apply_with_lock(&vault, &ledger, "global", &near_duplicate).unwrap_err();
        assert!(err.contains("only a commit sha is accepted"), "{err}");
        let sha = commit_ref_in(&vault);
        apply_with_lock(
            &vault,
            &ledger,
            "global",
            &delta(&sha, "commit lesson about vault paths"),
        )
        .unwrap();
        let s = super::load(&vault, "global").unwrap();
        assert_eq!(s["commands"].len(), 1);
        // the failing session of a testcache run is credit only: it cannot reinforce a bullet or add a lesson
        let refused = apply_with_lock(&vault, &ledger, "global", &parse_delta(
            r#"{"add":[{"section":"pitfalls","content":"graph cache goes stale after a git rebase","failure_ref":"session:s-red"}]}"#).unwrap()).unwrap_err();
        assert!(
            refused.contains("only a commit sha is accepted"),
            "{refused}"
        );
        let refused = apply_with_lock(
            &vault,
            &ledger,
            "global",
            &delta("session:s-red", "run hive index before search"),
        )
        .unwrap_err();
        assert!(
            refused.contains("only a commit sha is accepted"),
            "{refused}"
        );
        // a near-duplicate of an existing bullet reinforces it when it cites a commit sha
        apply_with_lock(&vault, &ledger, "global", &parse_delta(&format!(
            r#"{{"add":[{{"section":"pitfalls","content":"graph cache goes stale after a git rebase","failure_ref":"{sha}"}}]}}"#)).unwrap()).unwrap();
        let s = super::load(&vault, "global").unwrap();
        assert_eq!(s["commands"].len(), 1);
        assert_eq!(
            s["pitfalls"][0].seen, 2,
            "the near-duplicate reinforced it; the applied tags did not raise it past that"
        );
        let _ = std::fs::remove_dir_all(&vault);
    }

    /// The hive-ace skill states the source rule the code enforces: the exact refusal text, the credit-only
    /// status of failing runs, and no session or err: source left in its guidance.
    #[test]
    fn test_skill_states_the_source_rule_the_code_enforces() {
        let skill = include_str!("../skills/hive-ace/SKILL.md");
        let refusal = format!("failure_ref \"<ref>\": {SOURCE_REFUSED}");
        assert!(skill.contains(&refusal), "the skill quotes the refusal");
        assert!(
            skill.contains("credit only"),
            "failing runs are credit only"
        );
        for stale in [
            "session:<id>` of a session the ledger shows failing",
            "err: refs are not accepted",
            "(a) or (b)",
            "ledger errors",
        ] {
            assert!(!skill.contains(stale), "stale guidance: {stale}");
        }
    }

    use super::*;

    #[test]
    fn test_secret_detection() {
        assert!(is_secret(
            "sk-ant-api03-abcdefghijklmnopqrstuvwxyz123456789"
        ));
        assert!(is_secret("ghp_123456789012345678901234567890123456"));
        assert!(!is_secret("use cargo test to run unit tests"));
    }

    #[test]
    fn test_parse_delta_accepts_skill_format_and_rejects_unknown() {
        let skill = r#"{"operations":[{"type":"ADD","section":"pitfalls","content":"x"}],
                        "bullet_tags":[{"id":"cmd-00003","tag":"helpful"},{"id":"pit-00001","tag":"neutral"}]}"#;
        let ops = parse_delta(skill).unwrap();
        assert_eq!(ops.add.as_ref().unwrap().len(), 1);
        let tags = ops.tag.unwrap();
        assert_eq!(
            (tags.len(), tags[0].id.as_str(), tags[0].helpful),
            (1, "cmd-00003", Some(1))
        );

        let native =
            r#"{"add":[{"section":"commands","content":"y"}],"tag":[{"id":"a","harmful":1}]}"#;
        let ops = parse_delta(native).unwrap();
        assert_eq!(ops.add.unwrap()[0].section, "commands");
        assert_eq!(ops.tag.unwrap()[0].harmful, Some(1));
        let neg = r#"{"tag":[{"id":"a","helpful":-3,"harmful":0,"undo":true}]}"#;
        let t = &parse_delta(neg).unwrap().tag.unwrap()[0];
        assert_eq!(
            (t.helpful, t.harmful, t.undo),
            (None, None, false),
            "no decrement"
        );

        assert!(parse_delta(r#"{"adds":[]}"#).is_err());
        assert!(parse_delta(r#"{"operations":[{"type":"DELETE"}]}"#).is_err());
    }

    /// ADR 0011 decision 8: over the cap, the least valuable existing bullets go, by (state, score, net, age,
    /// id); this apply's ADD stays; lines keep their place. Property: the same playbook built into HashMaps in
    /// different insertion orders (and hash seeds) renders identical bytes.
    #[test]
    fn test_cap_eviction_is_value_ordered_and_order_independent() {
        let bullet = |id: String, helpful: i64| Bullet {
            content: format!("lesson {id} about topic {}", id.replace('-', " ")),
            id,
            seen: 1,
            updated: Some("2026-11-01".into()),
            explicit_updated: None,
            helpful,
            harmful: 0,
        };
        let book: Vec<(String, Vec<Bullet>)> = SECTIONS
            .iter()
            .map(|&(name, prefix)| {
                let n = if name == "strategies" { 22 } else { 20 };
                let helpful = i64::from(name == "pitfalls");
                let bs = (1..=n)
                    .map(|i| bullet(format!("{prefix}-{i:05}"), helpful))
                    .collect();
                (name.to_string(), bs)
            })
            .collect();
        let meta: crate::quorum::MetaMap = serde_json::from_str::<Vec<crate::quorum::Meta>>(
            r#"[{"id":"con-00001","state":"scout","origin_session":"s","origin_agent":"a","origin_ts":5,"failure_ref":"commit:448a90f","evidence":[]},
                {"id":"con-00002","state":"quorum","origin_session":"s","origin_agent":"a","origin_ts":5,"evidence":[]}]"#,
        )
        .unwrap()
        .into_iter()
        .map(|m| (m.id.clone(), m))
        .collect();
        let ops = parse_delta(
            r#"{"add":[{"section":"strategies","content":"fresh rule for widget caches"}]}"#,
        )
        .unwrap();
        let run = |reverse: bool| {
            let mut s: HashMap<String, Vec<Bullet>> = HashMap::new();
            let order: Vec<&(String, Vec<Bullet>)> = if reverse {
                book.iter().rev().collect()
            } else {
                book.iter().collect()
            };
            for (k, v) in order {
                s.insert(k.clone(), v.clone());
            }
            apply_reserving(&mut s, &ops, &meta, &mut Vec::new(), &mut BTreeMap::new()).unwrap();
            (render("global", &s, "2026-12-01"), s)
        };
        let (bytes, s) = run(false);
        for i in 0..6 {
            assert_eq!(run(i % 2 == 0).0, bytes, "render depends on HashMap order");
        }
        let ids: HashSet<&str> = s.values().flatten().map(|b| b.id.as_str()).collect();
        assert_eq!(ids.len(), MAX_BULLETS);
        for gone in ["con-00001", "con-00002", "cmd-00001"] {
            assert!(
                !ids.contains(gone),
                "{gone}: scout, then quorum, then oldest canonical"
            );
        }
        assert!(ids.contains("str-00023"), "this apply's ADD stays");
        assert!(ids.contains("pit-00001"), "net +1 outranks net 0");
        assert_eq!(
            s["conventions"][0].id, "con-00003",
            "kept lines stay in place"
        );
        assert_eq!(s["strategies"].last().unwrap().id, "str-00023");
    }

    #[test]
    fn test_apply_and_deduplication() {
        let mut sections: HashMap<String, Vec<Bullet>> = HashMap::new();
        for &(name, _) in SECTIONS {
            sections.insert(name.to_string(), Vec::new());
        }

        let ops = DeltaOps {
            add: Some(vec![AddOp {
                section: "strategies".to_string(),
                content: "Always check memory before refactoring".to_string(),
                failure_ref: None,
            }]),
            tag: None,
            remove: None,
        };

        apply(&mut sections, &ops).unwrap();
        assert_eq!(sections["strategies"].len(), 1);
        assert_eq!(sections["strategies"][0].id, "str-00001");

        // Add near-duplicate -> reinforces existing
        let dup_ops = DeltaOps {
            add: Some(vec![AddOp {
                section: "strategies".to_string(),
                content: "Always check memory before any refactoring".to_string(),
                failure_ref: None,
            }]),
            tag: None,
            remove: None,
        };
        apply(&mut sections, &dup_ops).unwrap();
        assert_eq!(sections["strategies"].len(), 1);
        assert_eq!(sections["strategies"][0].seen, 2);
        assert_eq!(sections["strategies"][0].helpful, 0);
    }

    /// `dir` made a git repo with one empty commit; returns the full sha of that commit. The message names the
    /// folder, so two repos made in the same second still get different shas.
    fn init_repo(dir: &std::path::Path) -> String {
        std::fs::create_dir_all(dir).unwrap();
        let message = format!("init {}", dir.display());
        let git = |args: &[&str]| {
            let out = std::process::Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(args)
                .output()
                .unwrap();
            assert!(out.status.success(), "git {args:?}: {out:?}");
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        git(&["init", "-q"]);
        git(&[
            "-c",
            "user.name=hive",
            "-c",
            "user.email=hive@test",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            message.as_str(),
        ]);
        git(&["rev-parse", "HEAD"])
    }

    /// An empty temp folder for one commit_found case.
    fn fresh_base(case: &str) -> std::path::PathBuf {
        let base =
            std::env::temp_dir().join(format!("hive-ace-commit-{case}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    /// A commit counts only in the vault's own repo or the scope's project repo: a repo that merely encloses
    /// the vault does not (a).
    #[test]
    fn test_commit_of_a_repo_enclosing_the_vault_is_refused() {
        let base = fresh_base("enclosing");
        let outer = base.join("outer");
        let sha = init_repo(&outer);
        let vault = outer.join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let projects = base.join("projects");
        std::fs::create_dir_all(&projects).unwrap();
        let err = commit_found(&vault, &projects, "global", &sha).unwrap_err();
        assert!(
            err.contains("not in a repo owned by the vault or project"),
            "{err}"
        );
        assert!(err.contains("is not the root of a git repo"), "{err}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// The vault's own repo counts for every scope (b).
    #[test]
    fn test_commit_of_the_vault_repo_is_accepted() {
        let base = fresh_base("vault");
        let vault = base.join("vault");
        let sha = init_repo(&vault);
        let projects = base.join("projects");
        std::fs::create_dir_all(&projects).unwrap();
        assert_eq!(commit_found(&vault, &projects, "global", &sha), Ok(()));
        assert_eq!(commit_found(&vault, &projects, "beta", &sha), Ok(()));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// The project repo counts for its own scope only (c): another scope has no such repo.
    #[test]
    fn test_commit_of_the_scope_project_repo_is_accepted_for_that_scope_only() {
        let base = fresh_base("project");
        let vault = base.join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let projects = base.join("projects");
        let sha = init_repo(&projects.join("alpha"));
        assert_eq!(commit_found(&vault, &projects, "alpha", &sha), Ok(()));
        let err = commit_found(&vault, &projects, "beta", &sha).unwrap_err();
        assert!(err.contains("no folder for scope beta"), "{err}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A commit of a repo that is neither the vault nor the scope's project is refused for every scope (d).
    #[test]
    fn test_commit_of_an_unrelated_repo_is_refused() {
        let base = fresh_base("unrelated");
        let vault = base.join("vault");
        init_repo(&vault);
        let other = init_repo(&base.join("unrelated"));
        let projects = base.join("projects");
        init_repo(&projects.join("alpha"));
        for scope in ["global", "alpha", "beta"] {
            let err = commit_found(&vault, &projects, scope, &other).unwrap_err();
            assert!(err.contains("could not be verified"), "{scope}: {err}");
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A linked worktree shares its repo's object store, so it is not a repo root of its own: refused. The main
    /// checkout of the same repo still counts.
    #[test]
    fn test_linked_worktree_is_not_a_repo_root() {
        let base = fresh_base("linked");
        let main = base.join("main");
        init_repo(&main);
        let linked = base.join("linked");
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&main)
            .args(["worktree", "add", "-q", "--detach"])
            .arg(&linked)
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
        assert!(repo_root(&main).is_ok());
        let err = repo_root(&linked).unwrap_err();
        assert!(err.contains("linked worktree"), "{err}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// A lookup that does not finish in time is an error that names the timeout, never a silent pass.
    #[test]
    fn test_repo_root_timeout_is_an_error() {
        let base = fresh_base("timeout");
        let dir = base.join("repo");
        init_repo(&dir);
        let err = repo_root_within(&dir, std::time::Duration::ZERO).unwrap_err();
        assert!(err.contains("timed out"), "{err}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// An invented sha and an uppercase sha are refused, though git would resolve the uppercase one (e).
    #[test]
    fn test_invented_and_uppercase_shas_are_refused() {
        let base = fresh_base("shas");
        let vault = base.join("vault");
        let sha = init_repo(&vault);
        let upper = sha.to_uppercase();
        let projects = base.join("projects");
        std::fs::create_dir_all(&projects).unwrap();
        for bad in [
            "1234567",
            "1111111111111111111111111111111111111111",
            upper.as_str(),
        ] {
            let err = commit_found(&vault, &projects, "global", bad).unwrap_err();
            assert!(err.contains("could not be verified"), "{bad}: {err}");
        }
        assert_eq!(commit_found(&vault, &projects, "global", &sha), Ok(()));
        let _ = std::fs::remove_dir_all(&base);
    }
}
