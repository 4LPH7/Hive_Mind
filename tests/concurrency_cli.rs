//! Many hive processes at once (every client runs its own server and hooks): ledger appends from parallel
//! processes must land as whole JSON lines, none lost, and the shared SQLite index must stay readable.

use std::process::Command;

const WORKERS: usize = 8;
const RUNS: usize = 20;

#[test]
fn test_parallel_processes_append_whole_ledger_lines() {
    let tmp = std::env::temp_dir().join(format!("hive_concurrency_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let vault = tmp.join("vault");
    std::fs::create_dir_all(vault.join("projects/demo")).unwrap();
    for i in 0..30 {
        let body = format!(
            "# note {i}\nparallel ledger append check {i}\n{}",
            "filler words ".repeat(200)
        );
        std::fs::write(vault.join(format!("projects/demo/n{i}.md")), body).unwrap();
    }
    let ledger = tmp.join("ledger.jsonl");
    let workers: Vec<_> = (0..WORKERS)
        .map(|w| {
            let (tmp, vault, ledger) = (tmp.clone(), vault.clone(), ledger.clone());
            std::thread::spawn(move || {
                for r in 0..RUNS {
                    let out = Command::new(env!("CARGO_BIN_EXE_hive"))
                        .args(["search", &format!("parallel append w{w} r{r}")])
                        .env("HIVE_VAULT", &vault)
                        .env("HIVE_PROJECTS", tmp.join("projects"))
                        .env("HIVE_DB", tmp.join("hive.sqlite"))
                        .env("HIVE_LEDGER", &ledger)
                        .env("HIVE_ACE_STATE", tmp.join("ace-state.json"))
                        .output()
                        .unwrap();
                    if !out.status.success() {
                        // kept on disk: a parallel test run can bury the panic text
                        let msg = format!(
                            "worker {w} run {r}: {:?}\nstderr: {}\nstdout: {}",
                            out.status,
                            String::from_utf8_lossy(&out.stderr),
                            String::from_utf8_lossy(&out.stdout)
                        );
                        let log = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
                            .join(format!("concurrency-failure-{}.log", std::process::id()));
                        let _ = std::fs::write(log, &msg);
                        panic!("{msg}");
                    }
                }
            })
        })
        .collect();
    for w in workers {
        w.join().unwrap();
    }
    let text = std::fs::read_to_string(&ledger).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines.len(),
        WORKERS * RUNS,
        "one ledger line per process, none lost"
    );
    for line in &lines {
        let row: serde_json::Value = serde_json::from_str(line)
            .unwrap_or_else(|e| panic!("torn or interleaved ledger line ({e}): {line}"));
        assert_eq!(row["event"], "query", "{line}");
    }
    let _ = std::fs::remove_dir_all(&tmp);
}
