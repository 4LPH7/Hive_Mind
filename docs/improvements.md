# Improvements roadmap

This list contains proposals that are not already implemented. See the
[changelog](../CHANGELOG.md) for shipped work.

## 1. Refresh code graphs after commits

**Problem.** `hive_graph` reports stale graph data; a developer must run
`graphify update .` manually.

**Smallest version.** graphify itself now offers `graphify hook install`, a repository-local post-commit hook.
Document it per repository instead of building one into hive.

**When.** Stale-graph warnings regularly interrupt work.

## 2. Add a public synthetic retrieval evaluation

**Problem.** Private retrieval questions cannot be committed, so they cannot
serve as a public regression suite, and the private held-out set is spent.

**Smallest version.** Add a small synthetic vault and golden queries under
`tests/fixtures/`; test ranking without exposing personal project content.

**When.** Before the next retrieval ranking change.

## 3. Detect stale code references in notes

**Problem.** `adr-stale` checks only ADRs, and only symbols in backticks.

**Smallest version.** Add an optional `affects:` list of `file::symbol`
references and lint when the graph shows that a referenced file changed after
the note's `updated` date.

**When.** A stale code decision misleads an agent.

## 4. Publish binaries for more platforms

Each GitHub release includes a Windows x64 binary. Add Linux and macOS assets
when users need downloads for those platforms; source builds remain available
with Rust and Cargo.

## 5. Launch the release binary directly

**Problem.** Clients start `python hive.py serve` and `python ace.py hook-*` from
the development checkout, so a broken checkout breaks every client.

**Smallest version.** Point client configs at the release `hive.exe` (`serve`,
`ace hook-start`, `ace hook-stop`) through a stable `current` folder link,
replacing `HIVE_BIN`.

**When.** A development change takes clients down once.

## 6. Scale further only with measurements

2.10.0 measured a 20k-note vault and a 300k-node graph (see the changelog).
What remains:

| Signal | Possible next step |
|---|---|
| A real graph passes about 100k symbols (~550 MB per server at 300k) | Intern node ids to integers in `Graph` |
| New notes must appear in search faster than 10x the vault walk | A file watcher per MCP server |
| The first search of a new server on a huge vault (one full walk) hurts | Share the refresh time across processes in the index |
| A public evaluation shows consistent BM25 misses | Re-run the opt-in `semantic` rescue against FTS5 on the same fixture |
