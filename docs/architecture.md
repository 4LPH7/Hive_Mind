# Architecture

`hive` is a native Rust binary for shared agent memory. Markdown in the vault is canonical; the SQLite search index and graph data are derived and rebuildable.

## Runtime

| Area | Implementation | Reads | Writes |
|---|---|---|---|
| CLI and configuration | `src/main.rs`, `src/subcommands.rs`, `src/commands.rs`, `src/common.rs` | CLI, environment, TOML | Local config-derived state |
| MCP and retrieval | `src/mcp.rs`, `src/mcp/`, `src/index.rs`, `src/packer.rs` | Markdown vault, SQLite index | Disposable SQLite index; new files in `inbox/` |
| Clients: installer profiles, agent names | `src/clients.rs`, `src/setup.rs` | What a client calls itself | None |
| Session hooks | `src/hooks.rs` | Hook JSON, Claude Code's transcript | Ledger, hook state |
| Code graph | `src/graph.rs` | `graphify-out/graph.json` and its manifest | None |
| Traces and telemetry | `src/trace.rs`, `src/ledger.rs`, `src/scoring.rs` | Session events | SQLite traces and local ledger |
| Codices and handoffs | `src/codex.rs` | JSON checkpoint record | Immutable Markdown notes in the vault |
| ACE and quorum | `src/ace.rs`, `src/quorum.rs` | Playbooks and sidecars | Playbook changes via explicit `hive ace apply` |
| Ratchet and governance | `src/ratchet.rs`, `src/governance.rs`, `src/policy.rs` | Canonical lessons and rules | Proposals and policy records |
| Lint | `src/lint.rs`, `src/hygiene.rs` | Vault notes | None |
| Large-result offload | `src/artifact.rs` | MCP output | Content-addressed files outside the vault and projects |

`hive.py`, `ace.py`, and `lint.py` are Python compatibility launchers. They invoke the Rust binary; the project no longer maintains a Python engine.

## Layers

| Layer | What it does | Where it lives |
|---|---|---|
| **Retrieval** | BM25 over SQLite FTS5 (titles weighted x5, ADRs and memory boosted, long notes indexed per section, weak tail cut), multi-query reciprocal rank fusion of agent rewrites, Personalized PageRank over [graphify](https://docs.graphify.com) code graphs, packed to a token budget | `src/index.rs`, `src/chunk.rs`, `src/fusion.rs`, `src/graph.rs`, `src/packer.rs` |
| **Stigmergy** | Agents leave `DEAD_END`, `RECENT_FIX` and `HOT_FILE` traces that decay by half-life. Only a *different* real session can reinforce one | `src/trace.rs` |
| **Codices** | Session checkpoints become notes with a checksum (`content_sha256`), written once. Editing one is a lint `ERROR`, and only intact, sealed codices with `status: active` feed `hive_context` (set `status: archived` to close one) | `src/codex.rs` |
| **Handoffs** | Role-aware, token-bounded transfer of outcomes, completed steps, files, dead ends and open threads | `hive handoff`, `src/codex.rs` |
| **Concise output** | Search, graph and lint return short results by default; full detail on request | `src/mcp/tools.rs` |
| **Artifact offload** | Large MCP results are secret-scrubbed and cached outside the vault and project repositories; files older than 7 days are purged on write | `src/artifact.rs` |
| **Quorum** | New lessons start as *scouts*. Lessons backed by 2+ sessions with score 1.5 or higher become *canonical* and come first; agents see the others marked `UNVERIFIED` | `src/quorum.rs` |
| **Conflicts** | Lessons that seem to contradict each other (opposite wording, 2 or more shared terms) are listed; a challenger must beat the incumbent by +1.0. The loser drops back to quorum and is shown as `UNVERIFIED`, never deleted | `src/quorum.rs`, `_meta/_conflicts.md` |
| **Governance** | `hive quarantine` hides a session's or agent's notes, traces and unproven lessons, and stops counting its votes, until you release it. `hive audit` shows the full provenance chain | `src/governance.rs` |
| **ACE playbooks** | Deterministic delta merges of lessons with helpful and harmful counters and atomic locking. Every new lesson cites a commit; credit needs a citation and a real test outcome (`hive ledger score-run`); 3 exploration slots, plus any slot canonical lessons leave free; lessons shown to 10 sessions with no new evidence drop back to quorum | `src/ace.rs`, `src/exposure.rs`, `skills/hive-ace` |
| **Ratchet rules** | Canonical lessons that ban a token can be drafted into lint rules; a human accepts each one | `src/ratchet.rs` |

## Data flow

```mermaid
flowchart LR
  A[Claude Code / Codex / Antigravity] -->|stdio MCP| M[hive Rust process]
  A -->|reviewed Markdown edits| V[(Vault)]
  V --> I[(Disposable SQLite FTS5 index)] --> M
  G[graphify graph.json] --> M
  M -->|traces| I
  M -->|codices, handoffs and proposals| V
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
| Hook state (`ace-state.json`, and `ace-tools/` for Codex) | Next to the index | Disposable. `ace-tools/` holds which tools ran and which files a patch touched, for 7 days, never commands or contents |
| Code graph | Each repository's `graphify-out/graph.json` | Read-only input; refreshed by graphify |
| Large MCP results | `HIVE_ARTIFACTS` or `<cache dir>/artifacts` | Content-addressed cache; old entries purged when writing |
| Lesson states, ratchet rules and quarantine rules | Vault metadata | What hive trusts; a file it cannot read is an error, never empty |

The cache dir is `$XDG_CACHE_HOME/hive` (`~/.cache/hive`) and the state dir `$XDG_STATE_HOME/hive`
(`~/.local/state/hive`). On Windows both are `%USERPROFILE%\.local\state\hive`, never under
`%APPDATA%`/`%LOCALAPPDATA%`: the Claude desktop app (MSIX) redirects files it creates there to a private store that
other clients cannot see. A ledger that is still in the cache dir (the default until 2.15) stays in use until you move
it; `hive status` says where to.

## Search and context

`hive_search` uses SQLite FTS5 and project-aware ranking. Notes over 3 KB are indexed as one row per `##` section (pieces near 1.2 KB, `src/chunk.rs`) and search keeps each note's best row. With `rewrites`, the query and each rewording are searched separately and merged by reciprocal rank fusion, `sum 1/(60 + rank)` (`src/fusion.rs`). SQLite only finds whole words. Japanese, Chinese and Thai do not mark where one ends, and many languages change the ending, so words with letters outside Latin are also indexed as overlapping pieces: 2 letters in Chinese, Japanese and Korean, else 3 (`src/tokens.rs`). Of a question with more than 64 pieces, the rarest 64 are looked up. `hive_graph` loads graphify output and ranks a bounded code neighborhood with Personalized PageRank. `hive_context` combines the active-work row, project memory, ADRs, playbook lessons, task-matched notes, traces, codex threads, and graph symbols within a token budget. A long memory section is cut at a line, and a block at the top names every part that is missing and why.

Vault text is framed as untrusted data with source and age metadata. Quarantined sessions and agents are excluded from read paths. The vault walk does not follow links (`src/vault_files.rs`). MCP serves seven tools over stdio. A request that names protocol version 2026-07-28 is answered from that request alone (`src/mcp/modern.rs`), every other by the version agreed on with `initialize`, back to 2024-11-05. `hive_propose` is the only tool that writes, and only new files in `inbox/` (`src/mcp/notes.rs`).

The index refreshes incrementally by mtime and size, and waits ten times the last vault walk (at least 2 s) before walking again. When a refresh fails, for example because another process holds the index past the busy timeout, an empty answer is an error, never "no matching notes". The full corruption check runs only when the file changed since it last passed (`<db>.checked`). Changed and deleted notes leave the FTS table in one bulk delete. Each MCP server keeps the last parsed `graph.json` until the file changes, graph freshness reads only the commit at the file's tail, and PPR expands at most the 500 strongest edges of a node. Many hive processes can share one index: every connection sets a busy timeout, retries the switch to WAL, and sets up the schema in one IMMEDIATE transaction.

## Learning and governance

- Traces are short signals stored in the disposable index. They fade by half-life and expire after seven days. The ledger keeps the ones left with `hive trace add`, and a new index reads them back.
- Codices and handoffs are immutable Markdown notes with content and provenance hashes.
- Playbook lessons move through scout, quorum, and canonical states. Canonical lessons come first; three exploration slots and any slot left free go to the others, marked `UNVERIFIED`. A new lesson must cite a commit in the vault or the project repo; credit needs a citation and a real test outcome (`hive ledger score-run`); canonical lessons shown to 10 sessions with no new evidence drop back to quorum. See [ACE playbooks](ace.md).
- Ratchet rules are drafted from canonical lessons and require a human acceptance step.
- Quarantine hides the traces, notes and unproven lessons of a selected session or agent and ignores its votes, without deleting anything.
- Hive makes no model requests. Only `src/update.rs` goes online: `hive update`, and once a day `hive update --auto`, a process of its own that the installed program starts. It writes `update.json` beside the index, and everything else only reads that. `hive ui` answers one browser window on 127.0.0.1 (`src/ui.rs`) and ends with it.
- `hive snapshot` (and the `HIVE_SNAPSHOT=1` Stop hook) commits only the vault files a session wrote, and refuses before staging when a file holds a suspected secret or a note is not UTF-8. `hive lint --staged` and the ratchet gate check the staged bytes (`src/git_read.rs`) and fail when git cannot say what is staged.

### Why traces fade

<img src="../assets/readme/decay.svg" alt="Trace strength curves: HOT_FILE half-life 12 h, DEAD_END 24 h, RECENT_FIX 48 h; hidden below 0.15" width="100%">

A warning that was true yesterday may be wrong next week. Traces live in the disposable index, never in
the vault; the ledger keeps the ones left with `hive trace add`, so a new index gets them back. They weaken as `w0 * 2^(-age / half-life)` (half-lives: `HOT_FILE` 12 h, `DEAD_END` 24 h,
`RECENT_FIX` 48 h), drop out of active results below `0.15`, and expire after 7 days. For a fix or dead end,
Hive matches the project, kind, target and summary after normalizing whitespace. Opposite findings on
the same file stay separate. Each identified session counts once. Two eligible sessions can draft an
`inbox/` proposal for review. `HOT_FILE` groups activity by target and never proposes a lesson.

## Configuration

Configuration precedence is CLI flags, environment variables, the first `config.toml` found (`~/.config/hive`, then `$XDG_CONFIG_HOME/hive`, then legacy `%APPDATA%\hive`), then portable defaults. A config file that exists or is named with `--config` but cannot be read, or a vault path that is not a folder, stops every command with an error; the hooks exit 0 and `ace hook-start` tells the agent memory is off. `hive status` prints the config file used and the ledger path. See [Setup](setup.md).

## Performance

[Speed and search quality](performance.md) has measurements on a large vault and graph, and `tools/bench_scale.py` repeats them. `hive bench` measures your own vault; it force-refreshes the configured index first.

## Releases

A tag `v<version>` starts `.github/workflows/release.yml`. It runs the tests, builds for Windows x64, signs which commit each file came from, and makes a draft that a person publishes. See [how to verify a download](setup.md#verify-a-download).

See the [changelog](../CHANGELOG.md) for release history and [Tools and commands](commands.md) for the current features.
