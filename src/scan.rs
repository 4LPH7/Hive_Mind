//! What this PC already has, so that setup can suggest it: Obsidian's vaults and the folders that hold repositories. Names and
//! counts only, nothing is opened or sent.

use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Counting stops here: a suggestion needs no exact number.
const ENOUGH: usize = 5000;

#[derive(Debug, PartialEq, Serialize)]
pub struct Place {
    pub path: String,
    /// Notes of a vault, or repositories of a projects folder.
    pub count: usize,
    /// The folder exists.
    pub there: bool,
    pub obsidian: bool,
}

#[derive(Debug, Serialize)]
pub struct Scan {
    /// The best first. At least one each, which may not exist yet.
    pub vaults: Vec<Place>,
    pub projects: Vec<Place>,
}

pub fn scan(home: &Path) -> Scan {
    scan_in(home, &obsidian_list(), &fixed_drives())
}

/// Obsidian's own file with its vaults, empty when there is none.
fn obsidian_list() -> String {
    let roaming = std::env::var_os("APPDATA").map(PathBuf::from);
    let file = roaming.map(|dir| dir.join("obsidian/obsidian.json"));
    file.and_then(|f| fs::read_to_string(f).ok())
        .unwrap_or_default()
}

/// Obsidian opens links into this vault.
pub fn obsidian_has(vault: &Path) -> bool {
    let Ok(vault) = vault.canonicalize() else {
        return false;
    };
    let mut known = obsidian_vaults(&obsidian_list()).into_iter();
    known.any(|v| v.canonicalize().is_ok_and(|v| v == vault))
}

fn scan_in(home: &Path, obsidian: &str, drives: &[PathBuf]) -> Scan {
    let mut vaults: Vec<Place> = obsidian_vaults(obsidian)
        .into_iter()
        .filter(|p| p.is_dir())
        .map(|p| vault(&p, true))
        .collect();
    vaults.sort_by_key(|v| std::cmp::Reverse(v.count));
    let usual = home.join("Documents").join("Vault");
    if !vaults.iter().any(|v| Path::new(&v.path) == usual) {
        vaults.push(vault(&usual, false));
    }

    let in_home = [
        "Projects",
        "source/repos",
        "dev",
        "code",
        "src",
        "repos",
        "git",
        "GitHub",
        "Documents/GitHub",
    ];
    let on_drive = ["Projects", "dev", "code", "src", "repos", "git"];
    let places = in_home.iter().map(|d| home.join(d));
    let places = places.chain(drives.iter().flat_map(|r| on_drive.map(|d| r.join(d))));
    let mut seen = BTreeSet::new();
    let mut projects: Vec<Place> = places
        // the name as it is on the disk: Windows finds PROJECTS for Projects
        .filter_map(|p| Some((real_name(&p)?, p)))
        .filter(|(real, _)| seen.insert(real.clone()))
        .map(|(real, _)| folder(&real))
        .filter(|p| p.count > 0)
        .collect();
    projects.sort_by_key(|p| std::cmp::Reverse(p.count));
    if projects.is_empty() {
        projects.push(folder(&home.join("Projects")));
    }
    Scan { vaults, projects }
}

/// The paths in Obsidian's own list of vaults.
fn obsidian_vaults(list: &str) -> Vec<PathBuf> {
    let all: Value = serde_json::from_str(list).unwrap_or_default();
    let vaults = all["vaults"].as_object();
    let path = |v: &Value| v["path"].as_str().map(PathBuf::from);
    vaults
        .into_iter()
        .flat_map(|v| v.values())
        .filter_map(path)
        .filter(|p| p.is_absolute())
        .collect()
}

pub fn vault(path: &Path, obsidian: bool) -> Place {
    Place {
        path: path.display().to_string(),
        count: notes(path),
        there: path.is_dir(),
        obsidian: obsidian || path.join(".obsidian").is_dir(),
    }
}

pub fn folder(path: &Path) -> Place {
    let entries = fs::read_dir(path).into_iter().flatten().flatten();
    Place {
        path: path.display().to_string(),
        count: entries
            .take(ENOUGH)
            .filter(|e| e.path().join(".git").exists())
            .count(),
        there: path.is_dir(),
        obsidian: false,
    }
}

fn notes(vault: &Path) -> usize {
    let (mut folders, mut found, mut looked) = (vec![vault.to_path_buf()], 0, 0);
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            looked += 1;
            if looked > ENOUGH * 4 || found >= ENOUGH {
                return found;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            match entry.file_type() {
                Ok(t) if t.is_dir() && !crate::vault_files::skip_dir(&name, folder == vault) => {
                    folders.push(entry.path());
                }
                Ok(t) if t.is_file() && name.to_lowercase().ends_with(".md") => found += 1,
                _ => {}
            }
        }
    }
    found
}

/// `path` with the last name as it is written on the disk. None: there is no such folder.
fn real_name(path: &Path) -> Option<PathBuf> {
    let wanted = path.file_name()?.to_string_lossy().to_lowercase();
    let mut entries = fs::read_dir(path.parent()?).ok()?.flatten();
    let found = entries
        .find(|e| e.file_name().to_string_lossy().to_lowercase() == wanted && e.path().is_dir())?;
    (found.path() == path || cfg!(windows)).then(|| found.path())
}

/// Only disks inside this PC: asking for a network drive that is away can take many seconds.
#[cfg(windows)]
fn fixed_drives() -> Vec<PathBuf> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    const DRIVE_FIXED: u32 = 3;
    let fixed = |root: &String| {
        let wide: Vec<u16> = root.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` ends with a zero and lives until the call returns; the function only reads it.
        unsafe { GetDriveTypeW(wide.as_ptr()) == DRIVE_FIXED }
    };
    let roots = ('C'..='Z').map(|c| format!("{c}:\\"));
    roots.filter(fixed).map(PathBuf::from).collect()
}

#[cfg(not(windows))]
fn fixed_drives() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_suggestions_come_from_what_is_there() {
        let root = std::env::temp_dir().join(format!("hive-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (home, drive, notes) = (root.join("home"), root.join("d"), root.join("My notes"));
        for repo in ["PROJECTS/a", "PROJECTS/b"] {
            fs::create_dir_all(drive.join(repo).join(".git")).unwrap();
        }
        fs::create_dir_all(home.join("code/one/.git")).unwrap();
        fs::create_dir_all(home.join("dev/empty")).unwrap();
        fs::create_dir_all(notes.join(".obsidian")).unwrap();
        fs::write(notes.join(".obsidian/x.md"), "").unwrap();
        fs::write(notes.join("a.md"), "").unwrap();
        fs::write(notes.join("b.txt"), "").unwrap();

        let list = serde_json::json!({"vaults": {
            "1": {"path": notes}, "2": {"path": root.join("gone")}, "3": {"path": "relative"}, "4": {}
        }});
        let found = scan_in(&home, &list.to_string(), std::slice::from_ref(&drive));
        let path = |p: &Path| p.display().to_string();
        let names: Vec<_> = found
            .vaults
            .iter()
            .map(|v| (v.path.clone(), v.count, v.there, v.obsidian))
            .collect();
        assert_eq!(
            names,
            [
                (path(&notes), 1, true, true),
                (path(&home.join("Documents").join("Vault")), 0, false, false),
            ]
        );
        let projects: Vec<_> = found
            .projects
            .iter()
            .map(|p| (p.path.clone(), p.count))
            .collect();
        let code = (path(&home.join("code")), 1);
        if cfg!(windows) {
            assert_eq!(projects, [(path(&drive.join("PROJECTS")), 2), code]);
        } else {
            assert_eq!(projects, [code]);
        }

        for broken in ["", "{", "[]", r#"{"vaults": 3}"#] {
            let found = scan_in(&root.join("nobody"), broken, &[]);
            assert_eq!(
                (found.vaults.len(), found.projects.len()),
                (1, 1),
                "{broken}"
            );
            assert!(!found.vaults[0].there && !found.projects[0].there);
        }
        let _ = fs::remove_dir_all(&root);
    }
}
