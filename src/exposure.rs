//! ADR 0011 decisions 5-6: how often each bullet was shown, counted from `inject`/`context` ledger rows.
//! One exposure = one session shown the bullet (repeat rows of a session count once).

use crate::scoring::{resolve_refs, Books};
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;

/// Selection reads only this many days of ledger (ADR 0011 targets use the same window).
pub const WINDOW_DAYS: i64 = 14;

/// (scope, id) -> sessions that were shown it.
pub type Counts = BTreeMap<(String, String), usize>;

/// Decision 5: selection slots reserved for exploration.
pub const EXPLORE_SLOTS: usize = 3;
/// Decision 6: a canonical bullet shown this often since its last evidence is stale.
pub use crate::quorum::STALE_EXPOSURES;

/// Decision 6: the ledger row marking when exposure staleness was deployed; counts start there.
pub const EPOCH_EVENT: &str = "exposure_epoch";

/// ts (`YYYY-MM-DDTHH:MM:SS`) of the first EPOCH_EVENT row of the ledger `text`.
pub fn epoch(text: &str) -> Option<String> {
    let needle = format!("\"event\":\"{EPOCH_EVENT}\"");
    let at = text.find(&needle)?;
    let lo = text[..at].rfind('\n').map_or(0, |i| i + 1);
    ts_prefix(&text[lo..]).map(str::to_string)
}

/// (scope, id) -> (ts, session) of every exposure row that showed it, for counting since a point in time.
pub type Shown = BTreeMap<(String, String), Vec<(String, String)>>;

pub fn exposures(rows: &[Row], books: &Books) -> Shown {
    let mut out = Shown::new();
    for r in rows
        .iter()
        .filter(|r| !crate::ledger::is_anonymous(&r.session_id))
    {
        let ts = r.ts.get(..19).unwrap_or(&r.ts).to_string();
        for raw in &r.injected_bullets {
            let keys = match crate::ledger::split_ref(raw) {
                Some((s, id)) => vec![(s.to_string(), id.to_string())],
                None => resolve_refs(raw, &r.project, books),
            };
            for k in keys {
                out.entry(k)
                    .or_default()
                    .push((ts.clone(), r.session_id.to_string()));
            }
        }
    }
    out
}

/// The `session_scored` rows of ledger `text`; only those lines are parsed.
pub fn scored_rows(text: &str) -> Vec<crate::ledger::LedgerEntry> {
    text.lines()
        .filter(|l| l.contains("\"event\":\"session_scored\""))
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

/// Distinct sessions shown (scope, id) strictly after `since`.
pub fn shown_since(shown: &Shown, scope: &str, id: &str, since: &str) -> usize {
    shown
        .get(&(scope.to_string(), id.to_string()))
        .map(|v| {
            v.iter()
                .filter(|(ts, _)| ts.as_str() > since)
                .map(|(_, s)| s.as_str())
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        })
        .unwrap_or(0)
}

fn shown_of(shown: &Counts, c: &crate::ace::Candidate) -> usize {
    shown
        .get(&(c.scope.clone(), c.bullet.id.clone()))
        .copied()
        .unwrap_or(0)
}

/// Deterministic UCB1: mean evidence per exposure plus sqrt(2 ln(N+1) / (n+1)), N = all exposures of the
/// candidates. Rarely shown bullets win until shown; evidence keeps a bullet ahead. Ties by (scope, id).
pub fn explore(
    cands: &[crate::ace::Candidate],
    shown: &Counts,
    slots: usize,
) -> Vec<crate::ace::Candidate> {
    let total: usize = cands.iter().map(|c| shown_of(shown, c)).sum();
    let ln = ((total + 1) as f64).ln();
    let mut ranked: Vec<(f64, &crate::ace::Candidate)> = cands
        .iter()
        .map(|c| {
            let n = (shown_of(shown, c) + 1) as f64;
            (c.score / n + (2.0 * ln / n).sqrt(), c)
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.0.total_cmp(&a.0)
            .then_with(|| (&a.1.scope, &a.1.bullet.id).cmp(&(&b.1.scope, &b.1.bullet.id)))
    });
    ranked
        .into_iter()
        .take(slots)
        .map(|(_, c)| c.clone())
        .collect()
}

/// The fields of an exposure row; the rest of the line is skipped by serde.
/// The fields of an exposure row, borrowed from the ledger text where no JSON escape forces a copy.
#[derive(Debug, Clone, Deserialize)]
pub struct Row<'a> {
    #[serde(borrow)]
    pub ts: Cow<'a, str>,
    #[serde(borrow)]
    pub session_id: Cow<'a, str>,
    #[serde(borrow)]
    pub project: Cow<'a, str>,
    #[serde(borrow)]
    pub injected_bullets: Vec<Cow<'a, str>>,
}

/// `YYYY-MM-DDTHH:MM:SS` of a row written by `ledger::record` (`{"ts":"...`), without parsing JSON.
fn ts_prefix(line: &str) -> Option<&str> {
    line.strip_prefix("{\"ts\":\"").and_then(|r| r.get(..19))
}

/// Bytes read from the end of the ledger per step.
const TAIL_CHUNK: u64 = 1 << 20;

/// The ledger's tail from the first whole line at or before the newest row older than `since`: the ledger is
/// append-only, so it is read backwards in TAIL_CHUNK steps and reading stops once a step starts before
/// `since`. A ledger that grows for months costs no more than its last WINDOW_DAYS. None when unreadable.
pub fn tail_since(ledger: &Path, since: &str) -> Option<Vec<u8>> {
    tail_since_by(ledger, since, TAIL_CHUNK)
}

fn tail_since_by(ledger: &Path, since: &str, step: u64) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(ledger).ok()?;
    let mut start = f.metadata().ok()?.len();
    // steps newest first; a line split across two steps is whole once they are joined
    let mut steps: Vec<Vec<u8>> = Vec::new();
    let mut skip = 0;
    while start > 0 {
        let from = start.saturating_sub(step);
        let mut chunk = Vec::with_capacity((start - from) as usize);
        f.seek(SeekFrom::Start(from)).ok()?;
        (&mut f).take(start - from).read_to_end(&mut chunk).ok()?;
        start = from;
        let nl = chunk.iter().position(|&b| b == b'\n');
        // the line after this step's first newline is whole: it ends in this step or a newer one
        let first: Vec<u8> = nl
            .map(|nl| {
                chunk[nl + 1..]
                    .iter()
                    .chain(steps.iter().rev().flatten())
                    .take(26)
                    .copied()
                    .collect()
            })
            .unwrap_or_default();
        steps.push(chunk);
        if let Some(nl) = nl {
            if ts_prefix(std::str::from_utf8(&first).unwrap_or("")).is_some_and(|ts| ts < since) {
                skip = nl + 1; // a partial first line (maybe a split UTF-8 char) never reaches the parser
                break;
            }
        }
    }
    let mut buf = Vec::with_capacity(steps.iter().map(Vec::len).sum::<usize>() - skip);
    for (i, s) in steps.iter().rev().enumerate() {
        buf.extend_from_slice(if i == 0 { &s[skip..] } else { s });
    }
    Some(buf)
}

/// Exposure (`inject`/`context`) rows of `text` whose ts is at or after `since` (`YYYY-MM-DDTHH:MM:SS`, UTC),
/// oldest first. Exposure lines are found by one literal search over the whole text; only they are parsed.
// ponytail: ts compared as a 19-char string, exact for the UTC rows `ledger::record` writes; a row with
// another offset is misplaced by at most that offset.
pub fn rows_in<'a>(text: &'a str, since: &str) -> Vec<Row<'a>> {
    static EXPOSURE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        // two whole literals, so the search skips the other rows' `"event":"` without stopping
        regex::Regex::new(r#""event":"inject"|"event":"context""#).unwrap()
    });
    let mut out = Vec::new();
    let mut next = 0; // end of the last line taken: two matches on one line parse it once
    for m in EXPOSURE.find_iter(text) {
        if m.start() < next {
            continue;
        }
        let lo = text[..m.start()].rfind('\n').map_or(0, |i| i + 1);
        let hi = text[m.end()..]
            .find('\n')
            .map_or(text.len(), |i| m.end() + i);
        next = hi;
        let line = text[lo..hi].trim();
        if ts_prefix(line).is_some_and(|ts| ts < since) {
            continue;
        }
        if let Ok(r) = serde_json::from_str::<Row>(line) {
            out.push(r);
        }
    }
    out
}

/// Distinct sessions per resolved (scope, id).
pub fn tally<'a>(rows: impl IntoIterator<Item = &'a Row<'a>>, books: &Books) -> Counts {
    // Strings are interned to small integers so the (bullet, session) pairs sort as u64s: a `scope:id` ref is
    // split once per distinct ref; a legacy bare id is resolved once per (project, id).
    let mut bullets: Vec<(String, String)> = Vec::new();
    let mut bullet_of: std::collections::HashMap<(&'a str, &'a str), Vec<u32>> = Default::default();
    let mut session_of: std::collections::HashMap<&'a str, u32> = Default::default();
    let mut index: BTreeMap<(String, String), u32> = BTreeMap::new();
    let mut pairs: Vec<u64> = Vec::new();
    // an anonymous per-process id is new on every CLI call: counting it would inflate exposures
    for r in rows
        .into_iter()
        .filter(|r| !crate::ledger::is_anonymous(&r.session_id))
    {
        let n = session_of.len() as u32;
        let session = *session_of.entry(&r.session_id).or_insert(n);
        for raw in &r.injected_bullets {
            let raw: &'a str = raw;
            // a scoped ref resolves the same in every project
            let project: &'a str = if crate::ledger::split_ref(raw).is_some() {
                ""
            } else {
                &r.project
            };
            let ids = bullet_of.entry((project, raw)).or_insert_with(|| {
                let keys = match crate::ledger::split_ref(raw) {
                    // counted even when the bullet is gone: counts are only looked up by live bullets
                    Some((s, id)) => vec![(s.to_string(), id.to_string())],
                    None => resolve_refs(raw, project, books),
                };
                keys.into_iter()
                    .map(|k| {
                        let next = index.len() as u32;
                        *index.entry(k.clone()).or_insert_with(|| {
                            bullets.push(k);
                            next
                        })
                    })
                    .collect()
            });
            pairs.extend(
                ids.iter()
                    .map(|b| (u64::from(*b) << 32) | u64::from(session)),
            );
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    let mut out = Counts::new();
    for chunk in pairs.chunk_by(|a, b| a >> 32 == b >> 32) {
        out.insert(bullets[(chunk[0] >> 32) as usize].clone(), chunk.len());
    }
    out
}

/// `since` for the last WINDOW_DAYS days before `now`.
pub fn window_start(now: chrono::DateTime<chrono::Utc>) -> String {
    (now - chrono::Duration::days(WINDOW_DAYS))
        .format("%Y-%m-%dT%H:%M:%S")
        .to_string()
}

/// Exposure counts of the last WINDOW_DAYS days: what `ace::select` explores with. The playbooks are parsed
/// for `books` only when a legacy bare id has to be resolved.
pub fn recent(ledger: &Path, books: impl FnOnce() -> Books) -> Counts {
    recent_at(ledger, chrono::Utc::now(), books)
}

/// `recent` as of `now`.
pub fn recent_at(
    ledger: &Path,
    now: chrono::DateTime<chrono::Utc>,
    books: impl FnOnce() -> Books,
) -> Counts {
    let since = window_start(now);
    let body = window_rows(ledger, &since);
    let rows: Vec<Row> = body.lines().filter_map(parse_cache_line).collect();
    let bare = rows
        .iter()
        .flat_map(|r| &r.injected_bullets)
        .any(|raw| crate::ledger::split_ref(raw).is_none());
    tally(&rows, &if bare { books() } else { Books::new() })
}

/// The aggregate kept next to the ledger: a header `CACHE_TAG \t offset \t first-row-ts`, then one line per
/// exposure row of the window, `ts \t session \t project \t refs` (refs space-separated). Derived data only:
/// deleting it costs one full window read.
const CACHE_TAG: &str = "hive-exposure-v1";

pub fn cache_path(ledger: &Path) -> std::path::PathBuf {
    ledger.with_extension("exposure.tsv")
}

fn cache_line(r: &Row) -> Option<String> {
    let clean = |s: &str| !s.contains(['\t', '\n', '\r']);
    let refs_ok = r
        .injected_bullets
        .iter()
        .all(|b| clean(b) && !b.contains(' '));
    // ponytail: a row whose fields hold a tab or newline is left out of the aggregate (none are written today)
    (clean(&r.ts) && clean(&r.session_id) && clean(&r.project) && refs_ok).then(|| {
        format!(
            "{}\t{}\t{}\t{}",
            r.ts.get(..19).unwrap_or(&r.ts),
            r.session_id,
            r.project,
            r.injected_bullets.join(" ")
        )
    })
}

fn parse_cache_line(line: &str) -> Option<Row<'_>> {
    let mut f = line.split('\t');
    let (ts, session, project, refs) = (f.next()?, f.next()?, f.next()?, f.next()?);
    Some(Row {
        ts: Cow::Borrowed(ts),
        session_id: Cow::Borrowed(session),
        project: Cow::Borrowed(project),
        injected_bullets: refs
            .split(' ')
            .filter(|s| !s.is_empty())
            .map(Cow::Borrowed)
            .collect(),
    })
}

/// `{"ts":"` plus the first row's 19-char ts: a ledger replaced or rotated under the cache changes it.
fn ledger_head(ledger: &Path) -> String {
    use std::io::Read;
    let mut head = [0u8; 26];
    let n = std::fs::File::open(ledger)
        .and_then(|mut f| f.read(&mut head))
        .unwrap_or(0);
    String::from_utf8_lossy(&head[..n]).into_owned()
}

/// Exposure rows of the window as cache lines, oldest first. Only the ledger bytes appended since the cached
/// offset are read and parsed; without a usable cache the window is read once (`tail_since`). The cache is
/// rewritten (temp file + rename) when the offset moved; a failed write only costs speed.
fn window_rows(ledger: &Path, since: &str) -> String {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(len) = std::fs::metadata(ledger).map(|m| m.len()) else {
        return String::new();
    };
    let head = ledger_head(ledger);
    let cache = cache_path(ledger);
    let cached = std::fs::read_to_string(&cache).unwrap_or_default();
    let (header, body) = cached.split_once('\n').unwrap_or(("", ""));
    let mut h = header.split('\t');
    let offset = match (
        h.next(),
        h.next().and_then(|o| o.parse::<u64>().ok()),
        h.next(),
    ) {
        (Some(CACHE_TAG), Some(o), Some(hd)) if o <= len && hd == head => Some(o),
        _ => None,
    };
    // (new bytes, their ledger offset, cache lines kept from before)
    let (bytes, from, kept) = match offset {
        Some(o) => {
            let mut buf = Vec::new();
            let read = std::fs::File::open(ledger).and_then(|mut f| {
                f.seek(SeekFrom::Start(o))?;
                f.take(len - o).read_to_end(&mut buf)
            });
            if read.is_err() {
                return String::new();
            }
            (buf, o, body)
        }
        None => {
            let Some(t) = tail_since(ledger, since) else {
                return String::new();
            };
            let from = len.saturating_sub(t.len() as u64);
            (t, from, "")
        }
    };
    // a row still being appended (no newline yet) is read next time. Offsets count raw bytes: a damaged one is
    // replaced in the text, where it spoils its own row at most
    let whole = bytes.iter().rposition(|&b| b == b'\n').map_or(0, |i| i + 1);
    let text = String::from_utf8_lossy(&bytes[..whole]);
    let mut out = String::new();
    for line in kept
        .lines()
        .filter(|l| l.get(..19).is_some_and(|ts| ts >= since))
    {
        out.push_str(line);
        out.push('\n');
    }
    for r in rows_in(&text, since) {
        if let Some(l) = cache_line(&r) {
            out.push_str(&l);
            out.push('\n');
        }
    }
    let end = from + whole as u64;
    if offset != Some(end) {
        // a temp file per process, renamed over the cache: concurrent SessionStarts never write one file
        // together, and a reader sees the old or the new aggregate, whole
        let tmp = cache.with_extension(format!("tsv.{}.tmp", std::process::id()));
        let data = format!("{CACHE_TAG}\t{end}\t{head}\n{out}");
        if std::fs::write(&tmp, data).is_err() || std::fs::rename(&tmp, &cache).is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// A row in the field order `ledger::record` writes (ts first).
    fn line(ts: &str, session: &str, event: &str, project: &str, ids: &[&str]) -> String {
        serde_json::to_string(&crate::ledger::LedgerEntry {
            ts: ts.into(),
            session_id: session.into(),
            agent: "claude".into(),
            project: project.into(),
            event: event.into(),
            query: String::new(),
            hits: Vec::new(),
            injected_bullets: ids.iter().map(|s| s.to_string()).collect(),
            duration_ms: 0.0,
            repo_sha: String::new(),
            content_sha256: String::new(),
            via: String::new(),
        })
        .unwrap()
    }

    fn books() -> Books {
        BTreeMap::from([
            (
                "global".to_string(),
                BTreeSet::from(["str-00001".to_string(), "cmd-00002".to_string()]),
            ),
            (
                "demo".to_string(),
                BTreeSet::from(["str-00001".to_string()]),
            ),
        ])
    }

    #[test]
    fn test_rows_since_reads_the_tail_and_tally_counts_sessions_once() {
        let dir = std::env::temp_dir().join(format!("hive-exposure-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ledger = dir.join("ledger.jsonl");
        let rows = [
            line(
                "2026-10-01T00:00:00+00:00",
                "older",
                "inject",
                "global",
                &["global:cmd-00002"],
            ),
            line(
                "2026-11-01T00:00:00+00:00",
                "old",
                "inject",
                "global",
                &["global:cmd-00002"],
            ),
            line(
                "2026-11-20T00:00:00+00:00",
                "s1",
                "inject",
                "demo",
                &["global:cmd-00002", "demo:str-00001"],
            ),
            line(
                "2026-11-20T01:00:00+00:00",
                "s1",
                "context",
                "demo",
                &["global:cmd-00002"],
            ),
            line(
                "2026-11-20T02:00:00+00:00",
                "s2",
                "search",
                "demo",
                &["global:cmd-00002"],
            ),
            line(
                "2026-11-21T00:00:00+00:00",
                "s3",
                "inject",
                "demo",
                &["str-00001", "cmd-00002"],
            ),
        ];
        std::fs::write(&ledger, rows.join("\n") + "\n").unwrap();
        let since = "2026-11-10T00:00:00";
        let text = String::from_utf8(tail_since(&ledger, since).unwrap()).unwrap();
        assert!(
            text.starts_with("{\"ts\":\"2026-11-01"),
            "lines before the newest old row are dropped"
        );
        // 64-byte steps: reading stops at the step that reaches the old row; its partial line is dropped
        let tail = String::from_utf8(tail_since_by(&ledger, since, 64).unwrap()).unwrap();
        assert_eq!(tail, text);
        let got = rows_in(&tail, since);
        assert_eq!(
            got.iter().map(|r| &*r.session_id).collect::<Vec<_>>(),
            vec!["s1", "s1", "s3"],
            "old row is before the window, search is not an exposure"
        );
        assert_eq!(rows_in(&text, since).len(), 3);
        let c = tally(&got, &books());
        assert_eq!(c[&("global".into(), "cmd-00002".into())], 2, "s1 twice = 1");
        assert_eq!(
            c[&("demo".into(), "str-00001".into())],
            1,
            "bare str-00001 is ambiguous"
        );
        assert!(tail_since(&dir.join("missing.jsonl"), "2026").is_none());
        // an anonymous per-process session is a new id on every CLI call: it never counts as an exposure
        let anon = line(
            "2026-11-21T00:00:00+00:00",
            "proc-42-20261121T000000",
            "inject",
            "global",
            &["global:cmd-00002"],
        );
        let anon_rows = rows_in(&anon, since);
        assert!(tally(&anon_rows, &books()).is_empty());
        assert!(exposures(&anon_rows, &books()).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The aggregate gives the counts a full read gives: after appends (incl. a row still being written), after
    /// the window moves, and after the ledger is replaced.
    #[test]
    fn test_cached_aggregate_matches_a_full_read() {
        let dir = std::env::temp_dir().join(format!("hive-exposure-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ledger = dir.join("ledger.jsonl");
        let at = |d: u32| {
            chrono::DateTime::parse_from_rfc3339(&format!("2026-11-{d:02}T12:00:00+00:00"))
                .unwrap()
                .with_timezone(&chrono::Utc)
        };
        let inject = |d: u32, s: &str, ids: &[&str]| {
            line(
                &format!("2026-11-{d:02}T00:00:00+00:00"),
                s,
                "inject",
                "demo",
                ids,
            ) + "\n"
        };
        let fresh = |now| {
            let _ = std::fs::remove_file(cache_path(&ledger));
            recent_at(&ledger, now, books)
        };
        let append = |s: &str| {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .open(&ledger)
                .unwrap();
            f.write_all(s.as_bytes()).unwrap();
        };
        std::fs::write(&ledger, inject(1, "a", &["global:cmd-00002"])).unwrap();
        append(&inject(10, "b", &["global:cmd-00002", "str-00001"]));
        let first = recent_at(&ledger, at(14), books);
        assert!(cache_path(&ledger).exists());
        assert_eq!(first, fresh(at(14)));
        assert_eq!(first[&("global".into(), "cmd-00002".into())], 2);
        // appended rows plus a half-written one
        append(&inject(12, "c", &["global:cmd-00002"]));
        let next = inject(12, "d", &["global:cmd-00002"]);
        append(&next[..40]);
        let cached = recent_at(&ledger, at(14), books);
        assert_eq!(
            cached[&("global".into(), "cmd-00002".into())],
            3,
            "d is not whole yet"
        );
        append(&next[40..]);
        let cached = recent_at(&ledger, at(14), books);
        assert_eq!(cached[&("global".into(), "cmd-00002".into())], 4);
        assert_eq!(cached, fresh(at(14)));
        // the window moves past a
        let moved = recent_at(&ledger, at(20), books);
        assert_eq!(moved[&("global".into(), "cmd-00002".into())], 3);
        assert_eq!(moved, fresh(at(20)));
        // replaced by a shorter ledger
        std::fs::write(&ledger, inject(19, "z", &["global:cmd-00002"])).unwrap();
        assert_eq!(
            recent_at(&ledger, at(20), books)[&("global".into(), "cmd-00002".into())],
            1
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// SessionStart budget: `ace::select` on a 10k-row ledger, all inside the window, 1 row in 20 an inject of
    /// 12 refs (5x the real ledger's exposure rate), and a 60-bullet vault, within 5 ms. The budget is a claim
    /// about the shipped (optimized) binary, so this test exists only in builds without debug assertions
    /// (`cargo test --release`, or `CARGO_PROFILE_TEST_OPT_LEVEL=3 CARGO_PROFILE_TEST_DEBUG_ASSERTIONS=false`
    /// with its own --target-dir); a plain `cargo test` does not compile it and proves nothing about speed.
    /// Without any test build, `hive bench` times the same select on the configured vault and ledger.
    #[cfg(not(debug_assertions))]
    #[test]
    fn test_select_on_10k_row_ledger_is_fast() {
        let dir = std::env::temp_dir().join(format!("hive-exposure-bench-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("_meta")).unwrap();
        std::fs::create_dir_all(dir.join("projects").join("demo")).unwrap();
        let book = |prefix: &str, n: usize| {
            let mut md = String::from("## strategies\n");
            for i in 1..=n {
                md += &format!("- [{prefix}-{i:05}] seen={i} helpful={i} harmful=0 :: lesson number {i} about the cache\n");
            }
            md
        };
        std::fs::write(dir.join("_meta").join("playbook.md"), book("str", 40)).unwrap();
        std::fs::write(
            dir.join("projects").join("demo").join("playbook.md"),
            book("str", 20),
        )
        .unwrap();
        let now = chrono::Utc::now();
        let mut lines = Vec::with_capacity(10_000);
        for i in 0..10_000i64 {
            let ts = (now - chrono::Duration::seconds(10_000 - i)).to_rfc3339();
            let ids: Vec<String> = (1..=12)
                .map(|k| format!("global:str-{:05}", (i as usize + k) % 40 + 1))
                .collect();
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            let (event, refs) = if i % 20 == 0 {
                ("inject", &ids[..])
            } else {
                ("search", &[][..])
            };
            lines.push(line(&ts, &format!("s{}", i / 50), event, "demo", refs));
        }
        let ledger = dir.join("ledger.jsonl");
        std::fs::write(&ledger, lines.join("\n") + "\n").unwrap();
        let scopes = ["global".to_string(), "demo".to_string()];
        // the first call builds the aggregate (a cold start reads the whole window once)
        let t0 = std::time::Instant::now();
        let cold = crate::ace::select(&dir, &ledger, &scopes, "", crate::ace::INJECT_LIMIT);
        let cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
        // then, as all day: a few rows appended between SessionStarts. Timed apart: on Windows the first open of
        // a file modified since its last scan pays the antivirus scan (~10 ms here), whatever reads it.
        let mut appended_ms = f64::MAX;
        for k in 0..3 {
            let extra: Vec<String> = (0..20)
                .map(|j| {
                    line(
                        &now.to_rfc3339(),
                        &format!("x{k}"),
                        if j == 0 { "inject" } else { "search" },
                        "demo",
                        &["global:str-00001"],
                    )
                })
                .collect();
            {
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new()
                    .append(true)
                    .open(&ledger)
                    .unwrap();
                f.write_all((extra.join("\n") + "\n").as_bytes()).unwrap();
            }
            let t0 = std::time::Instant::now();
            let _ = crate::ace::select(&dir, &ledger, &scopes, "", crate::ace::INJECT_LIMIT);
            appended_ms = appended_ms.min(t0.elapsed().as_secs_f64() * 1000.0);
        }
        // the budget: select's own work (files unchanged since the last call), best of 3
        let _ = crate::ace::select(&dir, &ledger, &scopes, "", crate::ace::INJECT_LIMIT);
        let mut ms = f64::MAX;
        let mut rows = Vec::new();
        for _ in 0..3 {
            let t0 = std::time::Instant::now();
            rows = crate::ace::select(&dir, &ledger, &scopes, "", crate::ace::INJECT_LIMIT);
            ms = ms.min(t0.elapsed().as_secs_f64() * 1000.0);
        }
        assert_eq!(rows.len(), crate::ace::INJECT_LIMIT);
        assert_eq!(cold.len(), crate::ace::INJECT_LIMIT);
        let since = window_start(chrono::Utc::now());
        let full = tally(
            &rows_in(&std::fs::read_to_string(&ledger).unwrap(), &since),
            &Books::new(),
        );
        assert_eq!(recent(&ledger, Books::new), full, "aggregate = full read");
        eprintln!(
            "cold select (builds the aggregate): {cold_ms:.2} ms; after appends: {appended_ms:.2} ms"
        );
        let budget = 5.0;
        eprintln!("select on a 10k-row ledger: {ms:.2} ms (budget {budget} ms)");
        assert!(ms < budget, "select took {ms:.2} ms");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
