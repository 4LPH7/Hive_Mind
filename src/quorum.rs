//! Quorum states for playbook bullets (v2.7.0, QUOR-01 + PROV-04); preserves the sidecar format.
//! State and origin live in a sidecar `playbook.meta.jsonl` next to each `playbook.md`, one compact JSON line
//! per bullet id ever issued. The playbook line format is unchanged. A bullet with no entry is a `scout`: nothing says
//! it was ever proven, and its record may have been lost. `hive ace approve` records the lessons of a playbook older
//! than 2.7 as canonical, once. Pruned bullets stay as `retired`, so their ids are never reissued.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const STATES: [&str; 4] = ["scout", "quorum", "canonical", "retired"];
pub const DEFAULT_STATE: &str = "scout";

/// QUOR-02: per-session weight; a session counts once, at its strongest kind (same-session repeat adds 0).
/// QUOR-06: `verify` = a different agent in a different session checked the lesson and left an evidence
/// artifact (recorded as its sha256); without both it never counts.
pub const WEIGHTS: [(&str, f64); 4] = [
    ("verify", 1.5),
    ("test_pass", 1.0),
    ("confirm", 1.0),
    ("self_tag", 0.35),
];

/// A verify needs a sha256 artifact, a non-anonymous session other than the origin's, and a different agent.
fn valid_evidence(e: &Evidence, origin_session: &str, origin_agent: &str) -> bool {
    if weight(&e.kind).is_none() || e.session.is_empty() {
        return false;
    }
    if e.kind != "verify" {
        return true;
    }
    let sha_ok = e.artifact.as_deref().is_some_and(|a| {
        a.len() == 64 && a.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
    });
    sha_ok
        && e.session != origin_session
        && e.session != ANONYMOUS
        && !e.agent.is_empty()
        && e.agent != origin_agent
}

/// QUOR-03: canonical at score >= PROMOTE_SCORE from >= PROMOTE_SESSIONS sessions; >= 2 sessions below it = quorum.
pub const PROMOTE_SCORE: f64 = 1.5;
pub const PROMOTE_SESSIONS: usize = 2;
pub const INJECT_QUORUM_ENV: &str = "HIVE_INJECT_QUORUM";
pub const ANONYMOUS: &str = "anonymous";

/// scout -> quorum (>= 2 sessions) -> canonical (and score >= gate: 1.5 unless a QUOR-04 conflict raises it).
/// Never demotes here; retired and canonical stay.
pub fn promote(rec: &mut Meta, gate: f64) {
    let earned = earned(rec, gate);
    if matches!(rec.state.as_str(), "scout" | "quorum") && earned != "scout" {
        rec.state = earned.into();
    }
}

/// The state the evidence of `rec` earns by itself.
pub fn earned(rec: &Meta, gate: f64) -> &'static str {
    if sessions(rec).len() < PROMOTE_SESSIONS || unsourced(rec) {
        "scout"
    } else if score(rec) >= gate {
        "canonical"
    } else {
        "quorum"
    }
}

/// Exploit slots: only canonical bullets; quorum too when HIVE_INJECT_QUORUM=1. Sourced scouts and quorum
/// bullets reach agents through the explore slots and any slot canonical ones leave free (ADR 0011 decision 5,
/// replacing QUOR-03's "never"), labelled UNVERIFIED.
pub fn injectable(state: &str) -> bool {
    state == "canonical"
        || (state == "quorum"
            && matches!(
                std::env::var(INJECT_QUORUM_ENV).as_deref(),
                Ok("1") | Ok("true")
            ))
}

fn weight(kind: &str) -> Option<f64> {
    WEIGHTS.iter().find(|(k, _)| *k == kind).map(|(_, w)| *w)
}

/// Field order is the wire order; preserve it for sidecar compatibility.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Evidence {
    pub session: String,
    #[serde(default)]
    pub agent: String,
    pub kind: String,
    /// QUOR-06: sha256 of the verification artifact; only on `verify` evidence
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artifact: Option<String>,
    /// ADR 0011 decision 6: when it was recorded (unix seconds); None on evidence recorded before, which
    /// keeps its line byte-identical and counts as "before the deploy marker"
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ts: Option<i64>,
    /// The HEAD a sourced `test_pass` was earned at: one entry per (session, HEAD), so a green at another HEAD
    /// keeps its own entry. None on every other kind and on evidence recorded before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
}

/// Field order is the wire order; preserve it for sidecar compatibility.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Meta {
    pub id: String,
    pub state: String,
    #[serde(default)]
    pub origin_session: String,
    #[serde(default)]
    pub origin_agent: String,
    /// GOV-01: when the bullet was proposed (0 = unknown / legacy), so --agent --since rules can match it
    #[serde(default)]
    pub origin_ts: i64,
    /// RATCHET-01: None on legacy records (no restriction), "" on an unsourced scout (weight 0)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_ref: Option<String>,
    #[serde(default)]
    pub evidence: Vec<Evidence>,
}

impl Meta {
    /// The record of a bullet that had none.
    pub fn unrecorded(id: &str) -> Self {
        Meta {
            id: id.into(),
            state: DEFAULT_STATE.into(),
            origin_session: String::new(),
            origin_agent: String::new(),
            origin_ts: 0,
            failure_ref: None,
            evidence: Vec::new(),
        }
    }

    /// Nobody can say where this lesson came from: it never had a record or lost it, and has proven nothing since.
    pub fn unknown(&self) -> bool {
        self.state == DEFAULT_STATE && self.origin_session.is_empty()
    }
}

/// A helpful TAG turned into evidence: `hint` is `test_pass` from `ledger score`, else empty.
#[derive(Debug, Clone)]
pub struct Tag {
    pub id: String,
    pub session: String,
    pub agent: String,
    pub hint: String,
    /// when the evidence happened (unix seconds): the ledger row it comes from when there is one, so the same
    /// ledger gives the same sidecar bytes; None stamps the time of the apply
    pub ts: Option<i64>,
    /// HEAD the credit was earned at; set for a sourced `test_pass` (see `Evidence::head`).
    pub head: Option<String>,
}

pub type MetaMap = BTreeMap<String, Meta>;

pub fn meta_path(playbook: &Path) -> PathBuf {
    let stem = playbook.file_stem().unwrap_or_default().to_string_lossy();
    playbook.with_file_name(format!("{stem}.meta.jsonl"))
}

/// The records of a playbook, empty when it has none yet.
pub fn load(path: &Path) -> Result<MetaMap, String> {
    let text = crate::vault_files::read_optional(path)?;
    parse(path, &text.unwrap_or_default())
}

/// The records in `text`. A damaged line, an unknown state or a second record for one bullet is an error; unknown
/// evidence kinds are dropped.
pub fn parse(path: &Path, text: &str) -> Result<MetaMap, String> {
    let problem = |m: &Meta| {
        if !crate::ledger::is_bullet_id(&m.id) {
            Some("a record needs the id of a lesson")
        } else if !STATES.contains(&m.state.as_str()) {
            Some("unknown state")
        } else {
            None
        }
    };
    let mut out = MetaMap::new();
    for mut m in crate::vault_files::rows(path, text, problem)? {
        let (os, oa) = (m.origin_session.clone(), m.origin_agent.clone());
        m.evidence.retain(|e| valid_evidence(e, &os, &oa));
        if let Some(twice) = out.insert(m.id.clone(), m) {
            return Err(format!(
                "{} has two records for {}. Delete the one that is out of date; if there are two lessons with that id, \
                 give one of them and its record a new id",
                path.display(),
                twice.id
            ));
        }
    }
    Ok(out)
}

pub fn save(path: &Path, meta: &MetaMap) -> Result<(), String> {
    let mut out = String::new();
    for m in meta.values() {
        out.push_str(&serde_json::to_string(m).map_err(|e| e.to_string())?);
        out.push('\n');
    }
    let tmp = path.with_extension("jsonl.tmp");
    std::fs::write(&tmp, out).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn state_of<'a>(meta: &'a MetaMap, id: &str) -> &'a str {
    meta.get(id)
        .map(|m| m.state.as_str())
        .unwrap_or(DEFAULT_STATE)
}

/// Added ids become scouts with origin; pruned ids become retired; others untouched.
pub fn reconcile(
    meta: &MetaMap,
    added: &[String],
    pruned: &[String],
    session: &str,
    agent: &str,
    now: i64,
) -> MetaMap {
    let mut out = meta.clone();
    for id in added {
        out.insert(
            id.clone(),
            Meta {
                id: id.clone(),
                state: "scout".into(),
                origin_session: session.into(),
                origin_agent: agent.into(),
                origin_ts: now,
                failure_ref: None,
                evidence: Vec::new(),
            },
        );
    }
    for id in pruned {
        let mut m = out.get(id).cloned().unwrap_or_else(|| Meta::unrecorded(id));
        m.state = "retired".into();
        out.insert(id.clone(), m);
    }
    out
}

/// QUOR-02: record helpful tags. `test_pass` keeps its kind; otherwise the origin session tagging its own
/// bullet is `self_tag`, any other session `confirm`. A (session, kind) pair is recorded once, except a sourced
/// `test_pass`: once per outcome ts, so the same session green at two HEADs keeps both entries.
pub fn add_evidence(meta: &MetaMap, tags: &[Tag], gates: &BTreeMap<String, f64>) -> MetaMap {
    let now = chrono::Utc::now().timestamp();
    let mut out = meta.clone();
    for t in tags {
        let rec = out
            .entry(t.id.clone())
            .or_insert_with(|| Meta::unrecorded(&t.id));
        // anonymous per-process id: changes every CLI call, so it proves no independent session.
        // All of it shares one bucket and earns self-tag weight at most.
        let anonymous = crate::ledger::is_anonymous(&t.session);
        let session = if anonymous {
            ANONYMOUS.to_string()
        } else {
            t.session.clone()
        };
        let kind = if anonymous {
            "self_tag"
        } else if t.hint == "test_pass" {
            "test_pass"
        } else if t.session == rec.origin_session {
            "self_tag"
        } else {
            "confirm"
        };
        let head = if kind == "test_pass" {
            t.head.clone()
        } else {
            None
        };
        let mut entry = Evidence {
            session: session.clone(),
            agent: t.agent.clone(),
            kind: kind.into(),
            artifact: None,
            ts: Some(t.ts.unwrap_or(now)),
            head,
        };
        // QUOR-06: a `verify:<sha256>` hint (set only by `hive verify`) counts as verify when valid,
        // otherwise as the plain kind above
        if let Some(sha) = t.hint.strip_prefix("verify:") {
            let candidate = Evidence {
                kind: "verify".into(),
                artifact: Some(sha.to_string()),
                ..entry.clone()
            };
            if valid_evidence(&candidate, &rec.origin_session, &rec.origin_agent) {
                entry = candidate;
            }
        }
        // a sourced `test_pass` is kept once per HEAD, so a green at another HEAD keeps its own entry; a tag
        // without a HEAD keeps the old once-per-session rule
        let recorded = rec.evidence.iter().any(|e| {
            e.session == session
                && e.kind == entry.kind
                && (entry.head.is_none() || e.head == entry.head)
        });
        if !recorded {
            rec.evidence.push(entry);
        }
        promote(rec, *gates.get(&t.id).unwrap_or(&PROMOTE_SCORE));
    }
    out
}

/// Evidence to drop: (bullet id, session, kind, HEAD).
pub type EvidenceDrop = (String, String, String, String);

/// Remove the evidence entry of each undone credit: the one for its own (session, kind, HEAD), so a green
/// at another HEAD stays. `stale_since` then falls back to what is left. A promotion that evidence caused
/// stays (`promote` never demotes).
pub fn drop_evidence(meta: &MetaMap, drops: &[EvidenceDrop]) -> MetaMap {
    let mut out = meta.clone();
    for (id, session, kind, head) in drops {
        if let Some(rec) = out.get_mut(id) {
            rec.evidence.retain(|e| {
                !(e.session == *session
                    && e.kind == *kind
                    && e.head.as_deref() == Some(head.as_str()))
            });
        }
    }
    out
}

pub fn sessions(rec: &Meta) -> std::collections::BTreeSet<String> {
    rec.evidence.iter().map(|e| e.session.clone()).collect()
}

/// Sum over sessions of each session's strongest evidence weight; 0 for an unsourced scout (RATCHET-01).
pub fn score(rec: &Meta) -> f64 {
    if unsourced(rec) {
        return 0.0;
    }
    let mut best: BTreeMap<&str, f64> = BTreeMap::new();
    for e in &rec.evidence {
        if let Some(w) = weight(&e.kind) {
            let slot = best.entry(e.session.as_str()).or_insert(0.0);
            *slot = slot.max(w);
        }
    }
    // `+ 0.0` turns the -0.0 an empty f64 sum yields into 0.0, so reports print "0" like Python
    (best.values().sum::<f64>() * 1e6).round() / 1e6 + 0.0
}

// ---------------------------------------------------------------- QUOR-04 conflicts
// Heuristic on purpose: a false positive only holds a promotion and adds a report line; playbook lines are
// never touched. Anchors are paths, `backticked` spans, --flags and snake_case identifiers.
const ANCHOR_RE: &str = r"`([^`]+)`|((?:[\w.-]+[/\\])+[\w.-]+|[\w-]+\.(?:rs|py|md|exe|json|jsonl|toml|sqlite|ps1|ts|js))|(--[\w-]+)|(\b[a-z]+_[a-z_]+\b)";
const NEGATIVE_RE: &str =
    r"(?i)\b(never|don'?t|do not|avoid|instead of|until|fails?|cannot|can'?t|blocks?|denied)\b";
/// One shared generic anchor (a tool name) is not a conflict: real-playbook calibration.
pub const MIN_SHARED_ANCHORS: usize = 2;
pub const CHALLENGE_MARGIN: f64 = 1.0;

static ANCHOR: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(ANCHOR_RE).unwrap());
static NEGATIVE: std::sync::LazyLock<regex::Regex> =
    std::sync::LazyLock::new(|| regex::Regex::new(NEGATIVE_RE).unwrap());

/// true when the lesson is phrased as a prohibition (never, avoid, fails, ...).
pub fn polarity(text: &str) -> bool {
    NEGATIVE.is_match(text)
}

pub fn anchors(text: &str) -> std::collections::BTreeSet<String> {
    ANCHOR
        .captures_iter(text)
        .filter_map(|c| (1..=4).find_map(|i| c.get(i)))
        .map(|m| {
            m.as_str()
                .to_lowercase()
                .trim_matches(|ch| ".,;:".contains(ch))
                .to_string()
        })
        .collect()
}

/// (a_id, b_id, sorted shared anchors) for opposite-polarity pairs in one playbook, ordered by id number.
pub type Conflict = (String, String, Vec<String>);

pub fn conflicts(bullets: &[(String, String)]) -> Vec<Conflict> {
    let num = |id: &str| {
        id.rsplit('-')
            .next()
            .and_then(|n| n.parse::<u64>().ok())
            .unwrap_or(0)
    };
    let mut ordered: Vec<&(String, String)> = bullets.iter().collect();
    ordered.sort_by(|a, b| (num(&a.0), &a.0).cmp(&(num(&b.0), &b.0)));
    let rows: Vec<_> = ordered
        .iter()
        .map(|(id, c)| (id.clone(), anchors(c), polarity(c)))
        .collect();
    let mut out = Vec::new();
    for (i, (a, aa, an)) in rows.iter().enumerate() {
        for (b, ba, bn) in &rows[i + 1..] {
            let shared: Vec<String> = aa.intersection(ba).cloned().collect();
            if an != bn && shared.len() >= MIN_SHARED_ANCHORS {
                out.push((a.clone(), b.clone(), shared));
            }
        }
    }
    out
}

fn entry(meta: &MetaMap, id: &str) -> Meta {
    meta.get(id)
        .cloned()
        .unwrap_or_else(|| Meta::unrecorded(id))
}

/// {challenger: threshold}: a non-canonical bullet contesting a canonical one needs max(1.5, incumbent + 1.0);
/// a canonical incumbent counts at least 1.5 (legacy bullets carry no evidence).
pub fn gates(meta: &MetaMap, pairs: &[Conflict]) -> BTreeMap<String, f64> {
    let mut out: BTreeMap<String, f64> = BTreeMap::new();
    for (a, b, _) in pairs {
        for (inc, ch) in [(a, b), (b, a)] {
            if state_of(meta, inc) == "canonical"
                && matches!(state_of(meta, ch), "scout" | "quorum")
            {
                let need = PROMOTE_SCORE
                    .max(score(&entry(meta, inc)).max(PROMOTE_SCORE) + CHALLENGE_MARGIN);
                let slot = out.entry(ch.clone()).or_insert(PROMOTE_SCORE);
                *slot = slot.max(need);
            }
        }
    }
    out
}

/// A challenger that just became canonical sends its canonical rival to quorum: hidden, kept, and able to
/// win back under the same rule.
pub fn displace(before: &MetaMap, after: &MetaMap, pairs: &[Conflict]) -> MetaMap {
    let mut out = after.clone();
    for (a, b, _) in pairs {
        for (inc, ch) in [(a, b), (b, a)] {
            let won = state_of(before, ch) != "canonical" && state_of(&out, ch) == "canonical";
            if won && state_of(&out, inc) == "canonical" {
                let mut m = entry(&out, inc);
                m.state = "quorum".into();
                out.insert(inc.clone(), m);
            }
        }
    }
    out
}

fn fmt_one(meta: &MetaMap, id: &str) -> String {
    format!(
        "`{id}` ({}, {})",
        state_of(meta, id),
        score(&entry(meta, id))
    )
}

/// One `## <scope>` section per playbook in _meta/_conflicts.md: ids, states, scores and anchors, no lesson
/// text. Atomic, rewritten only when the body changes, removed when empty.
pub fn write_report(
    path: &Path,
    scope: &str,
    pairs: &[Conflict],
    meta: &MetaMap,
    today: &str,
) -> Result<(), String> {
    let mut sections: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    // All scopes share this read-modify-write, even when their playbook locks differ.
    let _lock = crate::ace::PlaybookLock::acquire(path, std::time::Duration::from_secs(30))?;
    let text = crate::vault_files::read_optional(path)?.unwrap_or_default();
    {
        let body = text.split_once("\n---\n").map(|(_, b)| b).unwrap_or(&text);
        let mut current: Option<String> = None;
        for line in body.lines() {
            if let Some(name) = line.strip_prefix("## ") {
                let name = name.trim().to_string();
                sections.entry(name.clone()).or_default();
                current = Some(name);
            } else if let (Some(c), true) = (&current, line.starts_with("- ")) {
                sections.get_mut(c).unwrap().push(line.to_string());
            }
        }
    }
    let old = sections.clone();
    // Keep detector order within each priority. Compute each lesson's score only once.
    let mut labels = BTreeMap::new();
    let mut ranked = Vec::with_capacity(pairs.len());
    for (a, b, anchors) in pairs {
        for id in [a, b] {
            labels.entry(id).or_insert_with(|| fmt_one(meta, id));
        }
        let active = [a, b]
            .iter()
            .filter(|id| state_of(meta, id) == "canonical")
            .count();
        let action = match active {
            2 => "Check first. Both lessons can guide agents. Test the conflicting advice.",
            1 => "Verify the challenger against the canonical lesson before replacement.",
            _ => "Collect independent evidence before promoting either lesson.",
        };
        ranked.push((active, a, b, anchors, action));
    }
    ranked.sort_by_key(|row| std::cmp::Reverse(row.0));
    let lines: Vec<String> = ranked
        .iter()
        .map(|(_, a, b, s, action)| {
            format!(
                "- {} vs {}: {} — {action}",
                labels[a],
                labels[b],
                s.join(", ")
            )
        })
        .collect();
    if lines.is_empty() {
        sections.remove(scope);
    } else {
        sections.insert(scope.to_string(), lines);
    }
    if sections == old {
        return Ok(());
    }
    if sections.is_empty() {
        return std::fs::remove_file(path).map_err(|e| e.to_string());
    }
    let mut out: Vec<String> = [
        "---",
        "type: note",
        "project: all",
        "agent: claude",
        "status: active",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    out.push(format!("updated: {today}"));
    out.push("source: hive ace apply (QUOR-04 conflict detector)".into());
    out.push("---".into());
    out.push("# Playbook conflicts".into());
    out.push(String::new());
    out.push("> Generated by `hive ace apply` (QUOR-04). Opposite-polarity bullets sharing anchors; both are kept.".into());
    out.push("> A challenger needs incumbent score + 1.0 (incumbent counts at least 1.5) to displace it.".into());
    for (name, ls) in &sections {
        out.push(String::new());
        out.push(format!("## {name}"));
        out.extend(ls.iter().cloned());
    }
    let tmp = path.with_extension("md.tmp");
    std::fs::write(&tmp, out.join("\n") + "\n").map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- RATCHET-01 failure refs
// A lesson must cite the failure it came from: a commit sha that exists. Since ADR 0011 decision 7 an ADD
// whose ref fails `strict_source` is rejected; scouts recorded unsourced before that keep
// weight 0 and never promote until a later ADD of the same lesson cites a ref. Records written before
// RATCHET-01 have no failure_ref key and keep their old behaviour.

/// The ref when it is a plausible pointer (4-120 safe chars, no secret), else "".
pub fn valid_failure_ref(raw: &str) -> String {
    let r = raw.trim();
    let safe = |c: char| c.is_ascii_alphanumeric() || ":._/#@+-".contains(c);
    let ok = (4..=120).contains(&r.chars().count())
        && r.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && r.chars().all(safe)
        && !crate::secrets::is_secret(r);
    if ok {
        r.to_string()
    } else {
        String::new()
    }
}

/// ADR 0011 decision 7: whether `raw` may source a NEW lesson: a commit sha (`commit:<hex>` or bare hex, 7-40
/// digits) and nothing else. A `session:` ref is never a source (a failing run is credit only), an `err:` ref
/// is never one, and a weaker ref (`PR#8`) is none either: `check_adds` refuses an ADD with any of them,
/// near-duplicates included, so `cite` only ever upgrades an unsourced bullet from a commit sha.
/// All-zero and date-like (`YYYYMMDD`) hex is rejected: no real sha looks like that. A commit sha must also
/// exist in a repo (`commit_sha`, checked by the caller); this is the format check.
pub fn strict_source(raw: &str) -> bool {
    commit_sha(&valid_failure_ref(raw)).is_some()
}

/// The sha of a commit ref (`commit:<hex>` or bare hex, 7-40 digits) that passes the format check.
pub fn commit_sha(raw: &str) -> Option<&str> {
    let r = raw.trim();
    let sha = r.strip_prefix("commit:").unwrap_or(r);
    plausible_hex(sha, 7, 40).then_some(sha)
}

fn plausible_hex(s: &str, lo: usize, hi: usize) -> bool {
    let date_like = s.len() == 8 && chrono::NaiveDate::parse_from_str(s, "%Y%m%d").is_ok();
    (lo..=hi).contains(&s.len())
        && s.bytes().all(|c| c.is_ascii_hexdigit())
        && !s.bytes().all(|c| c == b'0')
        && !date_like
}

pub fn unsourced(rec: &Meta) -> bool {
    rec.failure_ref.as_deref() == Some("")
}

/// New scouts get their failure_ref ("" when none); an existing unsourced bullet gains a ref when the same
/// lesson is proposed again with one.
pub fn cite(meta: &MetaMap, refs: &BTreeMap<String, String>, added: &[String]) -> MetaMap {
    let mut out = meta.clone();
    for id in added {
        if let Some(m) = out.get_mut(id) {
            m.failure_ref = Some(refs.get(id).cloned().unwrap_or_default());
        }
    }
    for (id, r) in refs {
        if !r.is_empty() && !added.contains(id) {
            if let Some(m) = out.get_mut(id).filter(|m| unsourced(m)) {
                m.failure_ref = Some(r.clone());
            }
        }
    }
    out
}

// ---------------------------------------------------------------- ADR 0011 decision 6: exposure staleness

/// A canonical bullet shown to this many sessions since its last evidence, with none new, drops to quorum.
pub const STALE_EXPOSURES: usize = 10;

/// `YYYY-MM-DDTHH:MM:SS` (UTC) of unix seconds, the form ledger ts strings are compared in.
pub fn ts_string(secs: i64) -> String {
    chrono::DateTime::from_timestamp(secs, 0)
        .unwrap_or_default()
        .format("%Y-%m-%dT%H:%M:%S")
        .to_string()
}

/// Where a bullet's exposure count starts: the latest of the deploy marker `epoch`, its origin and its
/// newest timestamped evidence. Legacy bullets and pre-deploy evidence carry no time, so they count from
/// `epoch`: deploying never demotes on history.
pub fn stale_since(rec: Option<&Meta>, epoch: &str) -> String {
    let newest = rec
        .map(|r| {
            r.evidence
                .iter()
                .filter_map(|e| e.ts)
                .chain(std::iter::once(r.origin_ts))
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0);
    let own = ts_string(newest);
    if newest > 0 && own.as_str() > epoch {
        own
    } else {
        epoch.to_string()
    }
}

/// Live canonical bullets (`live` = ids in the playbook) that `shown_since(id, since)` sessions have seen
/// at least STALE_EXPOSURES times since `stale_since` become quorum: kept, out of the exploit slots, still
/// explorable, and promoted again by new evidence. At least `floor` canonical bullets stay: when more are
/// stale than the floor allows, the least evidenced (quorum score, then id) drop first. Returns the new map
/// and the demoted ids, sorted.
pub fn demote_stale(
    meta: &MetaMap,
    live: &[String],
    epoch: &str,
    floor: usize,
    shown_since: impl Fn(&str, &str) -> usize,
) -> (MetaMap, Vec<String>) {
    let canonical: Vec<&String> = live
        .iter()
        .filter(|id| state_of(meta, id) == "canonical")
        .collect();
    let mut stale: Vec<(f64, &String)> = canonical
        .iter()
        .filter(|id| shown_since(id, &stale_since(meta.get(**id), epoch)) >= STALE_EXPOSURES)
        .map(|id| (meta.get(*id).map(score).unwrap_or(0.0), *id))
        .collect();
    stale.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    let mut demoted: Vec<String> = stale
        .into_iter()
        .take(canonical.len().saturating_sub(floor))
        .map(|(_, id)| id.clone())
        .collect();
    demoted.sort();
    let mut out = meta.clone();
    for id in &demoted {
        out.entry(id.clone())
            .or_insert_with(|| Meta::unrecorded(id))
            .state = "quorum".into();
    }
    (out, demoted)
}

#[cfg(test)]
#[path = "quorum_tests.rs"]
mod tests;
