# Architecture

`hive` is a native Rust binary for shared agent memory. Markdown in the vault is canonical; the SQLite search index and graph data are derived and rebuildable.

## Runtime

| Area | Implementation | Reads | Writes |
|---|---|---|---|
| CLI and configuration | `src/main.rs`, `src/common.rs` | CLI, environment, TOML | Local config-derived state |
| MCP and retrieval | `src/mcp.rs`, `src/mcp/`, `src/index.rs`, `src/packer.rs` | Markdown vault, SQLite index | Disposable SQLite index |
| Code graph | `src/graph.rs` | `graphify-out/graph.json` and its manifest | None |
| Traces and telemetry | `src/trace.rs`, `src/ledger.rs`, `src/scoring.rs` | Session events | SQLite traces and local ledger |
| Codices and handoffs | `src/codex.rs` | JSON checkpoint record | Immutable Markdown notes in the vault |
| ACE and quorum | `src/ace.rs`, `src/quorum.rs` | Playbooks and sidecars | Playbook changes via explicit `hive ace apply` |
| Ratchet and governance | `src/ratchet.rs`, `src/governance.rs`, `src/policy.rs` | Canonical lessons and rules | Proposals and policy records |
| Skills and lint | `src/skill.rs`, `src/lint.rs` | Skill sources and vault notes | Audited skill installs; lint is read-only |
| Large-result offload | `src/artifact.rs` | MCP output | Content-addressed files outside the vault and projects |

`hive.py`, `ace.py`, and `lint.py` are Python compatibility launchers. They invoke the Rust binary; the project no longer maintains a Python engine.

## Data flow

```mermaid
flowchart LR
  A[Claude Code / Codex / Antigravity] -->|stdio MCP| M[hive Rust process]
  A -->|reviewed Markdown edits| V[(Vault)]
  V --> I[(Disposable SQLite FTS5 index)] --> M
  G[graphify graph.json] --> M
  M -->|traces| I
  M -->|codices and handoffs| V
  M -->|ACE delta, explicit apply| V
  M --> L[(Local session ledger)]
  M --> C[(External artifact cache)]
```

## Storage boundaries

| Data | Location | Lifecycle |
|---|---|---|
| Notes, project memory, ADRs, playbooks | Configured vault | Canonical; edited and reviewed as Markdown |
| Search index and traces | `db` in config.toml, `HIVE_DB`, or the cache dir | Disposable; rebuilt from the notes, and traces left with `hive trace add` from the ledger |
| Session ledger | `ledger` in config.toml, `HIVE_LEDGER`, or the state dir | Durable local telemetry (learning-loop evidence, reasons for removed lessons); back it up; not part of the vault |
| Hook state (`ace-state.json`) | Next to the index | Disposable |
| Code graph | Each repository's `graphify-out/graph.json` | Read-only input; refreshed by graphify |
| Large MCP results | `HIVE_ARTIFACTS` or `<cache dir>/artifacts` | Content-addressed cache; old entries purged when writing |
| Lesson states, ratchet rules and quarantine rules | Vault metadata | What hive trusts; a file it cannot read is an error, never empty |

The cache dir is `$XDG_CACHE_HOME/hive` (`~/.cache/hive`) and the state dir `$XDG_STATE_HOME/hive`
(`~/.local/state/hive`). On Windows both are `%USERPROFILE%\.local\state\hive`, never under
`%APPDATA%`/`%LOCALAPPDATA%`: the Claude desktop app (MSIX) redirects files it creates there to a private store that
other clients cannot see. A ledger that is still in the cache dir (the default until 2.15) stays in use until you move
it; `hive status` says where to.

## Search and context

`hive_search` uses SQLite FTS5 and project-aware ranking. Notes over 3 KB are indexed as one row per `##` section (pieces near 1.2 KB, `src/chunk.rs`) and search keeps each note's best row. With `rewrites`, the query and each rewording are searched separately and merged by reciprocal rank fusion, `sum 1/(60 + rank)` (`src/fusion.rs`). `hive_graph` loads graphify output and ranks a bounded code neighborhood with Personalized PageRank. `hive_context` combines the active-work row, project memory, ADRs, playbook lessons, task-matched notes, traces, codex threads, and graph symbols within a token budget. A long memory section is cut at a line, and a block at the top names every part that is missing and why.

Vault text is framed as untrusted data with source and age metadata. Quarantined sessions and agents are excluded from read paths. The vault walk does not follow links (`src/vault_files.rs`). MCP serves six tools over stdio; over MCP `hive_skill` only reads local skills and never starts a process (registry search and audited installs are CLI-only).

The index refreshes incrementally by mtime and size, and waits ten times the last vault walk (at least 2 s) before walking again. When a refresh fails, for example because another process holds the index past the busy timeout, an empty answer is an error, never "no matching notes". The full corruption check runs only when the file changed since it last passed (`<db>.checked`). Changed and deleted notes leave the FTS table in one bulk delete. Each MCP server keeps the last parsed `graph.json` until the file changes, graph freshness reads only the commit at the file's tail, and PPR expands at most the 500 strongest edges of a node. Many hive processes can share one index: every connection sets a busy timeout, retries the switch to WAL, and sets up the schema in one IMMEDIATE transaction.

## Learning and governance

- Traces are short signals stored in the disposable index. They fade by half-life and expire after seven days. The ledger keeps the ones left with `hive trace add`, and a new index reads them back.
- Codices and handoffs are immutable Markdown notes with content and provenance hashes.
- Playbook lessons move through scout, quorum, and canonical states. Canonical lessons come first; three exploration slots and any slot left free go to the others, marked `UNVERIFIED`. A new lesson must cite a commit in the vault or the project repo; credit needs a citation and a real test outcome (`hive ledger score-run`); canonical lessons shown to 10 sessions with no new evidence drop back to quorum. See [ACE playbooks](ace.md).
- Ratchet rules are drafted from canonical lessons and require a human acceptance step.
- Quarantine hides the traces, notes and unproven lessons of a selected session or agent and ignores its votes, without deleting anything.
- The core makes no model requests. Skill discovery is an explicit CLI network operation (`--scope all`); a skill is scanned before it is served.
- `hive snapshot` (and the `HIVE_SNAPSHOT=1` Stop hook) commits only the vault files a session wrote, and refuses before staging when a file holds a suspected secret or a note is not UTF-8. `hive lint --staged` and the ratchet gate check the staged bytes (`src/git_read.rs`) and fail when git cannot say what is staged.

## Configuration

Configuration precedence is CLI flags, environment variables, the first `config.toml` found (`~/.config/hive`, then `$XDG_CONFIG_HOME/hive`, then legacy `%APPDATA%\hive`), then portable defaults. A config file that exists or is named with `--config` but cannot be read, or a vault path that is not a folder, stops every command with an error; the hooks exit 0 and `ace hook-start` tells the agent memory is off. `hive status` prints the config file used and the ledger path. See [Setup](setup.md).

## Performance

Measured for 2.10.0 on a synthetic 20k-note vault and a 300k-node, 1M-edge graph through one MCP server: first index build 18 s, `hive_context` 1.2-2.8 s, a cached `hive_graph` call 0.3 s, a hub query 81 ms, warm search about 0.5 s. One cached 300k-node graph holds about 550 MB per server. On the real graphs (1-4k nodes) a graph load takes tens of milliseconds. These are reference measurements, not guarantees; `hive bench` force-refreshes the configured index before measuring.

See the [changelog](../CHANGELOG.md) for release history and [README](../README.md) for the current feature overview.
