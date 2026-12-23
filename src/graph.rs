use crate::common::{default_projects, is_relative_to, slugify};
use regex::Regex;
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const REL_WEIGHT: &[(&str, f64)] = &[
    ("calls", 1.0),
    ("indirect_call", 0.8),
    ("inherits", 0.9),
    ("implements", 0.9),
    ("method", 0.8),
    ("references", 0.7),
    ("uses", 0.7),
    ("defines", 0.6),
    ("rationale_for", 0.6),
    ("imports", 0.5),
    ("imports_from", 0.5),
    ("contains", 0.4),
];

pub const PPR_RESTART: f64 = 0.15;
pub const PPR_ITERS: usize = 25;
pub const PPR_HOPS: usize = 2;
pub const FORWARD_WEIGHT: f64 = 0.7;
pub const REVERSE_WEIGHT: f64 = 0.3;
/// PPR expansion follows at most this many strongest edges per node, so a hub (a logger or config symbol wired
/// to half of a monorepo) cannot pull the whole graph into the 2-hop neighbourhood. Set above the largest
/// degree in the real graphs on this machine (239, Ashmane, 2026-12-03), so their ranking is unchanged.
pub const EXPAND_CAP: usize = 500;
/// Bytes read from the end of graph.json to find `built_at_commit` (graphify writes it as the last key).
const COMMIT_TAIL: u64 = 4096;

pub fn rel_weight(rel: &str) -> f64 {
    for &(r, w) in REL_WEIGHT {
        if r == rel {
            return w;
        }
    }
    0.6
}

pub fn kind_prior(k: &str) -> f64 {
    match k {
        "code" => 1.5,
        "document" | "concept" => 0.8,
        "rationale" => 0.6,
        _ => 0.7,
    }
}

pub fn node_prior(n: &Node) -> f64 {
    let path = n
        .source_file
        .as_deref()
        .unwrap_or("")
        .replace('\\', "/")
        .to_lowercase();
    let is_test = crate::graph_arch::is_test(n);
    let base = kind_prior(n.file_type.as_deref().unwrap_or(""));
    let test_mult = if is_test { 0.6 } else { 1.0 };
    let path_mult = if !path.is_empty() { 1.0 } else { 0.5 };
    base * test_mult * path_mult
}

/// Lock files never used as graph seeds (lowercase file names).
pub const LOCK_FILES: &[&str] = &[
    "package-lock.json",
    "packages-lock.json",
    "cargo.lock",
    "yarn.lock",
    "pnpm-lock.yaml",
];
/// Directories of generated or vendored build output never used as graph seeds.
pub const GENERATED_DIRS: &[&str] = &["generated", "node_modules", "dist", "build", "target"];

/// True for a lock file, a `*.min.js` bundle or a file under a GENERATED_DIRS segment.
pub fn is_generated(source_file: &str) -> bool {
    let path = source_file.replace('\\', "/").to_lowercase();
    let mut parts: Vec<&str> = path.split('/').collect();
    let name = parts.pop().unwrap_or("");
    LOCK_FILES.contains(&name)
        || name.ends_with(".min.js")
        || parts.iter().any(|d| GENERATED_DIRS.contains(d))
}

static CAMEL_BOUNDARY: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();

pub fn split_ident(text: &str) -> Vec<String> {
    let re_camel = CAMEL_BOUNDARY.get_or_init(|| Regex::new(r"([a-z0-9])([A-Z])").unwrap());
    let spaced = re_camel.replace_all(text, "$1 $2");
    crate::tokens::alnum_words(&spaced, 2)
}

#[derive(Debug, Clone, Deserialize)]
pub struct Node {
    pub id: String,
    pub label: Option<String>,
    pub file_type: Option<String>,
    pub source_file: Option<String>,
    pub source_location: Option<String>,
    pub community_name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Link {
    pub source: String,
    pub target: String,
    pub relation: Option<String>,
    pub confidence_score: Option<f64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GraphData {
    pub built_at_commit: Option<String>,
    pub nodes: Option<Vec<Node>>,
    pub links: Option<Vec<Link>>,
    pub edges: Option<Vec<Link>>,
}

#[derive(Debug, Clone)]
pub struct Graph {
    pub commit: String,
    pub nodes: HashMap<String, Node>,
    pub out_adj: HashMap<String, HashMap<String, (f64, String)>>,
    pub in_adj: HashMap<String, HashMap<String, (f64, String)>>,
    pub tokens: HashMap<String, HashSet<String>>,
    pub idf: HashMap<String, f64>,
}

impl Graph {
    pub fn from_json_str(json_str: &str) -> Result<Self, String> {
        let data: GraphData = serde_json::from_str(json_str).map_err(|e| e.to_string())?;
        let commit = data.built_at_commit.unwrap_or_default();
        let raw_nodes = data.nodes.unwrap_or_default();
        let mut nodes = HashMap::new();
        for n in raw_nodes {
            if !n.id.is_empty() {
                nodes.insert(n.id.clone(), n);
            }
        }

        let mut out_adj: HashMap<String, HashMap<String, (f64, String)>> = HashMap::new();
        let mut in_adj: HashMap<String, HashMap<String, (f64, String)>> = HashMap::new();

        let raw_links = data.links.or(data.edges).unwrap_or_default();
        for e in raw_links {
            let s = e.source;
            let t = e.target;
            let rel = e.relation.unwrap_or_default();
            if s == t || !nodes.contains_key(&s) || !nodes.contains_key(&t) {
                continue;
            }
            let w = e.confidence_score.unwrap_or(0.5) * rel_weight(&rel);
            let prev_out = out_adj
                .entry(s.clone())
                .or_default()
                .get(&t)
                .map(|x| x.0)
                .unwrap_or(0.0);
            if w > prev_out {
                out_adj
                    .entry(s.clone())
                    .or_default()
                    .insert(t.clone(), (w, rel.clone()));
            }
            let prev_in = in_adj
                .entry(t.clone())
                .or_default()
                .get(&s)
                .map(|x| x.0)
                .unwrap_or(0.0);
            if w > prev_in {
                in_adj.entry(t).or_default().insert(s, (w, rel));
            }
        }

        let mut tokens: HashMap<String, HashSet<String>> = HashMap::new();
        for (nid, n) in &nodes {
            let stem = Path::new(n.source_file.as_deref().unwrap_or(""))
                .file_stem()
                .and_then(|f| f.to_str())
                .unwrap_or("");
            let words = [
                split_ident(n.label.as_deref().unwrap_or("")),
                split_ident(stem),
            ]
            .concat();
            for tok in words {
                tokens.entry(tok).or_default().insert(nid.clone());
            }
        }

        let num_nodes = nodes.len() as f64;
        let mut idf = HashMap::new();
        for (t, ids) in &tokens {
            let val = (1.0 + num_nodes / (ids.len() as f64)).ln();
            idf.insert(t.clone(), val);
        }

        Ok(Self {
            commit,
            nodes,
            out_adj,
            in_adj,
            tokens,
            idf,
        })
    }

    /// Neighbours of `nid` (both directions) to expand PPR through: all of them, or the `EXPAND_CAP` with the
    /// heaviest edges (ties by id, so a query always ranks the same) when `nid` is a hub.
    fn strongest(&self, nid: &str) -> Vec<&String> {
        let mut nbrs: Vec<(&String, f64)> = [self.out_adj.get(nid), self.in_adj.get(nid)]
            .into_iter()
            .flatten()
            .flat_map(|m| m.iter().map(|(b, (w, _))| (b, *w)))
            .collect();
        if nbrs.len() > EXPAND_CAP {
            nbrs.sort_by(|x, y| y.1.total_cmp(&x.1).then_with(|| x.0.cmp(y.0)));
            nbrs.truncate(EXPAND_CAP);
        }
        nbrs.into_iter().map(|(b, _)| b).collect()
    }

    pub fn degree(&self, nid: &str) -> usize {
        let out_deg = self.out_adj.get(nid).map(|m| m.len()).unwrap_or(0);
        let in_deg = self.in_adj.get(nid).map(|m| m.len()).unwrap_or(0);
        out_deg + in_deg
    }

    pub fn seeds(&self, query: &str, k: usize) -> Vec<String> {
        if self.nodes.contains_key(query) {
            return vec![query.to_string()];
        }
        let exact = query.trim().to_lowercase();
        let mut score: HashMap<String, f64> = HashMap::new();
        for tok in split_ident(query) {
            if crate::tokens::is_stopword(&tok) {
                continue;
            }
            if let Some(ids) = self.tokens.get(&tok) {
                let idf_val = self.idf.get(&tok).copied().unwrap_or(0.0);
                for nid in ids {
                    if !is_generated(self.nodes[nid].source_file.as_deref().unwrap_or("")) {
                        *score.entry(nid.clone()).or_default() += idf_val;
                    }
                }
            }
        }

        let mut scored_list: Vec<(String, f64)> = score
            .into_iter()
            .map(|(nid, mut sc)| {
                let n = &self.nodes[&nid];
                let is_exact = n.label.as_deref().unwrap_or("").to_lowercase() == exact;
                let mult = if is_exact { 3.0 } else { 1.0 };
                sc *= node_prior(n) * mult;
                (nid, sc)
            })
            .collect();

        scored_list.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        scored_list
            .into_iter()
            .take(k)
            .map(|(nid, _)| nid)
            .collect()
    }

    pub fn rank(&self, seeds: &[String], hops: usize, iters: usize) -> HashMap<String, f64> {
        if seeds.is_empty() {
            return HashMap::new();
        }
        let mut local: HashSet<String> = seeds.iter().cloned().collect();
        let mut frontier: HashSet<String> = seeds.iter().cloned().collect();

        for _ in 0..hops {
            let mut next_frontier = HashSet::new();
            for a in &frontier {
                for b in self.strongest(a) {
                    if !local.contains(b) {
                        next_frontier.insert(b.clone());
                    }
                }
            }
            local.extend(next_frontier.iter().cloned());
            frontier = next_frontier;
        }

        // Map the bounded neighbourhood once. The PPR iterations then touch only numbers.
        let mut ids: Vec<_> = local.into_iter().collect();
        ids.sort_unstable();
        let index: HashMap<_, _> = ids.iter().enumerate().map(|(i, id)| (id, i)).collect();
        let mut out = Vec::with_capacity(ids.len());
        for a in &ids {
            let mut nbrs = Vec::new();
            for (adj, factor) in [
                (&self.out_adj, FORWARD_WEIGHT),
                (&self.in_adj, REVERSE_WEIGHT),
            ] {
                for (b, &(w, _)) in adj.get(a).into_iter().flatten() {
                    if let Some(&i) = index.get(b) {
                        let deg = self.degree(b).max(1) as f64;
                        nbrs.push((i, w * factor / deg.sqrt()));
                    }
                }
            }
            nbrs.sort_unstable_by_key(|&(i, _)| i);
            let total: f64 = nbrs.iter().map(|(_, w)| *w).sum();
            if total > 0.0 {
                for (_, w) in &mut nbrs {
                    *w /= total;
                }
            } else {
                nbrs.clear();
            }
            out.push(nbrs);
        }

        let restart_prob = 1.0 / (seeds.len() as f64);
        let seeds: Vec<_> = seeds.iter().map(|s| index[s]).collect();
        let mut rank = vec![0.0; ids.len()];
        let mut nxt = rank.clone();
        for &i in &seeds {
            rank[i] = restart_prob;
        }

        for _ in 0..iters {
            nxt.fill(0.0);
            let mut dangling = 0.0;
            for (edges, &p) in out.iter().zip(&rank) {
                if edges.is_empty() {
                    dangling += p;
                }
                for &(b, w) in edges {
                    nxt[b] += (1.0 - PPR_RESTART) * p * w;
                }
            }
            for &i in &seeds {
                nxt[i] += (PPR_RESTART + (1.0 - PPR_RESTART) * dangling) * restart_prob;
            }
            std::mem::swap(&mut rank, &mut nxt);
        }

        ids.into_iter()
            .zip(rank)
            .filter(|(_, p)| *p > 0.0)
            .collect()
    }

    #[allow(clippy::type_complexity)]
    pub fn query(
        &self,
        query: &str,
        limit: usize,
    ) -> (Vec<(String, f64, bool)>, Vec<(String, String, String)>) {
        let seeds = self.seeds(query, 6);
        if seeds.is_empty() {
            return (Vec::new(), Vec::new());
        }

        let raw_rank = self.rank(&seeds, PPR_HOPS, PPR_ITERS);
        let mut rank: HashMap<String, f64> = HashMap::new();
        for (nid, p) in raw_rank {
            let pr = node_prior(&self.nodes[&nid]);
            rank.insert(nid, p * pr);
        }

        let seed_set: HashSet<String> = seeds.iter().cloned().collect();
        let mut sorted_seeds = seeds.clone();
        sorted_seeds.sort_by(|a, b| {
            rank.get(b)
                .unwrap_or(&0.0)
                .partial_cmp(rank.get(a).unwrap_or(&0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut rest: Vec<String> = rank
            .keys()
            .filter(|k| !seed_set.contains(*k))
            .cloned()
            .collect();
        rest.sort_by(|a, b| {
            rank.get(b)
                .unwrap_or(&0.0)
                .partial_cmp(rank.get(a).unwrap_or(&0.0))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.cmp(b))
        });

        let mut top = sorted_seeds;
        top.extend(rest);
        top.truncate(limit);

        let keep: HashSet<String> = top.iter().cloned().collect();
        let mut edges = Vec::new();
        for s in &top {
            if let Some(out_map) = self.out_adj.get(s) {
                for (t, (_, rel)) in out_map {
                    if keep.contains(t) {
                        edges.push((s.clone(), rel.clone(), t.clone()));
                    }
                }
            }
        }

        let scored_top = top
            .into_iter()
            .map(|nid| {
                let is_seed = seed_set.contains(&nid);
                let score = rank.get(&nid).copied().unwrap_or(0.0);
                (nid, score, is_seed)
            })
            .collect();

        (scored_top, edges)
    }
}

/// Parse `graph.json`, reusing the last parse while the file's size and mtime are unchanged. An MCP server
/// answers many `hive_graph` / `hive_context` calls; re-parsing a 100+ MB monorepo graph each time cost seconds.
/// One entry only, so a server never holds more than one big graph in memory.
pub fn load_cached(path: &Path) -> Result<std::sync::Arc<Graph>, String> {
    type Entry = (PathBuf, u64, std::time::SystemTime, std::sync::Arc<Graph>);
    static LAST: std::sync::Mutex<Option<Entry>> = std::sync::Mutex::new(None);
    let meta = fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let stamp = (meta.len(), meta.modified().map_err(|e| e.to_string())?);
    let mut last = LAST.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((p, len, mtime, g)) = last.as_ref() {
        if p == path && (*len, *mtime) == stamp {
            return Ok(g.clone());
        }
    }
    let text = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let g = std::sync::Arc::new(Graph::from_json_str(&text)?);
    *last = Some((path.to_path_buf(), stamp.0, stamp.1, g.clone()));
    Ok(g)
}

/// `built_at_commit` of a graph.json without parsing it: graphify writes that key last, so the file's tail is
/// enough; falls back to a full parse when the tail does not hold it. None when the file is missing.
pub fn graph_commit(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r#""built_at_commit"\s*:\s*"([^"]*)""#).unwrap());
    let mut f = fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(COMMIT_TAIL)))
        .ok()?;
    let mut tail = Vec::new();
    f.read_to_end(&mut tail).ok()?;
    let tail = String::from_utf8_lossy(&tail);
    match re.captures_iter(&tail).last() {
        Some(c) => Some(c[1].to_string()),
        None => Some(
            load_cached(path)
                .map(|g| g.commit.clone())
                .unwrap_or_default(),
        ),
    }
}

static QUOTED: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r#""([^"]+)"|'([^']+)'"#).unwrap());

pub fn get_registered_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    // roots.toml from every config folder (same lookup as config.toml), so moving config out of %APPDATA%
    // keeps an older roots.toml working
    let files = crate::common::config_dirs()
        .into_iter()
        .map(|d| d.join("roots.toml"));
    for content in files.filter_map(|f| fs::read_to_string(f).ok()) {
        for line in content.lines() {
            // one quoted path per line, or a whole list: `roots = ["a", "b"]`
            let line = crate::common::strip_inline_comment(line).trim_start();
            let list = match line.split_once('[') {
                Some((_, list)) if !line.starts_with(['"', '\'']) => list.trim_start(),
                _ => line,
            };
            if list.starts_with(['"', '\'']) {
                let quoted = QUOTED.captures_iter(list);
                let paths = quoted.filter_map(|c| c.get(1).or(c.get(2)));
                roots.extend(paths.map(|p| PathBuf::from(p.as_str())));
            }
        }
    }
    if let Ok(env_roots) = std::env::var("HIVE_ALLOWED_REPOS") {
        // `;` everywhere, plus the platform's own separator (`:` outside Windows)
        let parts = env_roots.split(';').map(str::trim);
        let parts = parts.flat_map(std::env::split_paths);
        roots.extend(parts.filter(|p| !p.as_os_str().is_empty()));
    }
    roots.push(default_projects());
    let mut clean_roots = Vec::new();
    for r in roots {
        if let Ok(c) = r.canonicalize() {
            if c.is_dir() && !clean_roots.contains(&c) {
                clean_roots.push(c);
            }
        }
    }
    clean_roots
}

pub fn repo_dir(repo: &str) -> Option<PathBuf> {
    let roots = get_registered_roots();
    let path = PathBuf::from(repo);
    if path.is_dir() {
        if let Ok(resolved) = path.canonicalize() {
            for root in &roots {
                if &resolved != root
                    && is_relative_to(&resolved, root)
                    && resolved.join("graphify-out").is_dir()
                {
                    return Some(resolved);
                }
            }
        }
    }
    let want = slugify(path.file_name().and_then(|f| f.to_str()).unwrap_or(repo));
    if !crate::common::is_safe_slug(&want) {
        return None;
    }
    for root in &roots {
        if let Ok(entries) = fs::read_dir(root) {
            for entry in entries.flatten() {
                if slugify(&entry.file_name().to_string_lossy()) == want && entry.path().is_dir() {
                    if let Ok(can) = entry.path().canonicalize() {
                        if &can != root && is_relative_to(&can, root) {
                            return Some(can);
                        }
                    }
                }
            }
        }
    }
    None
}

pub fn fmt_node(n: &Node, seed: bool) -> String {
    let loc = n.source_location.as_deref().unwrap_or("");
    let loc_clean = loc.strip_prefix('L').unwrap_or(loc);
    let file = n.source_file.as_deref().unwrap_or("");
    let where_str = if !file.is_empty() && !loc_clean.is_empty() {
        format!("{}:{}", file, loc_clean)
    } else if !file.is_empty() {
        file.to_string()
    } else {
        String::new()
    };

    let label_raw = n.label.as_deref().unwrap_or(&n.id);
    let label_clean: String = label_raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let label = if label_clean.len() <= 80 {
        label_clean
    } else {
        let mut end = 77;
        while !label_clean.is_char_boundary(end) && end > 0 {
            end -= 1;
        }
        format!("{}...", &label_clean[..end])
    };

    let comm = n.community_name.as_deref().unwrap_or("");
    let marker = if seed { '*' } else { '-' };
    format!("{} {}  {}  [{}]", marker, label, where_str, comm)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixture graph: one real parser node plus lock, minified, generated and stopword-only nodes.
    const NOISY_GRAPH: &str = r#"{
        "built_at_commit": "abc1234",
        "nodes": [
            {"id": "p", "label": "parse_tree", "file_type": "code", "source_file": "src/parser.rs"},
            {"id": "lock", "label": "package lock", "file_type": "code", "source_file": "package-lock.json"},
            {"id": "ulock", "label": "packages lock", "file_type": "code", "source_file": "Packages/packages-lock.json"},
            {"id": "cargo", "label": "parser lock", "file_type": "code", "source_file": "Cargo.lock"},
            {"id": "min", "label": "parser", "file_type": "code", "source_file": "web/parser.min.js"},
            {"id": "gen", "label": "parser_gen", "file_type": "code", "source_file": "src/generated/parser.rs"},
            {"id": "nm", "label": "parser", "file_type": "code", "source_file": "node_modules/x/parser.js"},
            {"id": "t", "label": "the_for_loop", "file_type": "code", "source_file": "src/loop.rs"}
        ],
        "links": [{"source": "p", "target": "t", "relation": "calls"}]
    }"#;

    #[test]
    fn test_seeds_skip_stopwords_and_generated_files() {
        let g = Graph::from_json_str(NOISY_GRAPH).unwrap();
        assert_eq!(g.seeds("the package lock for the parser", 6), vec!["p"]);
        assert!(g.seeds("the for", 6).is_empty());
        assert!(g.query("the for", 6).0.is_empty());
    }

    #[test]
    fn test_graph_seeds_and_directed_ppr() {
        let json_data = r#"{
            "built_at_commit": "abc1234",
            "nodes": [
                {"id": "func_a", "label": "func_a", "file_type": "code", "source_file": "src/a.py"},
                {"id": "func_b", "label": "func_b", "file_type": "code", "source_file": "src/b.py"},
                {"id": "hub_node", "label": "hub_node", "file_type": "code", "source_file": "src/hub.py"}
            ],
            "links": [
                {"source": "func_a", "target": "func_b", "relation": "calls", "confidence_score": 1.0},
                {"source": "func_b", "target": "hub_node", "relation": "calls", "confidence_score": 0.8}
            ]
        }"#;

        let g = Graph::from_json_str(json_data).unwrap();
        assert_eq!(g.degree("func_a"), 1);
        assert_eq!(g.degree("func_b"), 2);
        assert_eq!(g.degree("hub_node"), 1);

        let seeds = ["func_a".to_string()];
        let once = g.rank(&seeds, 2, 1);
        assert_eq!(once.len(), 2);
        assert_eq!(once["func_a"], PPR_RESTART);
        assert_eq!(once["func_b"], 1.0 - PPR_RESTART);
        let rank = g.rank(&seeds, 2, PPR_ITERS);
        assert!((rank.values().sum::<f64>() - 1.0).abs() < 1e-12);
        assert!(rank["func_a"] > rank["hub_node"]);
        assert_eq!(g.rank(&seeds, 0, 3)["func_a"], 1.0);

        let (ranked, edges) = g.query("func_a", 10);
        assert!(!ranked.is_empty());
        assert_eq!(ranked[0].0, "func_a");
        assert!(ranked[0].2); // is_seed

        // Directed edge: func_a -calls-> func_b
        assert!(edges
            .iter()
            .any(|(s, r, t)| s == "func_a" && r == "calls" && t == "func_b"));
    }

    /// Scale guards: a hub expands through at most EXPAND_CAP neighbours, the commit comes from the file's tail,
    /// and the parse is reused until graph.json changes.
    #[test]
    fn test_hub_cap_commit_tail_and_cache() {
        let n = EXPAND_CAP + 50;
        let mut nodes = vec![
            r#"{"id":"hub","label":"hub","file_type":"code","source_file":"core/hub.py"}"#
                .to_string(),
        ];
        let mut links = Vec::new();
        for i in 0..n {
            nodes.push(format!(
                r#"{{"id":"n{i}","label":"leaf_{i}","file_type":"code","source_file":"src/l{i}.py"}}"#
            ));
            links.push(format!(
                r#"{{"source":"n{i}","target":"hub","relation":"calls"}}"#
            ));
        }
        let json = format!(
            r#"{{"nodes":[{}],"links":[{}],"built_at_commit":"c0ffee"}}"#,
            nodes.join(","),
            links.join(",")
        );
        let g = Graph::from_json_str(&json).unwrap();
        assert_eq!(g.strongest("hub").len(), EXPAND_CAP);
        assert_eq!(g.strongest("n1").len(), 1);
        // 2 hops from the hub: hub + capped leaves, not every leaf
        assert!(g.rank(&["hub".to_string()], 2, 3).len() <= EXPAND_CAP + 1);

        let dir = std::env::temp_dir().join(format!("hive_graphscale_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("graph.json");
        fs::write(&path, &json).unwrap();
        assert_eq!(graph_commit(&path).as_deref(), Some("c0ffee"));
        let a = load_cached(&path).unwrap();
        assert!(std::sync::Arc::ptr_eq(&a, &load_cached(&path).unwrap()));
        fs::write(&path, json.replace("c0ffee", "beef")).unwrap();
        assert_eq!(
            load_cached(&path).unwrap().commit,
            "beef",
            "a changed file is re-parsed"
        );
        // commit key not in the tail: falls back to a full parse
        let head_first = format!(
            r#"{{"built_at_commit":"early","nodes":[{}]}}"#,
            nodes.join(",")
        );
        fs::write(&path, head_first).unwrap();
        assert_eq!(graph_commit(&path).as_deref(), Some("early"));
        assert_eq!(graph_commit(&dir.join("missing.json")), None);
        let _ = fs::remove_dir_all(&dir);
    }
}
