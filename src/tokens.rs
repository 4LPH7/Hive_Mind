//! Shared word splitting and the one English stopword list. A leaf used by ace selection, graph search, index
//! search and the miner.

/// Lowercased ASCII-alphanumeric words of at least `min_len` bytes, in order.
pub fn alnum_words(text: &str, min_len: usize) -> Vec<String> {
    text.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| w.len() >= min_len)
        .map(str::to_lowercase)
        .collect()
}

/// Chinese, Japanese and Korean, where 2 letters often are a word.
fn is_cjk(c: char) -> bool {
    matches!(c, '\u{1100}'..='\u{11FF}' | '\u{3005}'..='\u{3007}' | '\u{3040}'..='\u{31FF}' | '\u{3400}'..='\u{4DBF}'
        | '\u{4E00}'..='\u{9FFF}' | '\u{AC00}'..='\u{D7AF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF66}'..='\u{FFDC}'
        | '\u{20000}'..='\u{3FFFF}')
}

fn is_latin(c: char) -> bool {
    c.is_ascii_alphanumeric()
        || matches!(c, '\u{AA}' | '\u{BA}' | '\u{C0}'..='\u{24F}' | '\u{1E00}'..='\u{1EFF}' | '\u{FF10}'..='\u{FF5A}')
}

/// Pieces of all words with letters outside Latin, for search. Japanese, Chinese and Thai do not mark where a word ends,
/// and Korean, Russian, Greek, Arabic or Hindi change its ending, so looking up whole words finds little there. The pieces
/// overlap: 2 letters long in Chinese, Japanese and Korean, else 3. A Latin word gives none, unless it touches such
/// letters without a space (`SQLiteを`), which hides it from word search.
pub fn grams(text: &str) -> Vec<String> {
    static MARKS: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"\p{M}+").unwrap());
    let foreign = |c: char| c.is_alphanumeric() && !is_latin(c);
    let mut out = Vec::new();
    if !text.contains(foreign) {
        return out;
    }
    // vowel signs and accents separate words for SQLite, so they cannot be part of a piece
    let text = MARKS.replace_all(text, "").to_lowercase();
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.contains(foreign))
    {
        let letters: Vec<char> = word.chars().collect();
        for run in letters.chunk_by(|a, b| (is_latin(*a), is_cjk(*a)) == (is_latin(*b), is_cjk(*b)))
        {
            let size = match run[0] {
                c if is_latin(c) => run.len(),
                c if is_cjk(c) => 2,
                _ => 3,
            };
            out.extend(run.windows(size.min(run.len())).map(String::from_iter));
        }
    }
    out
}

/// The part of `text` that shares most pieces with a question: the number of its line, counted from 0, and at most
/// PART_CHARS of it. None when no line shares any.
pub fn best_part(
    text: &str,
    wanted: &std::collections::HashSet<String>,
) -> Option<(usize, String)> {
    const PART_CHARS: usize = 120;
    let mut best = (0, None);
    for (i, line) in text.lines().enumerate() {
        let letters: Vec<char> = line.trim().chars().collect();
        for part in letters.chunks(PART_CHARS) {
            let part = String::from_iter(part);
            let found: std::collections::HashSet<String> = grams(&part).into_iter().collect();
            let shared = found.intersection(wanted).count();
            if shared > best.0 {
                best = (shared, Some((i, part)));
            }
        }
    }
    best.1
}

/// English function words that carry no topic. Lowercase; compare with `is_stopword`.
pub const STOPWORDS: &[&str] = &[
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
    "could",
    "did",
    "do",
    "does",
    "doing",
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
    "i",
    "if",
    "in",
    "into",
    "is",
    "it",
    "its",
    "itself",
    "me",
    "more",
    "most",
    "my",
    "myself",
    "no",
    "nor",
    "not",
    "of",
    "off",
    "on",
    "once",
    "only",
    "or",
    "other",
    "ought",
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
    "would",
    "you",
    "your",
    "yours",
    "yourself",
    "yourselves",
];

/// True when `word` (any case) is in STOPWORDS.
pub fn is_stopword(word: &str) -> bool {
    STOPWORDS.contains(&word.to_lowercase().as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopword_check_ignores_case() {
        assert!(is_stopword("The") && is_stopword("how"));
        assert!(!is_stopword("kettle"));
    }

    #[test]
    fn grams_cut_only_what_word_search_cannot_handle() {
        let g = |text: &str| grams(text).join(" ");
        assert_eq!(g("Plain text, Zürich, naïve, 15 €, x_1"), "");
        assert_eq!(g("設定を変更"), "設定 定を を変 変更");
        // a Latin word without a space before it is no word of its own for SQLite
        assert_eq!(g("SQLiteを選ぶ (SQLite)"), "sqlite を選 選ぶ");
        assert_eq!(g("Базу и"), "баз азу и");
        assert_eq!(g("검색을"), "검색 색을");
        // vowel signs and accents go: SQLite takes them for spaces
        assert_eq!(g("ที่นี่ हिन्दी"), "ทน हनद");
        assert_eq!(g("字"), "字");
    }

    #[test]
    fn best_part_is_the_line_that_shares_most() {
        let wanted: std::collections::HashSet<String> = grams("設定の変更").into_iter().collect();
        let text = format!(
            "# 覚え書き\nplain\n設定です\n{}設定の変更\n変更",
            "長".repeat(200)
        );
        let (line, part) = best_part(&text, &wanted).unwrap();
        assert_eq!((line, part.chars().count()), (3, 85));
        assert!(part.ends_with("設定の変更"));
        assert_eq!(best_part("nothing\nhere", &wanted), None);
    }
}
