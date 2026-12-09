//! Playbook markdown: parse, render, load and atomic save.

use super::*;

pub fn parse(text: &str) -> HashMap<String, Vec<Bullet>> {
    let mut sections: HashMap<String, Vec<Bullet>> = HashMap::new();
    for &(name, _) in SECTIONS {
        sections.insert(name.to_string(), Vec::new());
    }

    // compiled once per process: SessionStart parses every playbook on its 5 ms budget
    static RE_LINE: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(
            r"^- \[([a-z]{3}-[0-9]{5})\] (?:seen=([0-9]+)(?-u:\s)+)?(?:updated=([0-9]{4}-[0-9]{2}-[0-9]{2})(?-u:\s)+)?helpful=([0-9]+)(?-u:\s)+harmful=([0-9]+)(?-u:\s)+::(?-u:\s)+(.+)$",
        )
        .unwrap()
    });
    static RE_HEADING: std::sync::LazyLock<Regex> =
        std::sync::LazyLock::new(|| Regex::new(r"^##(?-u:\s)+((?-u:\w)+)").unwrap());
    static RE_UP: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
        Regex::new(r"^updated:(?-u:\s)*([0-9]{4}-[0-9]{2}-[0-9]{2})").unwrap()
    });
    let (re_line, re_heading, re_up) = (&*RE_LINE, &*RE_HEADING, &*RE_UP);

    let mut default_updated: Option<String> = None;
    for line in text.lines() {
        if let Some(cap) = re_up.captures(line.trim()) {
            default_updated = Some(cap[1].to_string());
            break;
        }
    }

    let mut current_section: Option<String> = None;

    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(cap) = re_heading.captures(trimmed) {
            let name = cap[1].to_lowercase();
            if SECTIONS.iter().any(|&(s, _)| s == name) {
                current_section = Some(name);
            } else {
                current_section = None;
            }
            continue;
        }

        if let Some(ref sec) = current_section {
            if let Some(cap) = re_line.captures(trimmed) {
                let id = cap[1].to_string();
                let helpful = cap[4].parse::<i64>().unwrap_or(0);
                let harmful = cap[5].parse::<i64>().unwrap_or(0);
                let seen = cap
                    .get(2)
                    .and_then(|m| m.as_str().parse::<i64>().ok())
                    .unwrap_or(helpful + harmful);
                let explicit_updated = cap.get(3).map(|m| m.as_str().to_string());
                let updated = explicit_updated.clone().or_else(|| default_updated.clone());
                let content = cap[6].trim().to_string();
                sections.get_mut(sec).unwrap().push(Bullet {
                    id,
                    seen,
                    updated,
                    explicit_updated,
                    helpful,
                    harmful,
                    content,
                });
            }
        }
    }

    sections
}

pub fn render(scope: &str, sections: &HashMap<String, Vec<Bullet>>, today: &str) -> String {
    let proj = if scope == "global" { "all" } else { scope };
    let head = format!(
        "---\ntype: note\nproject: {}\nagent: claude\nstatus: active\nupdated: {}\n---\n# Playbook: {}\n\n\
        > ACE playbook. Changed only by `hive ace apply` (skill `hive-ace`).\n\
        > Do not hand-edit: delta merges keep counters and prevent context collapse.\n",
        proj, today, scope
    );

    let mut body = Vec::new();
    for &(name, _) in SECTIONS {
        body.push(format!("\n## {}\n", name));
        if let Some(bullets) = sections.get(name) {
            for b in bullets {
                if let Some(ref up) = b.explicit_updated {
                    body.push(format!(
                        "- [{}] seen={} updated={} helpful={} harmful={} :: {}",
                        b.id,
                        if b.seen > 0 {
                            b.seen
                        } else {
                            b.helpful + b.harmful
                        },
                        up,
                        b.helpful,
                        b.harmful,
                        b.content
                    ));
                } else {
                    body.push(format!(
                        "- [{}] seen={} helpful={} harmful={} :: {}",
                        b.id,
                        if b.seen > 0 {
                            b.seen
                        } else {
                            b.helpful + b.harmful
                        },
                        b.helpful,
                        b.harmful,
                        b.content
                    ));
                }
            }
        }
    }

    format!("{}{}\n", head, body.join("\n"))
}

pub fn load(vault: &Path, scope: &str) -> Result<HashMap<String, Vec<Bullet>>, String> {
    let path = scope_path(vault, scope)?;
    if path.is_file() {
        let content = fs::read_to_string(&path).map_err(|e| e.to_string())?;
        Ok(parse(&content))
    } else {
        let mut sections = HashMap::new();
        for &(name, _) in SECTIONS {
            sections.insert(name.to_string(), Vec::new());
        }
        Ok(sections)
    }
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
    let rendered = render(scope, sections, &today_str);

    let tmp = path.with_extension("tmp");
    fs::write(&tmp, rendered).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(())
}
