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
| Search index and traces | `HIVE_DB` or the platform cache default | Disposable; rebuilt from source notes |
| Session ledger | `HIVE_LEDGER` or the platform cache default | Local telemetry; not part of the vault |
| Code graph | Each repository's `graphify-out/graph.json` | Read-only input; refreshed by graphify |
| Large MCP results | `HIVE_ARTIFACTS` or the platform cache default | Content-addressed cache; old entries purged when writing |
| Ratchet rules and quarantine policies | Vault metadata | Human-reviewed policy records |

## Search and context

`hive_search` uses SQLite FTS5 and project-aware ranking. `hive_graph` loads graphify output and ranks a bounded code neighborhood with Personalized PageRank. `hive_context` combines the active-work row, project memory, ADRs, playbook lessons, task-matched notes, traces, codex threads, and graph symbols within a token budget.

Vault text is framed as untrusted data with source and age metadata. Quarantined sessions and agents are excluded from read paths. MCP serves six tools over stdio; `hive_skill` can install a requested skill only after its audit gate.

## Learning and governance

- Traces are short signals stored in the disposable index. They fade by half-life and expire after seven days.
- Codices and handoffs are immutable Markdown notes with content and provenance hashes.
- Playbook lessons move through scout, quorum, and canonical states. Only canonical lessons are injected.
- Ratchet rules are drafted from canonical lessons and require a human acceptance step.
- Quarantine hides traces, notes, and proposals from a selected session or agent without deleting them.
- The core makes no model requests. Skill discovery is an explicit network operation; installed skill content is scanned before use.

## Configuration

Configuration precedence is CLI flags, environment variables, the discovered `config.toml`, then portable defaults. Set `HIVE_VAULT` and `HIVE_PROJECTS` explicitly for non-default locations. See [Setup](setup.md).

## Performance

The v2.8.0 release notes record graph-load runs of about 38 ms for 3,427 nodes and 26 ms for 2,247 nodes, measured with `hive bench`. These are reference measurements, not guarantees. `hive bench` force-refreshes the configured index before measuring, so it updates the local disposable index.

See the [changelog](../CHANGELOG.md) for release history and [README](../README.md) for the current feature overview.
