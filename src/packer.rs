use crate::common::est_tokens;
use std::collections::HashMap;

pub struct Section<'a> {
    pub name: &'a str,
    pub text: &'a str,
    pub weight: f64,
}

pub fn default_section_weight(name: &str) -> f64 {
    match name {
        "memory" => 0.35,
        "playbook" => 0.15,
        "task_notes" => 0.20,
        "traces" => 0.10,
        "code_graph" => 0.25,
        _ => 1.0,
    }
}

/// `_memory.md` H2 headings packed first, in this order (case-insensitive prefix match).
pub const MEMORY_PRIORITY: &[&str] = &[
    "current status",
    "open problems",
    "next steps",
    "key decisions",
];

/// `body` cut before each `## ` line into (heading, block text); text before the first H2 has heading "".
pub fn split_h2(body: &str) -> Vec<(String, String)> {
    let mut blocks: Vec<(String, String)> = Vec::new();
    for line in body.lines() {
        if let Some(h) = line.strip_prefix("## ") {
            blocks.push((h.trim().to_string(), String::new()));
        } else if blocks.is_empty() {
            blocks.push((String::new(), String::new()));
        }
        if let Some((_, text)) = blocks.last_mut() {
            text.push_str(line);
            text.push('\n');
        }
    }
    blocks
}

fn memory_rank(heading: &str) -> usize {
    let h = heading.to_lowercase();
    MEMORY_PRIORITY
        .iter()
        .position(|p| h.starts_with(p))
        .unwrap_or(MEMORY_PRIORITY.len())
}

/// `_memory.md` blocks that are never dropped, whatever the budget: what is broken and what to do next.
pub const MEMORY_NEVER_DROP: &[&str] = &["open problems", "next steps"];

fn never_drop(heading: &str) -> bool {
    let h = heading.to_lowercase();
    MEMORY_NEVER_DROP.iter().any(|p| h.starts_with(p))
}

/// Fewer lines of a cut block than this say nothing: the heading and one line.
const MIN_CUT_LINES: usize = 3;

/// The H2 blocks of `body`, MEMORY_PRIORITY ones first and the rest in source order, minus as much from the end as it
/// takes for `render(kept)` to fit `allow` tokens: whole blocks, lowest priority first, and the last one to go is cut
/// at a line when part of it still fits. MEMORY_NEVER_DROP blocks always stay whole, so the result can exceed `allow`
/// when they alone do. A `[cut: ...]` line ends a cut block and a last `[dropped: ...]` line names the missing ones;
/// `render` adds the parts that are never cut.
pub fn fit_blocks(body: &str, allow: usize, render: impl Fn(&str) -> String) -> String {
    let mut blocks = split_h2(body);
    blocks.sort_by_key(|(h, _)| memory_rank(h)); // stable: source order within a rank
    let blocks: Vec<(&str, Vec<&str>)> = blocks
        .iter()
        .map(|(h, text)| {
            let name = if h.is_empty() { "(intro)" } else { h.as_str() };
            (name, text.lines().collect())
        })
        .collect();
    let show = |keep: &[usize]| {
        let (mut text, mut dropped) = (String::new(), Vec::new());
        for ((name, lines), &n) in blocks.iter().zip(keep) {
            if n == 0 {
                dropped.push(*name);
                continue;
            }
            for line in &lines[..n] {
                text.push_str(line);
                text.push('\n');
            }
            if n < lines.len() {
                text.push_str(&format!(
                    "[cut: {} more lines of {name}]\n",
                    lines.len() - n
                ));
            }
        }
        if !dropped.is_empty() {
            text.push_str(&format!("[dropped: {}]\n", dropped.join(", ")));
        }
        render(&text)
    };
    // lines kept of each block; block i is only touched once everything after it is gone
    let mut keep: Vec<usize> = blocks.iter().map(|(_, lines)| lines.len()).collect();
    for i in (0..blocks.len()).rev() {
        if never_drop(blocks[i].0) {
            continue;
        }
        let whole = show(&keep);
        if est_tokens(&whole) <= allow {
            return whole;
        }
        let (mut fits, mut over) = (0, keep[i]);
        while over - fits > 1 {
            keep[i] = (fits + over) / 2;
            if est_tokens(&show(&keep)) <= allow {
                fits = keep[i];
            } else {
                over = keep[i];
            }
        }
        keep[i] = if fits >= MIN_CUT_LINES { fits } else { 0 };
    }
    show(&keep)
}

/// `- 0007 Title` for an ADR; a title that already starts with its id is not prefixed twice.
pub(crate) fn adr_line(path: &str, title: &str) -> String {
    let id = adr_id(path);
    let rest = title
        .strip_prefix(id)
        .map(|r| r.trim_start_matches([' ', '-', ':', '.']))
        .unwrap_or(title);
    format!("- {id} {rest}")
}

const MAX_ADR_LINES: usize = 20;

/// The ADRs still in force, at most the newest MAX_ADR_LINES: a replaced decision must not read as current, and a
/// long list pushed the project memory out of the budget. `rows` are (path, title, status, updated) by path.
pub(crate) fn adr_list(rows: &[(String, String, String, String)]) -> String {
    let live: Vec<_> = rows
        .iter()
        .filter(|r| !matches!(r.2.as_str(), "superseded" | "archived"))
        .collect();
    let older = live.len().saturating_sub(MAX_ADR_LINES);
    let mut lines: Vec<String> = live[older..].iter().map(|r| adr_line(&r.0, &r.1)).collect();
    if older > 0 {
        lines.push(format!(
            "({older} older ADRs not listed; hive_search finds them)"
        ));
    }
    lines.join("\n")
}

/// `0007` for `projects/x/adrs/0007-some-title.md`; the file stem when it has no leading number.
fn adr_id(path: &str) -> &str {
    let stem = std::path::Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(path);
    stem.split('-').next().unwrap_or(stem)
}

/// The block that opens a context pack with parts missing: `(part, why)`, parts with the same reason together. Never
/// cut, because an agent takes a part that is silently absent for "nothing is known".
pub fn missing_note(missing: &[(&str, String)]) -> String {
    let mut reasons: Vec<(&str, Vec<&str>)> = Vec::new();
    for (part, why) in missing {
        match reasons.iter_mut().find(|(w, _)| w == why) {
            Some((_, parts)) => parts.push(part),
            None => reasons.push((why, vec![part])),
        }
    }
    if reasons.is_empty() {
        return String::new();
    }
    let lines = reasons
        .iter()
        .map(|(why, parts)| format!("\n> - {}: {why}", parts.join(", ")));
    format!(
        "> [!WARNING] Missing from this context:{}",
        lines.collect::<String>()
    )
}

/// Tokens for the memory section: at least its weight share of `budget`, and everything the non-empty
/// `others` leave when they are small. The others are then packed into what memory did not use.
pub fn memory_allowance(budget: usize, others: &[Section]) -> usize {
    let active: Vec<&Section> = others
        .iter()
        .filter(|s| !s.text.trim().is_empty())
        .collect();
    let w_mem = default_section_weight("memory");
    let w_sum = w_mem + active.iter().map(|s| s.weight).sum::<f64>();
    let share = (budget as f64 * w_mem / w_sum).floor() as usize;
    // each with the blank line before it
    let rest: usize = active.iter().map(|s| est_tokens(s.text) + 1).sum();
    share.max(budget.saturating_sub(rest))
}

pub fn pack(sections: &[Section], budget: usize) -> String {
    if sections.is_empty() || budget == 0 {
        return String::new();
    }

    let active: Vec<&Section> = sections
        .iter()
        .filter(|s| !s.text.trim().is_empty())
        .collect();

    if active.is_empty() {
        return String::new();
    }

    let costs: HashMap<&str, usize> = active
        .iter()
        .map(|s| (s.name, est_tokens(s.text)))
        .collect();

    // Reserve a complete first item for each framed section before sharing the rest by weight.
    // A heading, trust label and truncation notice alone tell the next agent nothing.
    const SUFFIX: &str = "\n...[truncated to budget]";
    let mut alloc = HashMap::new();
    let mut surplus = budget;
    let mut omitted = Vec::new();
    let active: Vec<_> = active
        .into_iter()
        .filter(|s| {
            let mut minimum = 0;
            if s.text.starts_with("## ")
                && s.text
                    .lines()
                    .nth(1)
                    .is_some_and(|l| l.starts_with("> [!NOTE]"))
            {
                // The graph also has a freshness line and a blank line before its first symbol.
                let lines = if s.name == "code_graph" { 5 } else { 3 };
                let first = s.text.lines().take(lines).collect::<Vec<_>>().join("\n");
                minimum = costs[s.name].min(est_tokens(&first) + est_tokens(SUFFIX));
            }
            let separator = usize::from(!alloc.is_empty());
            if minimum + separator > surplus {
                omitted.push(s.name);
                return false;
            }
            alloc.insert(s.name, minimum);
            surplus -= minimum + separator;
            true
        })
        .collect();

    while surplus > 0 {
        let unsatisfied: Vec<&&Section> = active
            .iter()
            .filter(|s| costs[s.name] > alloc[s.name])
            .collect();

        if unsatisfied.is_empty() {
            break;
        }

        let u_w_sum: f64 = unsatisfied.iter().map(|s| s.weight).sum();
        let safe_u_w_sum = if u_w_sum <= 0.0 { 1.0 } else { u_w_sum };

        let mut distributed = 0;
        for s in &unsatisfied {
            let share = (surplus as f64 * (s.weight / safe_u_w_sum))
                .max(1.0)
                .floor() as usize;
            let needed = costs[s.name] - alloc[s.name];
            let rem = surplus - distributed;
            let add = needed.min(rem.min(share));
            *alloc.get_mut(s.name).unwrap() += add;
            distributed += add;
            if distributed >= surplus {
                break;
            }
        }
        if distributed == 0 {
            break;
        }
        surplus -= distributed;
    }

    let mut out: Vec<String> = Vec::new();

    for &s in &active {
        let al = alloc[s.name];
        let c = costs[s.name];
        if al < 15 && c > al {
            omitted.push(s.name);
            continue;
        }
        if c <= al {
            out.push(s.text.trim().to_string());
        } else {
            let suffix = SUFFIX;
            let suffix_tokens = est_tokens(suffix);
            let avail_tokens = if al > suffix_tokens {
                al - suffix_tokens
            } else {
                1
            };
            let lines: Vec<&str> = s.text.trim().lines().collect();
            let mut low = 0usize;
            let mut high = lines.len();
            let mut best = 0usize;

            while low <= high {
                let mid = (low + high) / 2;
                let cand = lines[..mid].join("\n");
                if est_tokens(&cand) <= avail_tokens {
                    best = mid;
                    low = mid + 1;
                } else {
                    if mid == 0 {
                        break;
                    }
                    high = mid - 1;
                }
            }

            if best > 0 {
                let truncated = format!("{}{}", lines[..best].join("\n"), suffix);
                out.push(truncated);
            } else {
                let chars = avail_tokens * 3;
                let mut safe_chars = chars.min(s.text.len());
                while safe_chars > 0 && !s.text.is_char_boundary(safe_chars) {
                    safe_chars -= 1;
                }
                let truncated = format!("{}{}", &s.text[..safe_chars], suffix);
                out.push(truncated);
            }
        }
    }

    let mut result = out.join("\n\n");
    if !omitted.is_empty() {
        let separator = if result.is_empty() { "" } else { "\n\n" };
        let notice = format!("{separator}[omitted_sections: {}]", omitted.join(", "));
        if est_tokens(&result) + est_tokens(&notice) <= budget {
            result.push_str(&notice);
        } else if result.is_empty() {
            result.push('…');
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fit_blocks_orders_and_drops_lowest_priority() {
        let long = "word ".repeat(200);
        let body =
            format!("# T {long}\n## Notes\n{long}\n## Next steps\nx\n## Current status\ns\n");
        let all = fit_blocks(&body, 10_000, |t| t.to_string());
        assert_eq!(
            all,
            format!("## Current status\ns\n## Next steps\nx\n# T {long}\n## Notes\n{long}\n")
        );
        let want = "## Current status\ns\n## Next steps\nx\n[dropped: (intro), Notes]\n";
        assert_eq!(fit_blocks(&body, est_tokens(want), |t| t.to_string()), want);
    }

    #[test]
    fn test_fit_blocks_never_drops_open_problems_or_next_steps() {
        let long = "word ".repeat(300);
        let body = format!(
            "## Current status\n{long}\n## Open problems\nbug\n## Next steps\nfix it\n## Notes\n{long}\n"
        );
        // A budget too small even for the pinned blocks still keeps them and drops everything else.
        let out = fit_blocks(&body, 1, |t| t.to_string());
        assert_eq!(
            out,
            "## Open problems\nbug\n## Next steps\nfix it\n[dropped: Current status, Notes]\n"
        );
    }

    #[test]
    fn test_pack_empty() {
        assert_eq!(pack(&[], 1000), "");
    }

    #[test]
    fn test_pack_quota_distribution() {
        let sec1 = Section {
            name: "memory",
            text: "Short memory",
            weight: 0.35,
        };
        let sec2 = Section {
            name: "playbook",
            text: "Short playbook",
            weight: 0.15,
        };
        let res = pack(&[sec1, sec2], 1500);
        assert!(res.contains("Short memory"));
        assert!(res.contains("Short playbook"));
    }

    #[test]
    fn test_pack_truncation_and_omitted() {
        let long_text = (0..500)
            .map(|i| format!("Line {i} with substantial detailed technical text"))
            .collect::<Vec<_>>()
            .join("\n");
        let sec1 = Section {
            name: "memory",
            text: &long_text,
            weight: 0.35,
        };
        let sec2 = Section {
            name: "playbook",
            text: "Playbook rule",
            weight: 0.15,
        };
        let res = pack(&[sec1, sec2], 100);
        assert!(res.contains("...[truncated to budget]"));
    }
}
