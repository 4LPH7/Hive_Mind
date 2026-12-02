use super::discovery::SkillMeta;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::sync::LazyLock;

pub(super) static TOKEN_SPLIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[^A-Za-z0-9_-]+").unwrap());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MatchResult {
    pub skill: Option<SkillMeta>,
    pub confidence: f64,
    pub is_match: bool,
}

pub const STOP_WORDS: &[&str] = &[
    "a",
    "about",
    "above",
    "after",
    "again",
    "against",
    "all",
    "am",
    "an",
    "and",
    "any",
    "are",
    "as",
    "at",
    "be",
    "because",
    "been",
    "before",
    "being",
    "below",
    "between",
    "both",
    "but",
    "by",
    "can",
    "did",
    "do",
    "does",
    "doing",
    "don",
    "down",
    "during",
    "each",
    "few",
    "for",
    "from",
    "further",
    "had",
    "has",
    "have",
    "having",
    "he",
    "her",
    "here",
    "hers",
    "herself",
    "him",
    "himself",
    "his",
    "how",
    "if",
    "in",
    "into",
    "is",
    "it",
    "its",
    "itself",
    "just",
    "me",
    "more",
    "most",
    "my",
    "myself",
    "no",
    "nor",
    "not",
    "now",
    "of",
    "off",
    "on",
    "once",
    "only",
    "or",
    "other",
    "our",
    "ours",
    "ourselves",
    "out",
    "over",
    "own",
    "same",
    "she",
    "should",
    "so",
    "some",
    "such",
    "than",
    "that",
    "the",
    "their",
    "theirs",
    "them",
    "themselves",
    "then",
    "there",
    "these",
    "they",
    "this",
    "those",
    "through",
    "to",
    "too",
    "under",
    "until",
    "up",
    "very",
    "was",
    "we",
    "were",
    "what",
    "when",
    "where",
    "which",
    "while",
    "who",
    "whom",
    "why",
    "with",
    "you",
    "your",
    "yours",
    "yourself",
    "yourselves",
    "due",
];

pub fn tokenize(text: &str) -> HashSet<String> {
    TOKEN_SPLIT
        .split(text)
        .map(|s| s.to_lowercase())
        .filter(|s| s.len() > 1 && !STOP_WORDS.contains(&s.as_str()))
        .collect()
}

pub fn match_token(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    if a.len() >= 4 && b.len() >= 4 {
        let prefix_len = a
            .chars()
            .zip(b.chars())
            .take_while(|(ca, cb)| ca == cb)
            .count();
        if prefix_len >= 4 {
            return true;
        }
    }
    false
}

pub fn score_skill(task: &str, skill: &SkillMeta) -> f64 {
    let task_lower = task.to_lowercase();
    let task_toks = tokenize(&task_lower);
    if task_toks.is_empty() {
        return 0.0;
    }

    let mut trigger_hit = false;
    let mut trigger_exact = false;
    for trig in &skill.triggers {
        let t_low = trig.to_lowercase();
        if !t_low.is_empty() && task_lower.contains(&t_low) {
            trigger_hit = true;
            trigger_exact = true;
            break;
        }
        let trig_toks = tokenize(&t_low);
        if !trig_toks.is_empty() {
            let overlap = trig_toks
                .iter()
                .filter(|tt| task_toks.iter().any(|t| match_token(tt, t)))
                .count();
            if trig_toks.is_subset(&task_toks)
                || overlap == trig_toks.len()
                || (trig_toks.len() >= 4 && overlap >= trig_toks.len() - 1)
            {
                trigger_hit = true;
                break;
            }
        }
    }

    let name_toks = tokenize(&skill.name);
    let name_overlap = if !name_toks.is_empty() {
        let hits = name_toks
            .iter()
            .filter(|n| task_toks.iter().any(|t| match_token(n, t)))
            .count();
        hits as f64 / name_toks.len() as f64
    } else {
        0.0
    };

    let desc_toks = tokenize(&skill.description);
    let desc_overlap = if !desc_toks.is_empty() {
        let hits = desc_toks
            .iter()
            .filter(|d| task_toks.iter().any(|t| match_token(d, t)))
            .count();
        hits as f64 / desc_toks.len() as f64
    } else {
        0.0
    };

    let mut score = 0.0;
    if trigger_hit {
        score += 0.65;
        if trigger_exact {
            score += 0.10;
        }
    }
    score += name_overlap * 0.45;
    score += desc_overlap * 0.25;

    score.min(1.0)
}

pub fn match_skill(task: &str, skills: &[SkillMeta], threshold: f64) -> MatchResult {
    let mut best_skill: Option<SkillMeta> = None;
    let mut best_score = 0.0;

    for s in skills {
        let sc = score_skill(task, s);
        if sc > best_score {
            best_score = sc;
            best_skill = Some(s.clone());
        }
    }

    let is_match = best_score >= threshold && best_skill.is_some();
    MatchResult {
        skill: best_skill,
        confidence: (best_score * 1000.0).round() / 1000.0,
        is_match,
    }
}
