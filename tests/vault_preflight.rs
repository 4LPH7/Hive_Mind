//! Fail closed (2.9.1): a vault path that is not a folder stops every command with a clear error, instead of
//! serving an empty `~/Documents/Vault` and creating it.

use std::process::Command;

#[test]
fn test_missing_vault_fails_loudly_and_creates_nothing() {
    let tmp = std::env::temp_dir().join(format!("hive_preflight_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    let missing = tmp.join("no-such-vault");
    let hive = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_hive"))
            .args(args)
            .env("HIVE_VAULT", &missing)
            .env("HIVE_PROJECTS", tmp.join("projects"))
            .env("HIVE_DB", tmp.join("hive.sqlite"))
            .env("HIVE_LEDGER", tmp.join("ledger.jsonl"))
            .env("HIVE_ACE_STATE", tmp.join("ace-state.json"))
            .output()
            .unwrap()
    };
    for args in [
        &["status"][..],
        &["search", "x"],
        &["ace", "apply", "global", "d.json"],
    ] {
        let out = hive(args);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success(), "{args:?} must fail: {err}");
        assert!(err.contains("is not a folder"), "{args:?}: {err}");
    }
    // a hook never fails the session: hook-start tells the agent, hook-stop reports on stderr
    let start = hive(&["ace", "hook-start"]);
    assert!(start.status.success());
    let said = String::from_utf8_lossy(&start.stdout);
    assert!(
        said.contains("Hive memory is OFF") && said.contains("is not a folder"),
        "{said}"
    );
    let stop = hive(&["ace", "hook-stop"]);
    assert!(stop.status.success());
    assert!(String::from_utf8_lossy(&stop.stderr).contains("is not a folder"));
    assert!(!missing.exists(), "a missing vault must not be created");

    // a command's own --vault is the one checked
    std::fs::create_dir_all(tmp.join("vault")).unwrap();
    let vault = tmp.join("vault").to_string_lossy().to_string();
    assert!(hive(&["lint", &vault]).status.success());
    // --version needs no vault
    assert!(hive(&["--version"]).status.success());
    let _ = std::fs::remove_dir_all(&tmp);
}

/// An explicit `--config` that cannot be read stops hive (it used to fall back to defaults, i.e. another vault),
/// and `hive status` names the config file it used and the ledger path.
#[test]
fn test_unreadable_config_is_fatal_and_status_names_the_source() {
    let tmp = std::env::temp_dir().join(format!("hive_cfgsrc_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("vault")).unwrap();
    let hive = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_hive"))
            .args(args)
            .env_remove("HIVE_VAULT")
            .env("HIVE_PROJECTS", tmp.join("projects"))
            .env("HIVE_DB", tmp.join("hive.sqlite"))
            .env("HIVE_LEDGER", tmp.join("ledger.jsonl"))
            .output()
            .unwrap()
    };
    // a folder is not a readable file
    let bad = tmp.join("vault").to_string_lossy().to_string();
    let out = hive(&["--config", &bad, "status"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "{err}");
    assert!(err.contains("cannot read config"), "{err}");

    let cfg = tmp.join("config.toml");
    let vault = tmp.join("vault").to_string_lossy().replace('\\', "/");
    std::fs::write(&cfg, format!("vault = \"{vault}\"\n")).unwrap();
    let cfg_arg = cfg.to_string_lossy().to_string();
    let out = hive(&["--config", &cfg_arg, "status"]);
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        said.starts_with(&format!("config {}", cfg.display())),
        "{said}"
    );
    assert!(said.contains("ledger "), "{said}");
    let _ = std::fs::remove_dir_all(&tmp);
}
