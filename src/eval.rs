//! Retrieval evaluation: Recall@k, MRR, nDCG@5 and P@3 over a golden set, overall and per category.
//!
//! Relevance: a path is relevant when its grade is >= 1 (plain-string expects count as grade 3).
//! nDCG@5 uses linear gain (`grade`) and the standard `1 / log2(rank + 1)` discount; the ideal
//! ranking is the case's own grades sorted descending. P@3 is normalised as
//! `relevant in top 3 / min(3, relevant count)` so a case with one answer can score 1.0.

use crate::index::Index;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

const NDCG_DEPTH: usize = 5;
const P_DEPTH: usize = 3;
const PLAIN_GRADE: u8 = 3;

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum Expect {
    Path(String),
    Graded { path: String, grade: u8 },
}

impl Expect {
    fn pair(&self) -> (&str, u8) {
        match self {
            Expect::Path(p) => (p.as_str(), PLAIN_GRADE),
            Expect::Graded { path, grade } => (path.as_str(), *grade),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct EvalCase {
    #[serde(alias = "query")]
    pub q: String,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub category: Option<String>,
    /// Keyword rewordings a calling agent would pass alongside the query; used by `--multi`.
    #[serde(default)]
    pub rewrites: Vec<String>,
    pub expect: Vec<Expect>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum GoldenFile {
    List(Vec<EvalCase>),
    Wrapped { cases: Vec<EvalCase> },
}

#[derive(Debug, Default, Clone, Serialize, Deserialize, PartialEq)]
pub struct Metrics {
    pub n: usize,
    pub found: usize,
    pub recall: f64,
    pub mrr: f64,
    pub ndcg5: f64,
    pub p3: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaseResult {
    pub q: String,
    pub category: String,
    pub scope: String,
    pub project: Option<String>,
    /// 1-based rank of the first relevant hit within k; 0 = miss.
    pub rank: usize,
    pub ndcg5: f64,
    pub p3: f64,
    pub top: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalReport {
    pub k: usize,
    pub overall: Metrics,
    pub categories: BTreeMap<String, Metrics>,
    pub cases: Vec<CaseResult>,
}

pub fn load_cases(path: &Path) -> Result<Vec<EvalCase>, String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("failed reading {}: {}", path.display(), e))?;
    let file: GoldenFile =
        serde_json::from_str(&content).map_err(|e| format!("invalid golden eval json: {}", e))?;
    Ok(match file {
        GoldenFile::List(c) | GoldenFile::Wrapped { cases: c } => c,
    })
}

pub fn load_report(path: &Path) -> Result<EvalReport, String> {
    let content = fs::read_to_string(path)
        .map_err(|e| format!("failed reading {}: {}", path.display(), e))?;
    serde_json::from_str(&content).map_err(|e| format!("invalid eval report json: {}", e))
}

/// Search results may later carry `path:line`; score on the note path.
fn base_path(p: &str) -> &str {
    match p.rsplit_once(':') {
        Some((head, tail)) if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) => head,
        _ => p,
    }
}

fn grade_map(expect: &[Expect]) -> HashMap<&str, u8> {
    expect.iter().map(Expect::pair).collect()
}

fn grade_of(grades: &HashMap<&str, u8>, path: &str) -> u8 {
    grades.get(path).copied().unwrap_or(0)
}

/// 1-based rank of the first relevant path within the top `k`; 0 when none.
pub fn first_rank(ranked: &[String], grades: &HashMap<&str, u8>, k: usize) -> usize {
    ranked
        .iter()
        .take(k)
        .position(|p| grade_of(grades, p) >= 1)
        .map(|i| i + 1)
        .unwrap_or(0)
}

pub fn ndcg_at(ranked: &[String], grades: &HashMap<&str, u8>, depth: usize) -> f64 {
    let dcg = |gs: &mut dyn Iterator<Item = u8>| -> f64 {
        gs.take(depth)
            .enumerate()
            .map(|(i, g)| g as f64 / ((i + 2) as f64).log2())
            .sum()
    };
    let mut ideal: Vec<u8> = grades.values().copied().filter(|g| *g > 0).collect();
    ideal.sort_unstable_by(|a, b| b.cmp(a));
    let idcg = dcg(&mut ideal.into_iter());
    if idcg == 0.0 {
        return 0.0;
    }
    dcg(&mut ranked.iter().map(|p| grade_of(grades, p))) / idcg
}

pub fn precision_at(ranked: &[String], grades: &HashMap<&str, u8>, depth: usize) -> f64 {
    let relevant = grades.values().filter(|g| **g >= 1).count();
    let denom = relevant.min(depth);
    if denom == 0 {
        return 0.0;
    }
    let hits = ranked
        .iter()
        .take(depth)
        .filter(|p| grade_of(grades, p) >= 1)
        .count();
    hits as f64 / denom as f64
}

fn score_case(case: &EvalCase, ranked: Vec<String>, k: usize) -> CaseResult {
    let grades = grade_map(&case.expect);
    CaseResult {
        q: case.q.clone(),
        category: case.category.clone().unwrap_or_else(|| "none".into()),
        scope: case.scope.clone().unwrap_or_else(|| "project".into()),
        project: case.project.clone(),
        rank: first_rank(&ranked, &grades, k),
        ndcg5: ndcg_at(&ranked, &grades, NDCG_DEPTH),
        p3: precision_at(&ranked, &grades, P_DEPTH),
        top: ranked,
    }
}

fn aggregate<'a>(cases: impl Iterator<Item = &'a CaseResult>) -> Metrics {
    let mut m = Metrics::default();
    for c in cases {
        m.n += 1;
        if c.rank > 0 {
            m.found += 1;
            m.mrr += 1.0 / c.rank as f64;
        }
        m.ndcg5 += c.ndcg5;
        m.p3 += c.p3;
    }
    let n = m.n.max(1) as f64;
    m.recall = m.found as f64 / n;
    m.mrr /= n;
    m.ndcg5 /= n;
    m.p3 /= n;
    m
}

pub fn build_report(k: usize, cases: Vec<CaseResult>) -> EvalReport {
    let mut categories = BTreeMap::new();
    for c in &cases {
        categories.entry(c.category.clone()).or_insert(());
    }
    let categories = categories
        .into_keys()
        .map(|cat| {
            let m = aggregate(cases.iter().filter(|c| c.category == cat));
            (cat, m)
        })
        .collect();
    EvalReport {
        k,
        overall: aggregate(cases.iter()),
        categories,
        cases,
    }
}

/// `multi`: search each case's query with its rewrites through `fusion::search_multi`.
pub fn evaluate(
    idx: &mut Index,
    cases: &[EvalCase],
    k: usize,
    multi: bool,
) -> Result<EvalReport, String> {
    let depth = k.max(NDCG_DEPTH);
    let mut results = Vec::with_capacity(cases.len());
    for case in cases {
        let proj = case.project.as_deref().unwrap_or("");
        let scope = case.scope.as_deref().unwrap_or("project");
        let rewrites: &[String] = if multi { &case.rewrites } else { &[] };
        let hits = crate::fusion::search_multi(idx, &case.q, rewrites, proj, depth, scope)?;
        let mut ranked: Vec<String> = Vec::new();
        for h in &hits {
            let p = base_path(&h.path).to_string();
            if !ranked.contains(&p) {
                ranked.push(p);
            }
        }
        results.push(score_case(case, ranked, k));
    }
    Ok(build_report(k, results))
}

fn metrics_row(name: &str, m: &Metrics) -> String {
    format!(
        "  {:<18} {:>3}  {:>5.2}  {:>5.3}  {:>6.3}  {:>5.3}",
        name, m.n, m.recall, m.mrr, m.ndcg5, m.p3
    )
}

fn rank_label(rank: usize) -> String {
    if rank == 0 {
        "miss".into()
    } else {
        rank.to_string()
    }
}

fn case_line(c: &CaseResult, was: Option<usize>) -> String {
    let change = match was {
        Some(w) if w != c.rank => format!(" (was {})", rank_label(w)),
        _ => String::new(),
    };
    let mut line = format!(
        "  {:>4}{}  [{}] {:?}",
        rank_label(c.rank),
        change,
        c.category,
        c.q
    );
    if c.rank == 0 {
        let top3: Vec<&str> = c.top.iter().take(3).map(String::as_str).collect();
        line.push_str(&format!(" -> {:?}", top3));
    }
    line
}

/// Improvement = miss -> hit or a smaller rank.
fn improved(now: usize, was: usize) -> bool {
    now != 0 && (was == 0 || now < was)
}

pub fn format_report(r: &EvalReport, baseline: Option<&EvalReport>) -> String {
    let o = &r.overall;
    let mut lines = vec![
        format!(
            "Recall@{} {}/{} = {:.2}   MRR {:.3}   nDCG@5 {:.3}   P@3 {:.3}",
            r.k, o.found, o.n, o.recall, o.mrr, o.ndcg5, o.p3
        ),
        "  (relevant = grade >= 1; P@3 = relevant in top 3 / min(3, relevant))".into(),
        format!(
            "  {:<18} {:>3}  {:>5}  {:>5}  {:>6}  {:>5}",
            "category", "n", "R@k", "MRR", "nDCG@5", "P@3"
        ),
    ];
    for (cat, m) in &r.categories {
        lines.push(metrics_row(cat, m));
    }
    let prev: HashMap<&str, usize> = baseline
        .map(|b| b.cases.iter().map(|c| (c.q.as_str(), c.rank)).collect())
        .unwrap_or_default();
    lines.push("per query (rank of first relevant hit):".into());
    for c in &r.cases {
        lines.push(case_line(c, prev.get(c.q.as_str()).copied()));
    }
    if let Some(b) = baseline {
        let (mut up, mut down) = (0, 0);
        for c in &r.cases {
            match prev.get(c.q.as_str()) {
                Some(&w) if improved(c.rank, w) => up += 1,
                Some(&w) if improved(w, c.rank) => down += 1,
                _ => {}
            }
        }
        let bo = &b.overall;
        lines.push(format!(
            "vs baseline: {} improved, {} regressed; nDCG@5 {:.3} -> {:.3}, Recall {:.2} -> {:.2}",
            up, down, bo.ndcg5, o.ndcg5, bo.recall, o.recall
        ));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ranked(ps: &[&str]) -> Vec<String> {
        ps.iter().map(|s| s.to_string()).collect()
    }

    fn approx(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-9, "{} != {}", a, b);
    }

    #[test]
    fn ndcg5_and_p3_match_hand_computed_values() {
        // Case A: grades a=3, b=2, c=1; ranking [x, a, c, y, b].
        // DCG = 3/log2(3) + 1/log2(4) + 2/log2(6); IDCG = 3/1 + 2/log2(3) + 1/2.
        let ga: HashMap<&str, u8> = [("a", 3), ("b", 2), ("c", 1)].into_iter().collect();
        let ra = ranked(&["x", "a", "c", "y", "b"]);
        let dcg = 3.0 / 3f64.log2() + 1.0 / 2.0 + 2.0 / 6f64.log2();
        let idcg = 3.0 + 2.0 / 3f64.log2() + 0.5;
        approx(ndcg_at(&ra, &ga, 5), dcg / idcg);
        approx(precision_at(&ra, &ga, 3), 2.0 / 3.0);
        assert_eq!(first_rank(&ra, &ga, 5), 2);

        // Case B: one answer d=3 at rank 1 -> nDCG 1, P@3 normalised to 1/min(3,1) = 1.
        let gb: HashMap<&str, u8> = [("d", 3)].into_iter().collect();
        let rb = ranked(&["d", "x", "y"]);
        approx(ndcg_at(&rb, &gb, 5), 1.0);
        approx(precision_at(&rb, &gb, 3), 1.0);

        let report = build_report(
            5,
            vec![
                CaseResult {
                    q: "a".into(),
                    category: "c1".into(),
                    scope: "all".into(),
                    project: None,
                    rank: 2,
                    ndcg5: dcg / idcg,
                    p3: 2.0 / 3.0,
                    top: ra,
                },
                CaseResult {
                    q: "b".into(),
                    category: "c2".into(),
                    scope: "all".into(),
                    project: None,
                    rank: 1,
                    ndcg5: 1.0,
                    p3: 1.0,
                    top: rb,
                },
            ],
        );
        approx(report.overall.mrr, (0.5 + 1.0) / 2.0);
        approx(report.overall.p3, (2.0 / 3.0 + 1.0) / 2.0);
        approx(report.overall.ndcg5, (dcg / idcg + 1.0) / 2.0);
        assert_eq!(report.categories["c2"].found, 1);
    }

    #[test]
    fn miss_scores_zero_and_line_suffix_is_stripped() {
        let g: HashMap<&str, u8> = [("a", 3)].into_iter().collect();
        let r = ranked(&["x", "y", "z", "w", "v", "a"]);
        assert_eq!(first_rank(&r, &g, 5), 0);
        approx(ndcg_at(&r, &g, 5), 0.0);
        assert_eq!(
            base_path("projects/p/_memory.md:42"),
            "projects/p/_memory.md"
        );
        assert_eq!(base_path("AGENTS.md"), "AGENTS.md");
    }

    #[test]
    fn loads_plain_list_and_wrapped_graded_files() {
        let plain: GoldenFile = serde_json::from_str(r#"[{"q":"x","expect":["a.md"]}]"#).unwrap();
        let wrapped: GoldenFile = serde_json::from_str(
            r#"{"version":1,"cases":[{"query":"y","scope":"all","project":null,"category":"exact","expect":[{"path":"b.md","grade":2}]}]}"#,
        )
        .unwrap();
        let (GoldenFile::List(p), GoldenFile::Wrapped { cases: w }) = (plain, wrapped) else {
            panic!("wrong variant");
        };
        assert_eq!(p[0].expect[0].pair(), ("a.md", 3));
        assert_eq!(w[0].q, "y");
        assert_eq!(w[0].expect[0].pair(), ("b.md", 2));
    }
}
