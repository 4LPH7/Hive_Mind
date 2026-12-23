//! `hive --version` names the commit it was built from, so a deployed binary can be traced to its source.

use std::process::Command;

#[test]
fn test_version_names_the_build_commit() {
    let manifest = env!("CARGO_MANIFEST_DIR");
    let head = Command::new("git")
        .args(["-C", manifest, "rev-parse", "--short=8", "HEAD"])
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output();
    let Some(head) = head.ok().filter(|o| o.status.success()) else {
        eprintln!("skipped: git is not available to read HEAD");
        return;
    };
    let head = String::from_utf8_lossy(&head.stdout).trim().to_string();
    let out = Command::new(env!("CARGO_BIN_EXE_hive"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        text.contains(&format!("+{head}")),
        "--version should contain +{head}: {text}"
    );
    assert!(text.contains(env!("CARGO_PKG_VERSION")), "{text}");
}

/// A release sets the version by hand in these files. A place that is forgotten sends people to the old download.
#[test]
fn test_docs_and_packages_name_this_version() {
    let version = r#"(?m)releases/download/v([0-9.]+)/|\bhive-([0-9.]+)-|HIVE ([0-9.]+)|^version = "([0-9.]+)""#;
    let version = regex::Regex::new(version).unwrap();
    for (file, text) in [
        ("pyproject.toml", include_str!("../pyproject.toml")),
        ("README.md", include_str!("../README.md")),
        ("docs/setup.md", include_str!("../docs/setup.md")),
        ("docs/index.html", include_str!("../docs/index.html")),
    ] {
        let named = version.captures_iter(text).map(|c| c.extract::<1>().1[0]);
        let named: Vec<&str> = named.collect();
        assert!(!named.is_empty(), "{file}");
        assert!(
            named.iter().all(|v| *v == env!("CARGO_PKG_VERSION")),
            "{file}: {named:?}"
        );
    }
}
