use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

pub(super) static USE_WHEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:use when|trigger on|when)\s+([^,.;\n]+)").unwrap());

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SkillMeta {
    pub name: String,
    pub description: String,
    pub triggers: Vec<String>,
    pub path: String,
    pub root_type: String,
}

pub fn parse_skill_md(file_path: &Path, root_type: &str) -> Option<SkillMeta> {
    if !file_path.is_file() {
        return None;
    }
    let content = match fs::read_to_string(file_path) {
        Ok(c) => c,
        Err(_) => return None,
    };

    // Strip BOM
    let clean = content.strip_prefix('\u{feff}').unwrap_or(&content);

    let mut name = file_path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("unknown")
        .to_string();

    let mut description = String::new();
    let mut triggers = Vec::new();

    let lines: Vec<&str> = clean.lines().collect();
    if !lines.is_empty() && lines[0].trim() == "---" {
        let mut yaml_lines = Vec::new();
        for &line in &lines[1..] {
            if line.trim() == "---" {
                break;
            }
            yaml_lines.push(line);
        }

        let mut in_triggers = false;
        for &yl in &yaml_lines {
            let trimmed = yl.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if in_triggers {
                if trimmed.starts_with('-') {
                    triggers.push(
                        trimmed
                            .trim_start_matches('-')
                            .trim()
                            .trim_matches('\'')
                            .trim_matches('"')
                            .to_string(),
                    );
                    continue;
                } else {
                    in_triggers = false;
                }
            }

            if let Some((k, v)) = yl.split_once(':') {
                let key = k.trim().to_lowercase();
                let val = v.trim().trim_matches('\'').trim_matches('"').trim();
                match key.as_str() {
                    "name" if !val.is_empty() => name = val.to_string(),
                    "description" if !val.is_empty() => description = val.to_string(),
                    "triggers" => {
                        if !val.is_empty() {
                            for t in val.split(',') {
                                let item = t.trim().trim_matches('\'').trim_matches('"');
                                if !item.is_empty() {
                                    triggers.push(item.to_string());
                                }
                            }
                        } else {
                            in_triggers = true;
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if description.is_empty() {
        for &line in &lines {
            let s = line.trim();
            if s.starts_with("# ")
                && name
                    == file_path
                        .parent()
                        .unwrap()
                        .file_name()
                        .unwrap()
                        .to_str()
                        .unwrap()
            {
                name = s.trim_start_matches("# ").trim().to_string();
            } else if !s.is_empty() && !s.starts_with('#') && description.is_empty() {
                description = s.chars().take(300).collect();
                break;
            }
        }
    }

    if triggers.is_empty() && !description.is_empty() {
        for cap in USE_WHEN.captures_iter(&description) {
            let t = cap[1].trim().trim_matches('\'').trim_matches('"').trim();
            if t.len() > 3 {
                triggers.push(t.to_string());
            }
        }
    }

    Some(SkillMeta {
        name,
        description,
        triggers,
        path: file_path.display().to_string(),
        root_type: root_type.to_string(),
    })
}

pub fn discover_skill_roots(custom_roots: Option<&[PathBuf]>) -> Vec<(PathBuf, String)> {
    let mut roots = Vec::new();
    if let Some(custom) = custom_roots {
        for cr in custom {
            if cr.is_dir() {
                roots.push((cr.clone(), "custom".to_string()));
            }
        }
    }

    // 1. Project local roots take top priority
    if let Ok(cwd) = std::env::current_dir() {
        let proj_skills = cwd.join(".agent").join("skills");
        if proj_skills.is_dir() {
            roots.push((proj_skills, "project".to_string()));
        }
        let proj_skills_alt = cwd.join(".skills");
        if proj_skills_alt.is_dir() {
            roots.push((proj_skills_alt, "project".to_string()));
        }
        let codex_local = cwd.join(".codex").join("skills");
        if codex_local.is_dir() {
            roots.push((codex_local, "codex".to_string()));
        }
        let claude_local = cwd.join(".claude").join("skills");
        if claude_local.is_dir() {
            roots.push((claude_local, "claude".to_string()));
        }
    }

    // 2. User global roots
    let home = std::env::var("USERPROFILE")
        .or_else(|_| std::env::var("HOME"))
        .ok();
    if let Some(h_str) = home {
        let h = PathBuf::from(h_str);
        // Antigravity / Gemini
        let g_cfg = h.join(".gemini").join("config").join("skills");
        if g_cfg.is_dir() {
            roots.push((g_cfg, "antigravity".to_string()));
        }
        let g_builtin = h
            .join(".gemini")
            .join("antigravity")
            .join("builtin")
            .join("skills");
        if g_builtin.is_dir() {
            roots.push((g_builtin, "antigravity".to_string()));
        }

        let plugins_dir = h.join(".gemini").join("config").join("plugins");
        if plugins_dir.is_dir() {
            if let Ok(entries) = fs::read_dir(plugins_dir) {
                for entry in entries.flatten() {
                    let pskills = entry.path().join("skills");
                    if pskills.is_dir() {
                        roots.push((pskills, "antigravity".to_string()));
                    }
                }
            }
        }

        // Codex
        let codex_home = h.join(".codex").join("skills");
        if codex_home.is_dir() {
            roots.push((codex_home, "codex".to_string()));
        }

        // Claude
        let claude_home = h.join(".claude").join("skills");
        if claude_home.is_dir() {
            roots.push((claude_home, "claude".to_string()));
        }
    }

    roots
}

pub fn scan_skills(roots: Option<&[(PathBuf, String)]>) -> Vec<SkillMeta> {
    let default_roots;
    let roots_ref = match roots {
        Some(r) => r,
        None => {
            default_roots = discover_skill_roots(None);
            &default_roots
        }
    };

    let mut skills = Vec::new();
    let mut seen_names = HashSet::new();

    for (root_dir, root_type) in roots_ref {
        if !root_dir.is_dir() {
            continue;
        }
        if let Ok(entries) = fs::read_dir(root_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let mut skill_file = path.join("SKILL.md");
                    if !skill_file.is_file() {
                        skill_file = path.join("skill.md");
                    }
                    if skill_file.is_file() {
                        if let Some(meta) = parse_skill_md(&skill_file, root_type) {
                            if seen_names.insert(meta.name.clone()) {
                                skills.push(meta);
                            }
                        }
                    }
                } else if path.is_file()
                    && path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .map(|s| s.to_lowercase())
                        == Some("skill.md".to_string())
                {
                    if let Some(meta) = parse_skill_md(&path, root_type) {
                        if seen_names.insert(meta.name.clone()) {
                            skills.push(meta);
                        }
                    }
                }
            }
        }
    }

    skills
}

pub fn load_skill_context(file_path: &Path) -> String {
    let cand = if file_path.is_dir() {
        let s1 = file_path.join("SKILL.md");
        if s1.is_file() {
            s1
        } else {
            file_path.join("skill.md")
        }
    } else {
        file_path.to_path_buf()
    };

    if !cand.is_file() {
        return format!(
            "> [!WARNING] Skill instruction file not found: {}",
            cand.display()
        );
    }

    let text = match fs::read_to_string(&cand) {
        Ok(t) => t,
        Err(_) => return format!("> [!WARNING] Failed to read skill file: {}", cand.display()),
    };

    let name = cand
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("skill");

    let lines: Vec<&str> = text.lines().collect();
    let mut body_lines = lines.as_slice();
    if !lines.is_empty() && lines[0].trim() == "---" {
        for (i, &l) in lines.iter().enumerate().skip(1) {
            if l.trim() == "---" {
                body_lines = &lines[i + 1..];
                break;
            }
        }
    }
    let body = body_lines.join("\n").trim().to_string();

    format!(
        "> [!NOTE] Active Agent Skill: {}\n> Source: {}\n> Follow the instructions below to execute the task:\n\n{}",
        name,
        cand.display(),
        body
    )
}
