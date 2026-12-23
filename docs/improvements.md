# Improvements roadmap

This list contains proposals that are not already implemented. See the
[changelog](../CHANGELOG.md) for shipped work.

## 1. Refresh code graphs after commits

**Problem.** `hive_graph` reports stale graph data; a developer must run
`graphify update .` manually.

**Smallest version.** graphify itself now offers `graphify hook install`, a repository-local post-commit hook.
Document it per repository instead of building one into hive.

**When.** Stale-graph warnings regularly interrupt work.

## 2. Detect stale code references in notes

**Problem.** Nothing tells you that a note names code that was changed or
deleted.

**Smallest version.** Add an optional `affects:` list of `file::symbol`
references and lint when the graph shows that a referenced file changed after
the note's `updated` date.

**When.** A stale code decision misleads an agent.

## 3. Launch the release binary directly

**Problem.** Clients start `python hive.py serve` and `python ace.py hook-*` from
the development checkout, so a broken checkout breaks every client.

**Smallest version.** Point client configs at the release `hive.exe` (`serve`,
`ace hook-start`, `ace hook-stop`) through a stable `current` folder link,
replacing `HIVE_BIN`.

**When.** A development change takes clients down once.

## 4. Scale further only with measurements

`tools/bench_scale.py` measures a vault with 20,000 notes and a graph with 300,000 symbols
([results](performance.md)). What remains:

| Signal | Possible next step |
|---|---|
| A real graph passes about 100k symbols (about 750 MB per server at 300k) | Intern node ids to integers in `Graph` |
| New notes must appear in search faster than 10x the vault walk | A file watcher per MCP server |
| The first search of a new server on a huge vault (one full walk) hurts | Share the refresh time across processes in the index |
| The [public questions](performance.md#search-quality) show more misses. Now BM25 finds 47 of 50, the opt-in `semantic` build 48, and both 49 with rewordings | Reconsider `semantic` as the default |

## 5. Learn retrieval weights from scored sessions

**Problem.** The weights for titles, decisions and memory notes are set by hand.

**When.** There are enough sessions with a test outcome to compare weights on them.

## 6. Session hooks for Antigravity

**Problem.** Antigravity [sends its hooks](https://antigravity.google/docs/hooks) other fields than Claude Code and Codex
(`conversationId`, `transcriptPath`) and expects other answers (`injectSteps`, `"decision": "continue"`). So
`hooks/antigravity_sync.py`, which passes everything on unchanged, has no effect.

**Smallest version.** Read those fields in `HookInput::parse`, answer in that form, and count tool calls with its
`PostToolUse` hook, as for Codex.

**When.** Someone works with Antigravity and wants the lessons there.
