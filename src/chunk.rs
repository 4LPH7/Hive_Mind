//! Section chunks for long notes. A journal day, a project memory or the global playbook holds many unrelated
//! topics; indexed whole, BM25 length normalisation buries the one section that answers a query. Long notes
//! are indexed as one FTS row per `## ` section, and long sections are cut further at line boundaries.
//! Search keeps the best chunk per note, so results stay one row per file.

/// Bump when chunk boundaries change: an index built by another chunker version is rebuilt once.
pub const CHUNKER_VERSION: &str = "1";
/// Notes at or under this many bytes stay one row.
const LONG_NOTE_BYTES: usize = 3000;
/// Target size of a piece of a long section; a piece is cut only where a new item or paragraph starts.
const PIECE_BYTES: usize = 1200;
/// Hard cap: a piece is cut at any line once it reaches this size.
const MAX_PIECE_BYTES: usize = 2 * PIECE_BYTES;

#[derive(Debug, PartialEq)]
pub struct Chunk {
    /// Text of the `## ` heading the chunk sits under (empty before the first heading).
    pub heading: String,
    pub text: String,
}

/// A line where a new piece may begin: a list item, a numbered item, a sub-heading or a blank line.
fn starts_item(line: &str) -> bool {
    let t = line.trim_start();
    t.is_empty()
        || t.starts_with("- ")
        || t.starts_with("* ")
        || t.starts_with("### ")
        || t.split_once(". ")
            .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// True when a note of `len` bytes may be split into more than one row.
pub fn may_split(len: usize) -> bool {
    len > LONG_NOTE_BYTES
}

pub fn chunks(body: &str) -> Vec<Chunk> {
    if !may_split(body.len()) {
        return vec![Chunk {
            heading: String::new(),
            text: body.to_string(),
        }];
    }
    let mut out = Vec::new();
    let mut heading = String::new();
    let mut piece = String::new();
    let mut flush = |heading: &str, piece: &mut String| {
        if !piece.trim().is_empty() {
            out.push(Chunk {
                heading: heading.to_string(),
                text: std::mem::take(piece),
            });
        }
        piece.clear();
    };
    for line in body.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            flush(&heading, &mut piece);
            heading = h.trim().to_string();
        } else if (piece.len() >= PIECE_BYTES && starts_item(line))
            || piece.len() >= MAX_PIECE_BYTES
        {
            flush(&heading, &mut piece);
        }
        piece.push_str(line);
        piece.push('\n');
    }
    flush(&heading, &mut piece);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_notes_stay_whole() {
        let body = "# T\n\n## A\nshort\n";
        assert_eq!(
            chunks(body),
            vec![Chunk {
                heading: String::new(),
                text: body.to_string()
            }]
        );
    }

    #[test]
    fn long_notes_split_at_h2_and_long_sections_at_items() {
        let bullet = format!("- {}\n", "word ".repeat(40)); // ~200 bytes
        let mut body = String::from("# Playbook\nintro line\n## strategies\n");
        body.push_str(&bullet.repeat(12)); // ~2.4 KB section
        body.push_str("## pitfalls\n");
        body.push_str(&bullet.repeat(3));
        let cs = chunks(&body);
        assert_eq!(cs[0].heading, "");
        assert!(cs[0].text.starts_with("# Playbook"));
        let strategies: Vec<&Chunk> = cs.iter().filter(|c| c.heading == "strategies").collect();
        assert!(strategies.len() >= 2, "a 2.4 KB section is cut into pieces");
        for c in &strategies {
            assert!(c.text.len() <= MAX_PIECE_BYTES + bullet.len());
            assert!(c
                .text
                .lines()
                .all(|l| l.starts_with("- ") || l.starts_with("## ")));
        }
        assert_eq!(cs.last().unwrap().heading, "pitfalls");
        // nothing is lost: every input line lands in exactly one chunk
        let joined: String = cs.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(joined.lines().count(), body.lines().count());
    }

    #[test]
    fn a_line_without_item_breaks_is_cut_at_the_hard_cap() {
        let line = format!("{}\n", "x".repeat(100));
        let body = format!("## one\n{}", line.repeat(60)); // 6 KB, no item starts
        let cs = chunks(&body);
        assert!(cs.len() >= 2);
        assert!(cs
            .iter()
            .all(|c| c.text.len() <= MAX_PIECE_BYTES + line.len()));
    }
}
