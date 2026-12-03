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
