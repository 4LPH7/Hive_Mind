//! Playbook markdown: parse, load and atomic save. Saving changes only what hive wrote.

use super::*;

const HOW: &str = "> ACE playbook. Changed only by `hive ace apply` (skill `hive-ace`).";

/// No honest lesson gets this many votes. The cap keeps a hand-written number from overflowing the ranking.
const MAX_COUNT: i64 = 1_000_000;

/// What one line of a playbook is to hive.
pub(crate) enum Row {
    /// With the section it stands in.
    Lesson(&'static str, Bullet),
    /// A list item in a lesson section that is not in the lesson format, so no agent ever sees it. So are two lessons
    /// that ended up on one line: the second would pass for part of the first.
    Unread,
    Other,
}

/// The lesson section a `## ` heading opens (Some(None): a section of someone's own); None for any other line.
fn heading(line: &str) -> Option<Option<&'static str>> {
    static RE: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"^##(?-u:\s)+((?-u:\w)+)").unwrap());
    let name = RE.captures(line.trim())?[1].to_lowercase();
    Some(SECTIONS.iter().find(|(s, _)| *s == name).map(|(s, _)| *s))
}

/// Every line of a playbook with what it is.
pub(crate) fn rows(text: &str) -> Vec<(&str, Row)> {
    // compiled once per process: SessionStart parses every playbook on its 5 ms budget
    static RE_LINE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(
            r"^- \[([a-z]{3}-[0-9]{5})\] (?:seen=([0-9]+)(?-u:\s)+)?(?:updated=([0-9]{4}-[0-9]{2}-[0-9]{2})(?-u:\s)+)?helpful=([0-9]+)(?-u:\s)+harmful=([0-9]+)(?-u:\s)+::(?-u:\s)+(.+)$",
        )
        .unwrap()
    });
    static RE_INNER: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"- \[[a-z]{3}-[0-9]{5}\] (?:seen|updated|helpful)=").unwrap()
    });
    static RE_UP: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"^updated:(?-u:\s)*([0-9]{4}-[0-9]{2}-[0-9]{2})").unwrap()
    });
    let default_updated = text
        .lines()
        .find_map(|l| RE_UP.captures(l.trim()))
        .map(|c| c[1].to_string());
    let count = |m: Option<regex::Match>| {
        m.map(|m| {
            m.as_str()
                .parse::<i64>()
                .unwrap_or(MAX_COUNT)
                .min(MAX_COUNT)
        })
    };
    let mut section = None;
    let mut read = |line: &str| {
        if let Some(found) = heading(line) {
            section = found;
            return Row::Other;
        }
        let Some(section) = section else {
            return Row::Other;
        };
        let lesson = RE_LINE.captures(line.trim());
        let Some(cap) = lesson.filter(|c| !RE_INNER.is_match(&c[6])) else {
            return match line.starts_with("- ") || line.starts_with("* ") {
                true => Row::Unread,
                false => Row::Other,
            };
        };
        let helpful = count(cap.get(4)).unwrap_or(0);
        let harmful = count(cap.get(5)).unwrap_or(0);
        let explicit_updated = cap.get(3).map(|m| m.as_str().to_string());
        let bullet = Bullet {
            id: cap[1].to_string(),
            seen: count(cap.get(2)).unwrap_or(helpful + harmful),
            updated: explicit_updated.clone().or(default_updated.clone()),
            explicit_updated,
            helpful,
            harmful,
            content: cap[6].trim().to_string(),
        };
        Row::Lesson(section, bullet)
    };
    text.lines().map(|line| (line, read(line))).collect()
}

pub fn parse(text: &str) -> HashMap<String, Vec<Bullet>> {
    let mut sections: HashMap<String, Vec<Bullet>> = SECTIONS
        .iter()
        .map(|(name, _)| (name.to_string(), Vec::new()))
        .collect();
    for (_, row) in rows(text) {
        if let Row::Lesson(section, bullet) = row {
            sections.get_mut(section).unwrap().push(bullet);
        }
    }
    sections
}

fn lesson_line(b: &Bullet) -> String {
    let seen = match b.seen > 0 {
        true => b.seen,
        false => b.helpful + b.harmful,
    };
    let updated = b.explicit_updated.as_ref();
    let updated = updated.map_or(String::new(), |d| format!(" updated={d}"));
    format!(
        "- [{}] seen={seen}{updated} helpful={} harmful={} :: {}",
        b.id, b.helpful, b.harmful, b.content
    )
}

/// `text` with its lessons brought up to `sections`: a lesson line is rewritten where it stands or dropped, a new
/// lesson goes to the end of its section, and the header gets today's date. Every other line is someone's own and stays
/// as it is. A text without a header (a new playbook has none) gets hive's.
fn update(text: &str, scope: &str, sections: &HashMap<String, Vec<Bullet>>, today: &str) -> String {
    let mut left = sections.clone();
    let mut out: Vec<String> = Vec::new();
    if !text.trim_start_matches('\u{feff}').starts_with("---") {
        let project = if scope == "global" { "all" } else { scope };
        let head = format!(
            "---\ntype: note\nproject: {project}\nagent: claude\nstatus: active\nupdated: {today}\n---\n\
             # Playbook: {scope}\n\n{HOW}\n\
             > Do not hand-edit: delta merges keep counters and prevent context collapse."
        );
        out.extend(head.lines().map(str::to_string));
    }
    for (line, row) in rows(text) {
        let Row::Lesson(section, old) = row else {
            // hive wrote this one too, and playbooks of its Python days still name a script that is gone
            let how = line.starts_with("> ACE playbook. Changed only by ");
            out.push(if how { HOW } else { line }.to_string());
            continue;
        };
        let of_section = left.entry(section.to_string()).or_default();
        if let Some(i) = of_section.iter().position(|b| b.id == old.id) {
            out.push(lesson_line(&of_section.remove(i)));
        }
    }
    let header = out.iter().skip(1).position(|l| l.trim_end() == "---");
    let header = &mut out[..header.map_or(0, |i| i + 1)];
    if let Some(line) = header.iter_mut().find(|l| l.starts_with("updated:")) {
        *line = format!("updated: {today}");
    }
    for (name, _) in SECTIONS {
        let start = match out.iter().rposition(|l| heading(l) == Some(Some(name))) {
            Some(i) => i,
            None => {
                out.extend([String::new(), format!("## {name}"), String::new()]);
                out.len() - 2
            }
        };
        let new = left.remove(*name).unwrap_or_default();
        if new.is_empty() {
            continue;
        }
        // after the last line of the section that says something; a blank line sets lessons off from other text
        let rest = &out[start + 1..];
        let end = rest.iter().position(|l| heading(l).is_some());
        let end = start + 1 + end.unwrap_or(rest.len());
        let last = out[..end].iter().rposition(|l| !l.trim().is_empty());
        let mut at = last.unwrap_or(start) + 1;
        if !out[at - 1].starts_with("- [") {
            if at == end {
                out.insert(at, String::new());
            }
            at += 1;
        }
        out.splice(at..at, new.iter().map(lesson_line));
    }
    out.join("\n") + "\n"
}

/// A playbook that holds `sections` and nothing else.
pub fn render(scope: &str, sections: &HashMap<String, Vec<Bullet>>, today: &str) -> String {
    update("", scope, sections, today)
}

pub fn load(vault: &Path, scope: &str) -> Result<HashMap<String, Vec<Bullet>>, String> {
    let text = crate::vault_files::read_optional(&scope_path(vault, scope)?)?;
    Ok(parse(&text.unwrap_or_default()))
}

pub fn save(
    vault: &Path,
    scope: &str,
    sections: &HashMap<String, Vec<Bullet>>,
    today: Option<&str>,
) -> Result<(), String> {
    let path = scope_path(vault, scope)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let today_str = today
        .map(|t| t.to_string())
        .unwrap_or_else(|| chrono::Local::now().format("%Y-%m-%d").to_string());
    let old = crate::vault_files::read_optional(&path)?.unwrap_or_default();
    let rendered = update(&old, scope, sections, &today_str);

    let tmp = path.with_extension("tmp");
    fs::write(&tmp, rendered).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(())
}
