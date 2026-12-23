//! Playbook selection for injection: pinned, exploit and explore slots.

use super::*;

/// A playbook with everything that decides which of its lessons may be shown. An error when any of it cannot be read.
struct Book {
    sections: HashMap<String, Vec<Bullet>>,
    states: crate::quorum::MetaMap,
    /// GOV-02: quarantined bullets are never injected
    rules: Vec<crate::policy::Rule>,
    /// RATCHET-02: a shipped lint rule replaced the bullet
    shipped: Vec<crate::ratchet_rules::Rule>,
    slug: String,
}

impl Book {
    fn read(vault: &Path, scope: &str) -> Result<Self, String> {
        let sections = load(vault, scope)?;
        let rules = crate::policy::load_rules(vault)?;
        Ok(Book {
            states: crate::policy::lesson_states(&rules, &scope_path(vault, scope)?, &sections)?,
            sections,
            rules,
            shipped: crate::ratchet_rules::load_rules(vault)?,
            slug: crate::common::slugify(scope),
        })
    }

    /// Never shown: retired, quarantined or replaced by a rule.
    fn hidden(&self, id: &str) -> bool {
        crate::quorum::state_of(&self.states, id) == "retired"
            || crate::policy::bullet_hidden(&self.rules, self.states.get(id))
            || crate::ratchet_rules::retired(&self.shipped, &self.slug, id)
    }
}

/// The bullets eligible for exploit slots: only those whose quorum state is injectable (explore slots also
/// reach sourced scouts and quorum bullets, see `select`).
pub fn load_injectable(vault: &Path, scope: &str) -> Result<HashMap<String, Vec<Bullet>>, String> {
    let mut book = Book::read(vault, scope)?;
    let mut sections = std::mem::take(&mut book.sections);
    for bullets in sections.values_mut() {
        bullets.retain(|b| {
            crate::quorum::injectable(crate::quorum::state_of(&book.states, &b.id))
                && !book.hidden(&b.id)
        });
    }
    Ok(sections)
}

pub(crate) fn select_tokens(text: &str) -> HashSet<String> {
    crate::tokens::alnum_words(text, 3)
        .into_iter()
        .filter(|w| !crate::tokens::is_stopword(w))
        .chain(crate::tokens::grams(text))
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
    /// quorum evidence score (0 for a bullet without a sidecar record)
    pub score: f64,
    /// false for a RATCHET-01 unsourced scout, which is never shown
    pub sourced: bool,
}

/// Every showable bullet of `scope`, in playbook order.
pub fn candidates(vault: &Path, scope: &str) -> Result<Vec<Candidate>, String> {
    let book = Book::read(vault, scope)?;
    let mut out = Vec::new();
    for (name, _) in SECTIONS {
        for b in book.sections.get(*name).into_iter().flatten() {
            if book.hidden(&b.id) {
                continue;
            }
            let rec = book.states.get(&b.id);
            out.push(Candidate {
                scope: scope.to_string(),
                section: name.to_string(),
                bullet: b.clone(),
                state: crate::quorum::state_of(&book.states, &b.id).to_string(),
                score: rec.map(crate::quorum::score).unwrap_or(0.0),
                sourced: !rec.is_some_and(crate::quorum::unsourced),
            });
        }
    }
    Ok(out)
}

/// Why lessons of `scopes` are missing from a selection: a playbook, its records or a rule file cannot be read, or a
/// quarantine is on and nobody can say whose they are. Whoever shows a selection says so.
pub fn left_out(vault: &Path, scopes: &[String]) -> Vec<String> {
    let mut why = Vec::new();
    for scope in scopes {
        let book = match Book::read(vault, scope) {
            Ok(book) => book,
            Err(e) => {
                why.push(e);
                continue;
            }
        };
        let unknown = book.states.values().filter(|m| m.unknown()).count();
        if unknown > 0 && !book.rules.is_empty() {
            why.push(format!(
                "{unknown} of {scope} have no state record, and a quarantine rule may be meant for them; \
                 `hive lint` says what to do"
            ));
        }
    }
    why.dedup();
    why
}

/// (scope, section, bullet) rows across scopes. Exploit first: injectable lessons by net evidence (minus decay),
/// task-term overlap as a multiplier, ties by id; with a task, bullets sharing no content word with it are
/// dropped, except the PINNED_GLOBAL best global ones. Then ADR 0011 decision 5: EXPLORE_SLOTS slots go to
/// the best deterministic UCB score over the last 14 days of exposures (`exposure::explore`). The one
/// selection used by hooks, `ace show` and `hive_context`. The section of a lesson that is not injectable yet ends
/// in `, UNVERIFIED`, so a reader can tell a proven lesson from one session's claim.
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
        .map(|c| {
            let section = if crate::quorum::injectable(&c.state) {
                c.section
            } else {
                format!("{}, UNVERIFIED", c.section)
            };
            (c.scope, section, c.bullet)
        })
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
