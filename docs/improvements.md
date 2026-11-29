# Improvements roadmap

This list contains proposals that are not already implemented. See the
[changelog](../CHANGELOG.md) for shipped work.

## 1. Refresh code graphs after commits

**Problem.** `hive_graph` reports stale graph data; a developer must run
`graphify update .` manually.

**Smallest version.** Offer an opt-in, repository-local post-commit hook that
runs graphify and returns immediately.

**When.** Stale-graph warnings regularly interrupt work. Keep installation
per repository because the hook writes into that repository's `.git/hooks`.

## 2. Add a public synthetic retrieval evaluation

**Problem.** Private retrieval questions cannot be committed, so they cannot
serve as a public regression suite.

**Smallest version.** Add a small synthetic vault and golden queries under
`tests/fixtures/`; test ranking without exposing personal project content.

**When.** Retrieval ranking changes need a repeatable public quality check.

## 3. Detect stale code references in notes

**Problem.** A decision can remain marked current after the code it describes
has changed.

**Smallest version.** Add an optional `affects:` list of `file::symbol`
references and lint when the graph shows that a referenced file changed after
the note's `updated` date.

**When.** A stale code decision misleads an agent.

## 4. Publish binaries for more platforms

The v2.8.0 GitHub release currently includes a Windows x64 binary. Add
Linux and macOS assets when users need downloads for those platforms; source
builds remain available with Rust and Cargo.

## 5. Revisit retrieval scaling only with measurements

| Signal | Possible next step |
|---|---|
| Graph parsing becomes a user-visible delay | Measure before adding a cache |
| A public evaluation shows consistent BM25 misses | Compare embedding retrieval with FTS5 on the same fixture |
| Multiple agents regularly edit the same repository concurrently | Consider repository-local coordination |
