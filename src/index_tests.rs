use super::*;

#[test]
fn test_corrupt_index_is_moved_aside_and_rebuilt() {
    let root = std::env::temp_dir().join(format!("hive-recover-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let vault = root.join("vault");
    fs::create_dir_all(vault.join("projects").join("demo")).unwrap();
    fs::write(
        vault.join("projects").join("demo").join("keys.md"),
        "---\ntype: note\nproject: demo\nagent: claude\nstatus: active\nupdated: 2026-11-26\n---\n# Cache keys\n\nzebracache rule\n",
    )
    .unwrap();
    let db = root.join("hive.sqlite");
    let mut bytes = b"SQLite format 3\x00".to_vec();
    bytes.extend(std::iter::repeat_n(0xffu8, 4096));
    fs::write(&db, bytes).unwrap();
    assert!(!healthy(&db));
    let mut idx = Index::new(Some(vault), Some(db.clone())).unwrap();
    let hits = idx.search("zebracache", "demo", 5, "project").unwrap();
    assert_eq!(
        hits.iter().map(|h| h.path.as_str()).collect::<Vec<_>>(),
        vec!["projects/demo/keys.md"]
    );
    assert_eq!(idx.db_path.as_deref(), Some(db.as_path()));
    let moved = fs::read_dir(&root)
        .unwrap()
        .flatten()
        .filter(|e| {
            e.file_name()
                .to_string_lossy()
                .starts_with("hive.sqlite.corrupt-")
        })
        .count();
    assert_eq!(moved, 1, "kept for inspection");
    assert!(
        is_corruption("database disk image is malformed") && !is_corruption("database is locked")
    );
    drop(idx);
    let _ = fs::remove_dir_all(&root);
}

/// The full check runs again only when the file changed since it last passed: it cost most of every search on a big
/// vault. Damage always changes the file, so it is still found at the next open.
#[test]
fn test_unchanged_index_is_not_checked_again() {
    let root = std::env::temp_dir().join(format!("hive-checked-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("vault")).unwrap();
    let db = root.join("hive.sqlite");
    drop(Index::new(Some(root.join("vault")), Some(db.clone())).unwrap());
    assert!(healthy(&db));

    let passed = fs::metadata(&db).unwrap();
    let garbage = vec![0xffu8; usize::try_from(passed.len()).unwrap()];
    fs::write(&db, garbage).unwrap();
    let touch = |t| {
        fs::File::options()
            .write(true)
            .open(&db)
            .unwrap()
            .set_modified(t)
    };
    touch(passed.modified().unwrap()).unwrap();
    assert!(healthy(&db), "same size and time: the check is skipped");
    touch(std::time::SystemTime::now()).unwrap();
    assert!(
        !healthy(&db),
        "a changed file is checked, and this one is damaged"
    );
    let _ = fs::remove_dir_all(&root);
}

/// An index built by 2.15.1 stores project names as typed. It is rebuilt once, and still looks current to 2.15.1, which
/// reads only the `chunker` key: otherwise two versions on one index would rebuild it for each other at every start.
#[test]
fn test_index_with_old_project_names_is_rebuilt_once() {
    let root = std::env::temp_dir().join(format!("hive-fields-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("projects/demo")).unwrap();
    let text = "---\ntype: note\nproject: Demo\nstatus: active\n---\n# Plan\nnarwhal";
    fs::write(root.join("projects/demo/plan.md"), text).unwrap();
    let open = || Index::new(Some(root.clone()), Some(root.join("t.sqlite"))).unwrap();
    let mut idx = open();
    idx.refresh(true).unwrap();
    idx.conn
        .execute_batch(
            "UPDATE notes SET project = 'Demo'; DELETE FROM index_meta WHERE key != 'chunker'",
        )
        .unwrap();
    drop(idx);

    let mut idx = open();
    assert_eq!(
        idx.search("narwhal", "demo", 5, "project").unwrap().len(),
        1
    );
    let meta = |key: &str| -> String {
        let sql = "SELECT value FROM index_meta WHERE key = ?1";
        idx.conn.query_row(sql, [key], |r| r.get(0)).unwrap()
    };
    assert_eq!(meta("chunker"), crate::chunk::CHUNKER_VERSION);
    let _ = fs::remove_dir_all(&root);
}

/// Another process can hold the index for longer than the busy timeout. "No matching notes" from an index that could
/// not be refreshed told agents that nothing is known, so an empty answer is an error then; real hits still count.
#[test]
fn test_empty_answer_from_a_stale_index_is_an_error() {
    let root = std::env::temp_dir().join(format!("hive-stale-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join("projects/demo")).unwrap();
    let note = |name: &str, body: &str| {
        let head = "---\ntype: adr\nproject: demo\nstatus: active\n---\n";
        fs::write(
            root.join("projects/demo").join(name),
            format!("{head}{body}"),
        )
        .unwrap();
    };
    note("a.md", "# Old\nwombat");
    let mut idx = Index::new(Some(root.clone()), Some(root.join("t.sqlite"))).unwrap();
    assert_eq!(idx.search("wombat", "demo", 5, "project").unwrap().len(), 1);

    note("b.md", "# New\nnarwhal");
    idx.last_refresh = None;
    idx.conn.execute_batch("PRAGMA query_only=ON").unwrap(); // every write fails, as on a locked index
    assert_eq!(idx.search("wombat", "demo", 5, "project").unwrap().len(), 1);
    let err = idx.search("narwhal", "demo", 5, "project").unwrap_err();
    assert!(err.contains("could not be refreshed"), "{err}");
    let pack = crate::mcp::tool_context(&mut idx, "other", "narwhal", &[], 1500, "").unwrap();
    assert!(
        pack.contains("Missing from this context")
            && pack.contains("ADRs, notes for this task: the note index could not be refreshed"),
        "hive_context says what it could not read: {pack}"
    );

    idx.conn.execute_batch("PRAGMA query_only=OFF").unwrap();
    assert_eq!(
        idx.search("narwhal", "demo", 5, "project").unwrap().len(),
        1,
        "retried at once"
    );
    drop(idx);
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn test_fts5_in_memory() {
    let temp_dir = std::env::temp_dir().join(format!("hive_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&temp_dir);
    let mut idx = Index::new(Some(temp_dir.clone()), Some(temp_dir.join("test.sqlite"))).unwrap();

    let test_file = temp_dir.join("test.md");
    fs::write(&test_file, "---\ntype: note\nproject: proj\nstatus: active\nupdated: 2026-11-24\n---\n# Test Title\nContent about rust migration and fts5 search").unwrap();
    idx.refresh(true).unwrap();

    let hits = idx.search("migration", "proj", 5, "project").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, "test.md");
    assert_eq!(hits[0].title, "Test Title");
    let _ = fs::remove_dir_all(&temp_dir);
}

/// Refresh drops the FTS rows of edited and deleted notes in one bulk statement: an edit replaces the old text
/// (no stale hit, no duplicate row), a deleted note disappears, and snippets still come back for the hits.
#[test]
fn test_refresh_bulk_delete_keeps_fts_in_step() {
    let (mut idx, dir) = vault_with(
        "bulkdel",
        &[
            ("a.md", "# alpha\nzebra crossing notes"),
            ("b.md", "# beta\nzebra stripes"),
            ("c.md", "# gamma\nplain text"),
        ],
    );
    let fts_rows = |idx: &Index| -> i64 {
        idx.conn
            .query_row("SELECT count(*) FROM notes_fts", [], |r| r.get(0))
            .unwrap()
    };
    assert_eq!(fts_rows(&idx), 3);
    fs::write(dir.join("a.md"), "# alpha\nwalrus only now").unwrap();
    fs::remove_file(dir.join("b.md")).unwrap();
    idx.refresh(true).unwrap();
    assert_eq!(fts_rows(&idx), 2, "one row per note after edit + delete");
    assert!(idx.search("zebra", "", 5, "all").unwrap().is_empty());
    let hits = idx.search("walrus", "", 5, "all").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].path, "a.md");
    assert!(hits[0].snippet.contains("[walrus]"), "{}", hits[0].snippet);
    // the stored hash is the hash of the text that was indexed (one read per changed note)
    let stored: String = idx
        .conn
        .query_row("SELECT sha256 FROM notes WHERE path='a.md'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(stored, crate::common::sha256(b"# alpha\nwalrus only now"));
    let _ = fs::remove_dir_all(&dir);
}

/// A case-only rename drops the old path's row. NTFS and APFS ignore case, so an `exists()` check on the old
/// path still passed after `Note.md` -> `note.md` and kept a ghost row, and its FTS text, for good.
#[test]
fn test_refresh_case_only_rename_drops_the_old_row() {
    let (mut idx, dir) = vault_with("caserename", &[("Note.md", "# Note\nzebrafish walrus")]);
    fs::rename(dir.join("Note.md"), dir.join("note.md")).unwrap();
    idx.refresh(true).unwrap();
    let paths: Vec<String> = idx
        .conn
        .prepare("SELECT path FROM notes ORDER BY path")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(paths, ["note.md"]);
    assert_eq!(idx.search("zebrafish", "", 5, "all").unwrap().len(), 1);
    let _ = fs::remove_dir_all(&dir);
}

/// The non-forced refresh (mtime/size from the directory listing) sees a same-size edit made after the index
/// was built, from a fresh process (a new Index on the same DB, so no in-process throttle applies).
#[test]
fn test_incremental_refresh_sees_same_size_edit() {
    let (idx, dir) = vault_with("incr", &[("a.md", "# alpha\nwalrus tusk")]);
    drop(idx);
    std::thread::sleep(std::time::Duration::from_millis(50));
    fs::write(dir.join("a.md"), "# alpha\nnarwhal1 x").unwrap();
    let mut idx = Index::new(Some(dir.clone()), Some(dir.join("t.sqlite"))).unwrap();
    assert!(idx.refresh(false).unwrap() >= 1, "the edit is detected");
    assert_eq!(idx.search("narwhal1", "", 5, "all").unwrap().len(), 1);
    assert!(idx.search("walrus", "", 5, "all").unwrap().is_empty());
    let _ = fs::remove_dir_all(&dir);
}

/// Vault-layout folders (`templates`, `graph`) are skipped only at the vault root; the same names inside a
/// project are content. Underscore and dot folders stay skipped at any depth.
#[test]
fn test_layout_folders_skipped_only_at_root() {
    let (mut idx, dir) = vault_with(
        "rootskip",
        &[
            ("templates/t.md", "# tpl\nquokka root template"),
            (
                "projects/p/templates/t.md",
                "# real\nquokka project template",
            ),
            (
                "projects/p/graph/g.md",
                "# graph notes\nquokka graph design",
            ),
            (
                "projects/_template/x.md",
                "# placeholder\nquokka placeholder",
            ),
        ],
    );
    let mut paths: Vec<String> = idx
        .search("quokka", "", 10, "all")
        .unwrap()
        .into_iter()
        .map(|h| h.path)
        .collect();
    paths.sort();
    assert_eq!(
        paths,
        ["projects/p/graph/g.md", "projects/p/templates/t.md"]
    );
    let _ = fs::remove_dir_all(&dir);
}

/// A throwaway vault holding `files` (relative path, text), indexed.
fn vault_with(tag: &str, files: &[(&str, &str)]) -> (Index, PathBuf) {
    let dir = std::env::temp_dir().join(format!("hive_{tag}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (rel, text) in files {
        let p = dir.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    let mut idx = Index::new(Some(dir.clone()), Some(dir.join("t.sqlite"))).unwrap();
    idx.refresh(true).unwrap();
    (idx, dir)
}

/// A long multi-topic note is indexed per section: the one section that answers ranks the note first (indexed
/// whole, its length buried it), it comes back once, and an index from before the chunker is rebuilt once.
#[test]
fn test_long_note_sections_are_found_once_and_old_index_is_rechunked() {
    let mut journal = String::from("# 2026-12-01\n");
    for i in 0..30 {
        journal.push_str(&format!(
            "## 10:{i:02} claude - demo | build\nroutine work on the parser and the build scripts today, tests pass, nothing else\n"
        ));
    }
    journal.push_str("## 11:00 claude - demo | fix\nzanzibar ferry timetable parser fixed\n");
    let (mut idx, dir) = vault_with(
        "chunks",
        &[
            ("journal.md", journal.as_str()),
            (
                "ferry.md",
                "# Boats\nferry ferry notes about boats and ferry docks",
            ),
        ],
    );
    let rows_of = |idx: &Index, p: &str| -> i64 {
        idx.conn
            .query_row("SELECT count(*) FROM notes_fts WHERE path = ?1", [p], |r| {
                r.get(0)
            })
            .unwrap()
    };
    assert!(rows_of(&idx, "journal.md") > 1, "a long note is chunked");
    let hits = idx.search("zanzibar ferry", "", 5, "all").unwrap();
    let paths: Vec<&str> = hits.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(
        paths,
        ["journal.md", "ferry.md"],
        "best chunk wins, one row per note"
    );
    assert!(
        hits[0].snippet.contains("zanzibar"),
        "snippet from the matching chunk"
    );

    // simulate an index built before chunking: one whole row, no marker
    idx.conn
        .execute_batch(
            "DELETE FROM notes_fts WHERE path = 'journal.md';
             INSERT INTO notes_fts VALUES('journal.md', 'whole', '', 'whole note');
             DELETE FROM index_meta;",
        )
        .unwrap();
    drop(idx);
    let mut idx = Index::new(Some(dir.clone()), Some(dir.join("t.sqlite"))).unwrap();
    idx.refresh(true).unwrap();
    assert!(rows_of(&idx, "journal.md") > 1, "rebuilt with chunks");
    drop(idx);
    let _ = fs::remove_dir_all(&dir);
}

/// F5 (review 2026-12-09): a 2.10 binary sharing the index re-inserts a changed long note as one whole row and
/// brings `notes` up to date, so mtime, size and sha all look current and 2.11 never split it again. A fresh
/// process must re-chunk it on its first plain refresh.
#[test]
fn test_refresh_rechunks_a_long_note_an_older_binary_rewrote_whole() {
    let long = |tag: &str| -> String {
        let mut t = String::from("# Long\n");
        for i in 0..6 {
            let words = format!("{tag} topic{i} ").repeat(120);
            t.push_str(&format!("## Part {i}\n{words}\n"));
        }
        t
    };
    let first = long("alpha");
    let (idx, dir) = vault_with("mixed", &[("n.md", first.as_str())]);
    let rows = |idx: &Index| -> i64 {
        idx.conn
            .query_row(
                "SELECT count(*) FROM notes_fts WHERE path = 'n.md'",
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert!(rows(&idx) > 1, "a long note is chunked");
    // what a 2.10 refresh does once the note changes: one whole row, and `notes` brought up to date
    let text = long("beta");
    fs::write(dir.join("n.md"), &text).unwrap();
    let meta = fs::metadata(dir.join("n.md")).unwrap();
    let mtime = meta
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    let (_, title, body) = parse_note(&text);
    idx.conn
        .execute("DELETE FROM notes_fts WHERE path = 'n.md'", [])
        .unwrap();
    idx.conn
        .execute(
            "INSERT INTO notes_fts VALUES('n.md', ?1, 'note n', ?2)",
            params![title, body],
        )
        .unwrap();
    idx.conn
        .execute(
            "UPDATE notes SET mtime = ?1, size = ?2, sha256 = ?3 WHERE path = 'n.md'",
            params![mtime, meta.len() as i64, sha256(text.as_bytes())],
        )
        .unwrap();
    assert_eq!(rows(&idx), 1);
    drop(idx);
    let mut fresh = Index::new(Some(dir.clone()), Some(dir.join("t.sqlite"))).unwrap();
    fresh.refresh(false).unwrap();
    assert!(rows(&fresh) > 1, "the whole row was re-chunked");
    drop(fresh);
    let _ = fs::remove_dir_all(&dir);
}

/// Security-review follow-up to F5: a chunk mark must match the file's mtime too. After a revert to text 2.11
/// already split (sha A again), 2.10 rewrites the note whole with the new mtime; a sha-only mark still
/// matched and kept the whole row. A vanished note's mark is deleted with it.
#[test]
fn test_chunk_mark_tracks_mtime_and_vanishes_with_its_note() {
    let mut text = String::from("# Long\n");
    for i in 0..6 {
        let words = format!("gamma topic{i} ").repeat(120);
        text.push_str(&format!("## Part {i}\n{words}\n"));
    }
    let (idx, dir) = vault_with("marks", &[("n.md", text.as_str())]);
    let count =
        |idx: &Index, sql: &str| -> i64 { idx.conn.query_row(sql, [], |r| r.get(0)).unwrap() };
    let fts = "SELECT count(*) FROM notes_fts WHERE path = 'n.md'";
    assert!(count(&idx, fts) > 1, "a long note is chunked");
    // 2.10 rewrites the reverted note (same text, new mtime) as one whole row and updates `notes`
    let p = dir.join("n.md");
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    fs::File::options()
        .write(true)
        .open(&p)
        .unwrap()
        .set_modified(later)
        .unwrap();
    let mtime = later
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs_f64();
    let (_, title, body) = parse_note(&text);
    idx.conn
        .execute("DELETE FROM notes_fts WHERE path = 'n.md'", [])
        .unwrap();
    idx.conn
        .execute(
            "INSERT INTO notes_fts VALUES('n.md', ?1, 'note n', ?2)",
            params![title, body],
        )
        .unwrap();
    idx.conn
        .execute(
            "UPDATE notes SET mtime = ?1 WHERE path = 'n.md'",
            params![mtime],
        )
        .unwrap();
    assert_eq!(count(&idx, fts), 1);
    drop(idx);
    let mut fresh = Index::new(Some(dir.clone()), Some(dir.join("t.sqlite"))).unwrap();
    fresh.refresh(false).unwrap();
    assert!(count(&fresh, fts) > 1, "the reverted note was re-chunked");
    fs::remove_file(&p).unwrap();
    fresh.refresh(true).unwrap();
    let marks = "SELECT count(*) FROM note_chunked WHERE path = 'n.md'";
    assert_eq!(count(&fresh, marks), 0, "a vanished note keeps no mark");
    drop(fresh);
    let _ = fs::remove_dir_all(&dir);
}

/// One dominant hub hit must not cut a relevant hit inside the top five (offmesh ADR 0002 regression:
/// raw scores 8.7 / 5.1 / 4.2 / 2.4, the ADR at 0.27 of the top fell under the 0.30 ratio).
#[test]
fn test_autocut_keeps_top_five_then_applies_ratio() {
    assert_eq!(autocut_len(&[8.7, 5.1, 4.2, 2.4, 2.2, 2.0]), 5);
    assert_eq!(autocut_len(&[10.0, 9.0, 8.0, 7.0, 6.0, 5.0, 1.0]), 6);
    assert_eq!(autocut_len(&[1.0, 0.1]), 2);
    assert_eq!(autocut_len(&[]), 0);
}

/// A note matching every query word beats one that repeats a single word in its title and body.
#[test]
fn test_query_coverage_outranks_single_term_repetition() {
    let filler: Vec<(String, String)> = (0..8)
        .map(|i| {
            (
                format!("f{i}.md"),
                format!("# Filler {i}\ngarden shed rake soil"),
            )
        })
        .collect();
    let mut files: Vec<(&str, &str)> = filler
        .iter()
        .map(|(p, t)| (p.as_str(), t.as_str()))
        .collect();
    files.extend([
        ("one.md", "# Kettle\nkettle kettle kettle notes"),
        (
            "all.md",
            "# Brewing\nthe kettle boils water, then the timer rings while the scale weighs \
                 the leaves",
        ),
        ("c.md", "# Other\nthe timer and the scale in the garden"),
        ("d.md", "# More\na timer, a scale, a shed"),
    ]);
    let (mut idx, dir) = vault_with("cover", &files);
    let hits = idx.search("kettle timer scale", "", 5, "").unwrap();
    assert_eq!(hits[0].path, "all.md");
    let _ = fs::remove_dir_all(&dir);
}

fn hit(path: &str, score: f64) -> Hit {
    Hit {
        path: path.into(),
        title: String::new(),
        project: String::new(),
        r#type: String::new(),
        status: String::new(),
        updated: String::new(),
        agent: String::new(),
        source: String::new(),
        score,
        snippet: String::new(),
    }
}

/// ADR 0012: rescue hits never go above a BM25 hit that covers the query, and scores stay sorted.
#[test]
fn test_rescue_merge_keeps_covering_hits_first() {
    let bm25 = vec![hit("weak.md", 9.0), hit("covers.md", 5.0)];
    let cos = vec![hit("near.md", 0.8)];
    let out = rescue_merge(bm25, cos, |p| p == "covers.md");
    let paths: Vec<&str> = out.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(paths[0], "covers.md");
    assert_eq!(paths.len(), 3);
    assert!(out.windows(2).all(|w| w[0].score >= w[1].score));
}

fn para_vault(tag: &str) -> (Index, PathBuf) {
    vault_with(
        tag,
        &[
            (
                "oil.md",
                "# Engine upkeep\nChange the motor oil and the filter every five thousand miles; \
                 rotate the tyres when you do.",
            ),
            (
                "bread.md",
                "# Sourdough\nFeed the starter, knead the dough, bake at high heat.",
            ),
            (
                "tax.md",
                "# Taxes\nFile the yearly return before April with receipts attached.",
            ),
            (
                "garden.md",
                "# Garden\nWater tomatoes at dawn and prune the roses in winter.",
            ),
        ],
    )
}

/// Synthetic paraphrase: the query shares no word with its answer. BM25 alone finds nothing;
/// with `semantic`, the rescue path finds the answer.
#[test]
fn test_paraphrase_query_found_only_by_semantic() {
    let (mut idx, dir) = para_vault("para");
    let hits = idx
        .search("automobile servicing schedule", "", 5, "")
        .unwrap();
    if cfg!(feature = "semantic") {
        assert_eq!(hits[0].path, "oil.md");
        assert!(!hits[0].snippet.is_empty());
    } else {
        assert!(hits.is_empty(), "BM25 shares no word with the answer");
    }
    let _ = fs::remove_dir_all(&dir);
}

/// The similarity floor keeps gibberish empty, and a query BM25 covers is answered by BM25 alone.
#[test]
fn test_gibberish_is_empty_and_confident_query_is_not_rescued() {
    let (mut idx, dir) = para_vault("gib");
    assert!(idx.search("zzqxv plorbnak", "", 5, "").unwrap().is_empty());
    let hits = idx.search("knead dough starter", "", 5, "").unwrap();
    let paths: Vec<&str> = hits.iter().map(|h| h.path.as_str()).collect();
    assert_eq!(paths, ["bread.md"]);
    let _ = fs::remove_dir_all(&dir);
}

/// An MCP client can send limit = u64::MAX; `limit * 4` overflowed and killed the server.
#[test]
fn test_search_huge_limit_is_clamped() {
    let temp_dir = std::env::temp_dir().join(format!("hive_limit_{}", std::process::id()));
    let _ = fs::create_dir_all(&temp_dir);
    let mut idx = Index::new(Some(temp_dir.clone()), Some(temp_dir.join("test.sqlite"))).unwrap();
    for i in 0..3 {
        fs::write(
            temp_dir.join(format!("n{i}.md")),
            "---\ntype: note\nproject: proj\n---\n# Note\nclamp limit text",
        )
        .unwrap();
    }
    idx.refresh(true).unwrap();

    let hits = idx.search("clamp", "proj", usize::MAX, "project").unwrap();
    assert!(!hits.is_empty() && hits.len() <= MAX_SEARCH_LIMIT);
    let _ = fs::remove_dir_all(&temp_dir);
}

/// Whole words were all that search knew, so of these 120 questions 81 found nothing: Japanese, Chinese and Thai have no
/// spaces, and the other languages change their endings.
#[test]
fn test_search_works_in_other_scripts() {
    let set: serde_json::Value =
        serde_json::from_str(include_str!("../tests/fixtures/eval_scripts.json")).unwrap();
    let dir = std::env::temp_dir().join(format!("hive_scripts_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    for (path, text) in set["notes"].as_object().unwrap() {
        let file = dir.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text.as_str().unwrap()).unwrap();
    }
    let mut idx = Index::new(Some(dir.clone()), Some(dir.join("t.sqlite"))).unwrap();
    let (mut first, mut asked) = (0, 0);
    for q in set["questions"].as_array().unwrap() {
        let hits = idx
            .search(q["query"].as_str().unwrap(), "", 5, "all")
            .unwrap();
        let rank = hits.iter().position(|h| q["expect"] == h.path.as_str());
        assert!(rank.is_some_and(|r| r < 3), "{q}: {rank:?}");
        assert!(
            !hits[0].snippet.is_empty() && hits[0].snippet.chars().count() <= 200,
            "{q}"
        );
        first += usize::from(rank == Some(0));
        asked += 1;
    }
    println!("{first} of {asked} questions find the right note first");
    assert_eq!(asked, 120);
    assert!(first >= 115, "{first} of {asked}");
    // also a Latin word that stands in such a text without spaces around it
    let sqlite = idx.search("SQLite", "", 20, "all").unwrap();
    let found = sqlite
        .iter()
        .filter(|h| h.path.contains("/database-"))
        .count();
    assert_eq!(found, 10, "{sqlite:?}");
    drop(idx);
    let _ = fs::remove_dir_all(&dir);
}

/// A pasted page has thousands of pieces, and SQLite's ranking took minutes for them. The rarest are looked up, wherever
/// in the question they stand.
#[test]
fn test_a_long_question_is_searched_by_its_rarest_pieces() {
    let dir = std::env::temp_dir().join(format!("hive_rarest_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    // 200 different letters that every note has, and a word that only one has
    let common = String::from_iter(('一'..).take(200));
    for i in 0..4 {
        let rare = if i == 2 { "鯨鮫" } else { "" };
        fs::write(
            dir.join(format!("{i}.md")),
            format!("# {i}\n{common}\n{rare}"),
        )
        .unwrap();
    }
    let mut idx = Index::new(Some(dir.clone()), Some(dir.join("t.sqlite"))).unwrap();
    let question = format!("{common}。鯨鮫");
    idx.refresh(true).unwrap();
    let all = crate::tokens::grams(&question).into_iter().collect();
    let used = db::rarest(&idx.conn, &all).unwrap();
    assert_eq!((all.len(), used.len(), used[0].as_str()), (200, 64, "鯨鮫"));
    assert_eq!(idx.search(&question, "", 4, "all").unwrap()[0].path, "2.md");
    drop(idx);
    let _ = fs::remove_dir_all(&dir);
}

/// While another process holds the lock, only the first call of a request waits for it.
#[test]
fn test_a_slow_failed_refresh_is_not_repeated_at_once() {
    let root = std::env::temp_dir().join(format!("hive-busy-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let db = root.join("t.sqlite");
    let mut idx = Index::new(Some(root.clone()), Some(db.clone())).unwrap();
    idx.conn
        .busy_timeout(std::time::Duration::from_millis(1200))
        .unwrap();
    let other = Connection::open(&db).unwrap();
    other.execute_batch("BEGIN IMMEDIATE").unwrap();
    let first = idx.refresh(false).unwrap_err();
    let start = Instant::now();
    assert_eq!(idx.refresh(false).unwrap_err(), first, "still an error");
    assert!(start.elapsed().as_millis() < 600, "{:?}", start.elapsed());
    other.execute_batch("ROLLBACK").unwrap();
    assert!(idx.refresh(true).is_ok(), "a forced refresh always tries");
    assert!(idx.refresh(false).is_ok());
    drop((idx, other));
    let _ = fs::remove_dir_all(&root);
}

/// SQLite found damage that did not change the file's time or size: the stamp of the last check must not hide it.
#[test]
fn test_recover_does_not_trust_the_stamp() {
    let root = std::env::temp_dir().join(format!("hive-stamp-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let mut idx = Index::new(Some(root.clone()), Some(root.join("a.sqlite"))).unwrap();
    let bad = root.join("b.sqlite");
    fs::write(
        &bad,
        [b"SQLite format 3\x00".as_slice(), &[0xff; 4096]].concat(),
    )
    .unwrap();
    let stamp = format!("{:?}", db::stat_key(&fs::metadata(&bad).unwrap()));
    fs::write(root.join("b.sqlite.checked"), stamp).unwrap();
    idx.requested = Some(bad);
    idx.recover().unwrap();
    assert!(idx.refresh(true).is_ok());
    drop(idx);
    let _ = fs::remove_dir_all(&root);
}
