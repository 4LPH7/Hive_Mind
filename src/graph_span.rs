//! Where a code symbol ends. graphify records only start lines (`L12`), so impact mode reads the symbol's block
//! from the file text: brace languages by brace depth (strings, char literals and comments skipped), Python by
//! indentation. Unknown languages, and blocks that never close, give None and the caller keeps its fallback.

/// Lines scanned for one block before giving up.
const MAX_BLOCK_LINES: usize = 20_000;
/// Lines scanned from a symbol's start for the header that opens its block.
const MAX_HEADER_LINES: usize = 60;

const BRACE_EXTS: &[&str] = &[
    "rs", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "go", "c", "h", "cc", "cpp", "cxx",
    "hpp", "hh", "java", "cs", "kt", "kts", "swift", "php", "scala", "dart", "groovy", "css",
    "scss", "less",
];
const INDENT_EXTS: &[&str] = &["py", "pyi"];

/// Last line (1-based, inclusive) of the block of the symbol starting at `start` in a file with extension `ext`.
pub fn block_end(lines: &[&str], start: usize, ext: &str) -> Option<usize> {
    let ext = ext.to_ascii_lowercase();
    if start == 0 || start > lines.len() {
        return None;
    }
    if INDENT_EXTS.contains(&ext.as_str()) {
        indent_end(lines, start)
    } else if BRACE_EXTS.contains(&ext.as_str()) {
        brace_end(lines, start, ext != "rs")
    } else {
        None
    }
}

fn indent_of(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// Python: the header is the first line from `start` (decorators skipped) whose code ends with `:`; the body is
/// every following line indented deeper than the symbol, blank and comment lines included.
fn indent_end(lines: &[&str], start: usize) -> Option<usize> {
    let base = indent_of(lines[start - 1]);
    let header = (start..=lines.len().min(start + MAX_HEADER_LINES)).find(|&n| {
        let code = lines[n - 1].split(" #").next().unwrap_or("").trim_end();
        code.ends_with(':')
    })?;
    let mut end = header;
    for (i, line) in lines.iter().enumerate().skip(header).take(MAX_BLOCK_LINES) {
        let text = line.trim();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        if indent_of(line) <= base {
            break;
        }
        end = i + 1;
    }
    Some(end)
}

/// Lexer state carried across lines.
enum State {
    Code,
    BlockComment,
    /// Inside a string closed by `close` (`"`, `'`, a backtick, or `"` plus the `#`s of a Rust raw string).
    Str {
        close: String,
        raw: bool,
    },
}

/// Brace languages: the block opened by the first `{` from `start`; a `;` at depth 0 before any `{` ends a
/// declaration on that line. `quote_strings`: `'` opens a string (not Rust, where it is a char or a lifetime).
fn brace_end(lines: &[&str], start: usize, quote_strings: bool) -> Option<usize> {
    let mut state = State::Code;
    let mut depth = 0usize;
    let mut opened = false;
    for (i, line) in lines
        .iter()
        .enumerate()
        .skip(start - 1)
        .take(MAX_BLOCK_LINES)
    {
        let chars: Vec<char> = line.chars().collect();
        let mut j = 0;
        while j < chars.len() {
            let c = chars[j];
            let next = chars.get(j + 1).copied();
            match &state {
                State::BlockComment => {
                    if c == '*' && next == Some('/') {
                        state = State::Code;
                        j += 1;
                    }
                }
                State::Str { close, raw } => {
                    if !raw && c == '\\' {
                        j += 1;
                    } else if chars[j..].starts_with(&close.chars().collect::<Vec<_>>()) {
                        j += close.chars().count() - 1;
                        state = State::Code;
                    }
                }
                State::Code => match c {
                    '/' if next == Some('/') => break,
                    '/' if next == Some('*') => {
                        state = State::BlockComment;
                        j += 1;
                    }
                    '"' | '`' => state = open_string(&chars, j),
                    '\'' if quote_strings => {
                        state = State::Str {
                            close: "'".to_string(),
                            raw: false,
                        }
                    }
                    '\'' => j = skip_char_literal(&chars, j),
                    '{' => {
                        depth += 1;
                        opened = true;
                    }
                    '}' if depth > 0 => {
                        depth -= 1;
                        if opened && depth == 0 {
                            return Some(i + 1);
                        }
                    }
                    ';' if !opened && depth == 0 => return Some(i + 1),
                    _ => {}
                },
            }
            j += 1;
        }
        if !opened && i + 1 >= start + MAX_HEADER_LINES {
            return None;
        }
    }
    None
}

/// A `"` or backtick at `j` opens a string; `r"`, `r#"`, `br##"` (Rust raw strings) close on `"` plus the same `#`s.
fn open_string(chars: &[char], j: usize) -> State {
    if chars[j] == '`' {
        return State::Str {
            close: "`".to_string(),
            raw: false,
        };
    }
    let hashes = chars[..j].iter().rev().take_while(|&&c| c == '#').count();
    let before = j - hashes;
    let is_raw = before > 0
        && chars[before - 1] == 'r'
        && (before < 2 || !chars[before - 2].is_alphanumeric() || chars[before - 2] == 'b');
    if is_raw {
        State::Str {
            close: format!("\"{}", "#".repeat(hashes)),
            raw: true,
        }
    } else {
        State::Str {
            close: "\"".to_string(),
            raw: false,
        }
    }
}

/// Rust `'`: a char literal (`'x'`, `'\n'`, `'\u{7f}'`) is skipped whole; a lifetime (`'a`) is left alone.
fn skip_char_literal(chars: &[char], j: usize) -> usize {
    match chars.get(j + 1) {
        Some('\\') => chars[j + 2..]
            .iter()
            .position(|&c| c == '\'')
            .map_or(j, |p| j + 2 + p),
        Some(_) if chars.get(j + 2) == Some(&'\'') => j + 2,
        _ => j,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<&str> {
        text.lines().collect()
    }

    #[test]
    fn test_rust_blocks_skip_strings_chars_and_comments() {
        let src = lines(
            "fn a() {\n\
             \x20   let s = \"}\"; // }\n\
             \x20   let c = '}'; let l: &'static str = r#\"{ \"}\" \"#;\n\
             \x20   /* } */ if x { y() }\n\
             }\n\
             \n\
             const N: usize = 3;\n\
             struct S<'a> {\n\
             \x20   f: &'a str,\n\
             }",
        );
        assert_eq!(block_end(&src, 1, "rs"), Some(5));
        assert_eq!(block_end(&src, 7, "rs"), Some(7));
        assert_eq!(block_end(&src, 8, "rs"), Some(10));
        assert_eq!(block_end(&src, 99, "rs"), None);
    }

    #[test]
    fn test_ts_quotes_templates_and_multiline_headers() {
        let src = lines(
            "export function f(\n\
             \x20 a: string,\n\
             ): string {\n\
             \x20 const s = '}' + `${a} }`;\n\
             \x20 return s;\n\
             }\n\
             const g = () => 1;",
        );
        assert_eq!(block_end(&src, 1, "ts"), Some(6));
        assert_eq!(block_end(&src, 7, "TS"), Some(7));
    }

    #[test]
    fn test_python_blocks_by_indentation() {
        let src = lines(
            "@cache\n\
             def f(\n\
             \x20   a,\n\
             ):\n\
             \x20   x = {'k': 1}  # }\n\
             \n\
             \x20   return x\n\
             # trailing comment\n\
             class C:\n\
             \x20   def m(self):\n\
             \x20       pass\n\
             y = 1",
        );
        assert_eq!(block_end(&src, 1, "py"), Some(7));
        assert_eq!(block_end(&src, 9, "py"), Some(11));
        assert_eq!(block_end(&src, 10, "py"), Some(11));
    }

    #[test]
    fn test_unknown_language_and_unclosed_blocks_give_none() {
        assert_eq!(block_end(&lines("fn a() {\n  x"), 1, "rs"), None);
        assert_eq!(block_end(&lines("anything"), 1, "md"), None);
    }
}
