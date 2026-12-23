use super::*;

const DIFF: &str = "diff --git a/src/a.rs b/src/a.rs\n\
    index 1..2 100644\n\
    --- a/src/a.rs\n\
    +++ b/src/a.rs\n\
    @@ -12,2 +12,3 @@ fn a_fn()\n\
    -old\n\
    --- a removed SQL comment\n\
    +++ an added line that looks like a header\n\
    +new\n\
    @@ -40,0 +42 @@\n\
    +added\n\
    diff --git a/src/new.rs b/src/new.rs\n\
    new file mode 100644\n\
    --- /dev/null\n\
    +++ b/src/new.rs\n\
    @@ -0,0 +1,3 @@\n\
    +x\n";

#[test]
fn test_parse_diff_uses_old_side_and_lists_new_files() {
    let (hunks, new_files) = parse_diff(DIFF);
    assert_eq!(
        hunks,
        vec![
            ("src/a.rs".to_string(), 12, 13),
            ("src/a.rs".to_string(), 41, 40)
        ],
        "an insertion after line 40 is the empty range (41, 40)"
    );
    assert_eq!(new_files, vec!["src/new.rs".to_string()]);
    assert_eq!(parse_diff(""), (vec![], vec![]));
}

#[test]
fn test_valid_ref_refuses_options_and_odd_characters() {
    for ok in [
        "HEAD",
        "main",
        "origin/main",
        "HEAD~3",
        "v2.11.2",
        "abc1234",
        "HEAD@{1}",
        "main^",
    ] {
        assert!(valid_ref(ok), "{ok}");
    }
    for bad in [
        "",
        "-p",
        "--output=x",
        "main;rm",
        "a b",
        "$(x)",
        &"a".repeat(201),
    ] {
        assert!(!valid_ref(bad), "{bad}");
    }
}

#[test]
fn test_parse_batch_reads_blobs_and_skips_missing() {
    let out = b"aaa blob 5\nhello\nHEAD:x y missing\nbbb blob 3\nabc\n";
    let map = parse_batch(out, &["a", "x y", "b"]);
    assert_eq!(map.len(), 2);
    assert_eq!(map["a"], "hello");
    assert_eq!(map["b"], "abc");
    assert!(parse_batch(b"", &["a"]).is_empty());
}

/// src/a.rs: file node f; a_fn L10-14, helper L30-32, zed L90-91 (spans from SOURCE). b_fn calls a_fn, c_fn
/// calls b_fn, d_fn calls c_fn (3 hops: out of range); test_a calls a_fn; notes.md (a document) references
/// a_fn; src/n.rs (n_fn) is a new file the graph already holds.
const GRAPH: &str = r#"{
    "nodes": [
        {"id": "f", "label": "a.rs", "file_type": "code", "source_file": "src/a.rs", "source_location": "L1"},
        {"id": "a", "label": "a_fn", "file_type": "code", "source_file": "src/a.rs", "source_location": "L10"},
        {"id": "h", "label": "helper", "file_type": "code", "source_file": "src/a.rs", "source_location": "L30"},
        {"id": "z", "label": "zed", "file_type": "code", "source_file": "src/a.rs", "source_location": "L90"},
        {"id": "b", "label": "b_fn", "file_type": "code", "source_file": "src/b.rs", "source_location": "L5"},
        {"id": "c", "label": "c_fn", "file_type": "code", "source_file": "src/c.rs", "source_location": "L5"},
        {"id": "d", "label": "d_fn", "file_type": "code", "source_file": "src/d.rs", "source_location": "L5"},
        {"id": "n", "label": "n_fn", "file_type": "code", "source_file": "src/n.rs", "source_location": "L1"},
        {"id": "t", "label": "test_a", "file_type": "code", "source_file": "tests/a.rs", "source_location": "L3"},
        {"id": "m", "label": "notes.md", "file_type": "document", "source_file": "docs/notes.md"}
    ],
    "links": [
        {"source": "b", "target": "a", "relation": "calls"},
        {"source": "c", "target": "b", "relation": "calls"},
        {"source": "d", "target": "c", "relation": "calls"},
        {"source": "t", "target": "a", "relation": "calls"},
        {"source": "m", "target": "a", "relation": "references"}
    ]
}"#;

/// Old text of src/a.rs: a_fn 10-14, helper 30-32, zed 90-91, blank lines elsewhere.
fn source() -> String {
    let mut lines = vec![""; 100];
    lines[9] = "fn a_fn() {";
    lines[10] = "    x();";
    lines[11] = "    y();";
    lines[12] = "    z();";
    lines[13] = "}";
    lines[29] = "fn helper() {";
    lines[30] = "    w();";
    lines[31] = "}";
    lines[89] = "fn zed() {";
    lines[90] = "}";
    lines.join("\n")
}

fn changes(with_source: bool) -> Changes {
    let mut sources = HashMap::new();
    if with_source {
        sources.insert("src/a.rs".to_string(), source());
    }
    Changes {
        hunks: vec![
            ("src/a.rs".to_string(), 12, 13),
            ("src/a.rs".to_string(), 41, 40),
            ("README.md".to_string(), 3, 4),
        ],
        new_files: vec!["src/n.rs".to_string(), "docs/new.md".to_string()],
        sources,
    }
}

#[test]
fn test_impact_uses_end_lines_module_level_new_files_and_unmapped() {
    let g = Graph::from_json_str(GRAPH).unwrap();
    let imp = impact(&g, &changes(true), IMPACT_HOPS);
    // The insertion after line 40 lies between helper (ends 32) and zed: module-level, charged to the file node.
    assert_eq!(imp.changed, vec!["a", "f", "n"]);
    assert_eq!(imp.module_level, vec!["src/a.rs"]);
    assert_eq!(imp.unmapped, vec!["README.md"]);
    assert_eq!(
        imp.callers,
        vec![("b".to_string(), 1), ("c".to_string(), 2)]
    );
    assert_eq!(imp.tests, vec![("t".to_string(), 1)]);
}

#[test]
fn test_impact_without_old_text_falls_back_to_next_symbol_start() {
    let g = Graph::from_json_str(GRAPH).unwrap();
    let imp = impact(&g, &changes(false), IMPACT_HOPS);
    // Without the text helper runs until zed starts, so the insertion after line 40 is charged to it.
    assert_eq!(imp.changed, vec!["a", "h", "n"]);
    assert!(imp.module_level.is_empty());
}

#[test]
fn test_an_edit_inside_a_method_charges_the_method_not_its_impl() {
    let g = Graph::from_json_str(
        r#"{"nodes": [
            {"id": "k", "label": "K", "file_type": "code", "source_file": "src/k.rs", "source_location": "L1"},
            {"id": "m", "label": "m", "file_type": "code", "source_file": "src/k.rs", "source_location": "L2"}
        ], "links": []}"#,
    )
    .unwrap();
    let src = "impl K {\n    fn m() {\n        1\n    }\n}\n".to_string();
    let at = |lo, hi| {
        let c = Changes {
            hunks: vec![("src/k.rs".to_string(), lo, hi)],
            new_files: vec![],
            sources: HashMap::from([("src/k.rs".to_string(), src.clone())]),
        };
        impact(&g, &c, IMPACT_HOPS).changed
    };
    assert_eq!(at(3, 3), vec!["m"]);
    assert_eq!(at(1, 1), vec!["k"]);
    assert_eq!(
        at(3, 5),
        vec!["k", "m"],
        "line 5 is the impl's own closing brace"
    );
    assert_eq!(at(4, 3), vec!["m"], "an insertion inside m");
    assert_eq!(
        at(5, 4),
        vec!["k"],
        "an insertion after m's end, inside the impl"
    );
}

#[test]
fn test_render_reports_every_section_and_an_empty_diff() {
    let g = Graph::from_json_str(GRAPH).unwrap();
    let out = render("demo", &g, "graph current", "HEAD", &changes(true), 10);
    assert!(out.starts_with(
        "demo: changes against HEAD: 2 changed file(s), 3 hunk(s), 2 new or untracked file(s); graph current"
    ));
    assert!(out.contains("* a_fn  src/a.rs:10"));
    assert!(out.contains("tests that reach the change (hop):\n    1  - test_a"));
    assert!(out.contains("module-level edits (outside any symbol) in: src/a.rs"));
    assert!(out.contains("changed files with no graph symbols: README.md"));
    assert!(out.ends_with("new or untracked files: src/n.rs, docs/new.md"));
    assert!(!out.contains("d_fn") && !out.contains("notes.md") && !out.contains("helper"));
    let none = Changes::default();
    assert_eq!(
        render("demo", &g, "graph current", "main", &none, 10),
        "demo: no changes against main. graph current"
    );
}

#[test]
fn test_gather_reads_diff_old_text_and_untracked_files() {
    let dir = std::env::temp_dir().join(format!("hive_impact_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(["-c", "user.name=hive", "-c", "user.email=hive@test"])
            .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
    };
    git(&["init", "-q"]);
    // git quotes a name that is not ASCII unless told otherwise, and the quoted one matched nothing
    for name in ["src/a.rs", "src/鍵.rs"] {
        std::fs::write(dir.join(name), "fn a() {\n    1\n}\n").unwrap();
        git(&["add", name]);
    }
    git(&["commit", "-q", "-m", "init"]);
    for name in ["src/a.rs", "src/鍵.rs"] {
        std::fs::write(dir.join(name), "fn a() {\n    2\n}\n").unwrap();
    }
    std::fs::write(dir.join("src/new.rs"), "fn n() {}\n").unwrap();
    std::fs::create_dir_all(dir.join("node_modules/x")).unwrap();
    std::fs::write(dir.join("node_modules/x/i.js"), "x\n").unwrap();

    let c = gather(&dir, "HEAD").unwrap();
    assert_eq!(
        c.hunks,
        vec![
            ("src/a.rs".to_string(), 2, 2),
            ("src/鍵.rs".to_string(), 2, 2)
        ]
    );
    assert_eq!(
        c.new_files,
        vec!["src/new.rs".to_string()],
        "vendored untracked files are dropped"
    );
    assert_eq!(c.sources["src/a.rs"], "fn a() {\n    1\n}\n");
    assert_eq!(c.sources["src/鍵.rs"], c.sources["src/a.rs"]);
    assert!(gather(&dir, "no-such-ref")
        .unwrap_err()
        .contains("git diff failed"));
    let _ = std::fs::remove_dir_all(&dir);
}
