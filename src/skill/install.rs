use super::audit::{audit_skill_safety, files_under};
use super::remote::{clean_remote_text, find_npx};
use regex::Regex;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

/// npm package name rules: optional `@scope/`, lowercase `[a-z0-9._-]`, first char alphanumeric
/// (no leading `.`, `_` or `-`, so a name can never read as an option). Length is checked separately.
pub(super) static PACKAGE_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:@[a-z0-9][a-z0-9._-]*/)?[a-z0-9][a-z0-9._-]*$").unwrap());
pub(super) const MAX_PACKAGE_NAME_LEN: usize = 214;

/// True when `name` is a plain npm package name, safe to pass to `npx skills add`.
pub fn is_valid_package_name(name: &str) -> bool {
    let last = name.rsplit('/').next().unwrap_or(name);
    name.len() <= MAX_PACKAGE_NAME_LEN
        && PACKAGE_NAME.is_match(name)
        && !crate::common::is_windows_reserved_name(last)
}

/// `root/slug`, once `slug` is a safe, non-reserved single segment and the result is a direct child of `root`.
pub(super) fn skill_dest(root: &Path, slug: &str) -> Result<PathBuf, String> {
    if !crate::common::is_safe_slug(slug) || crate::common::is_windows_reserved_name(slug) {
        return Err(format!("unsafe skill directory name {slug:?}"));
    }
    let dest = root.join(slug);
    if dest.parent() != Some(root) {
        return Err(format!("skill directory {dest:?} escapes {root:?}"));
    }
    Ok(dest)
}

pub fn install_skill(
    package_name: &str,
    target_dir: Option<&Path>,
    dry_run: bool,
) -> Result<PathBuf, String> {
    install_skill_with_npx(package_name, target_dir, dry_run, find_npx())
}

/// `install_skill` with the npx to run given explicitly (None: npx not found). Lets tests use a fake npx
/// instead of reaching the network.
pub fn install_skill_with_npx(
    package_name: &str,
    target_dir: Option<&Path>,
    dry_run: bool,
    npx: Option<PathBuf>,
) -> Result<PathBuf, String> {
    if !is_valid_package_name(package_name) {
        return Err(format!("invalid package name {package_name:?}"));
    }
    let dest_dir = if let Some(td) = target_dir {
        // The caller's directory gets the same check: one safe segment directly under its parent.
        if td
            .components()
            .any(|c| matches!(c, Component::CurDir | Component::ParentDir))
        {
            return Err(format!("skill directory {td:?} contains . or .."));
        }
        let (Some(root), Some(slug)) = (td.parent(), td.file_name().and_then(|n| n.to_str()))
        else {
            return Err(format!("skill directory {td:?} has no parent or name"));
        };
        skill_dest(root, slug)?
    } else {
        let slug = package_name.trim_start_matches('@').replace('/', "-");
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        skill_dest(&cwd.join(".agent").join("skills"), &slug)?
    };

    if dry_run {
        return Ok(dest_dir);
    }

    let npx_bin = match npx {
        Some(b) => b,
        None => return Err("npx not found on PATH; cannot install skill".to_string()),
    };

    let staging_base = std::env::temp_dir().join(format!(
        "hive-skill-stage-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let staging_dir = staging_base.join("skill");
    if let Err(e) = fs::create_dir_all(&staging_dir) {
        return Err(format!("failed to create staging directory: {}", e));
    }

    let mut child = match std::process::Command::new(npx_bin)
        .args([
            "--yes",
            "skills",
            "add",
            "--dest",
            &staging_dir.display().to_string(),
            // is_valid_package_name: never starts with `-`; the staging dir is an absolute path.
            package_name,
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            let _ = fs::remove_dir_all(&staging_base);
            return Err(format!("failed to run npx skills add: {}", e));
        }
    };

    let start = std::time::Instant::now();
    let timeout = std::time::Duration::from_secs(30);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = fs::remove_dir_all(&staging_base);
                    return Err("npx skills add timed out after 30s".to_string());
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => {
                let _ = fs::remove_dir_all(&staging_base);
                return Err(format!("error waiting on npx skills add: {}", e));
            }
        }
    };

    if let Some(s) = status {
        if !s.success() {
            let stderr = child
                .wait_with_output()
                .map(|o| String::from_utf8_lossy(&o.stderr).to_string())
                .unwrap_or_default();
            let _ = fs::remove_dir_all(&staging_base);
            return Err(format!(
                "skills add failed: {}",
                clean_remote_text(stderr.trim(), 500)
            ));
        }
    } else {
        let _ = fs::remove_dir_all(&staging_base);
        return Err("skills add process failed to execute".to_string());
    }

    let (is_safe, reason) = audit_skill_safety(&staging_dir);
    if !is_safe {
        let _ = fs::remove_dir_all(&staging_base);
        return Err(format!(
            "Security audit failed: {}",
            reason.unwrap_or_default()
        ));
    }

    // Staging and audit passed; copy files into dest_dir safely
    if let Err(e) = fs::create_dir_all(&dest_dir) {
        let _ = fs::remove_dir_all(&staging_base);
        return Err(format!("failed to create skill directory: {}", e));
    }

    for p in files_under(&staging_dir) {
        if let Ok(rel) = p.strip_prefix(&staging_dir) {
            let target_p = dest_dir.join(rel);
            if let Some(parent) = target_p.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::copy(&p, target_p);
        }
    }
    let _ = fs::remove_dir_all(&staging_base);

    // Pin package with SHA-256 tree hash in .skill-lock.json
    let mut file_entries = Vec::new();
    for p in files_under(&dest_dir) {
        if p.file_name().and_then(|n| n.to_str()) == Some(".skill-lock.json") {
            continue;
        }
        if let Ok(bytes) = fs::read(&p) {
            let rel = p
                .strip_prefix(&dest_dir)
                .map(|r| r.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            file_entries.push(serde_json::json!({
                "path": rel,
                "sha256": crate::common::sha256(&bytes)
            }));
        }
    }
    let lock_data = serde_json::json!({
        "package": package_name,
        "installed_path": dest_dir.display().to_string(),
        "installed_at": chrono::Utc::now().to_rfc3339(),
        "files": file_entries
    });
    let _ = fs::write(
        dest_dir.join(".skill-lock.json"),
        serde_json::to_string_pretty(&lock_data).unwrap_or_default(),
    );

    Ok(dest_dir)
}
