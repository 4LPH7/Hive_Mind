# Design decisions

These decisions describe the current v2.8.0 implementation. Historical release
trade-offs remain in the [changelog](../CHANGELOG.md).

| Decision | Alternative | Reason |
|---|---|---|
| Markdown vault is canonical; SQLite indexes and traces are rebuildable | Store notes and indexes as equal sources of truth | One source avoids sync drift and makes the index disposable |
| Native Rust binary is the engine; Python files are compatibility launchers | Maintain two engines | One implementation keeps behavior and fixes consistent |
| MCP uses stdio and exposes read-only vault tools | Run a daemon or expose a network port | No service needs to stay running and MCP cannot directly edit vault notes |
| SQLite FTS5 BM25 searches notes; graphify JSON provides code relationships | Add embeddings or duplicate graph data in SQLite | Keep dependencies and duplicated state small until public evaluation shows a need |
| PPR ranks graph neighborhoods; BM25 handles note search | Apply graph ranking to every note query | Code structure and note retrieval are different signals |
| ACE merges small deltas deterministically; only canonical lessons are injected | Rewrite the full playbook after each task | Itemized edits preserve evidence and are reviewable |
| Skill discovery is an explicit network action; installs pass a content audit | Install remote instructions without review | Skill text becomes agent context, so scan before writing it locally |
| Hive core makes no model API requests | Route inference through a bundled provider | Keep storage and retrieval independent of model providers; OmniRoute curation was removed in v2.8.0 |
| Personal retrieval questions stay outside the public repository | Publish private project queries | The example file documents the format without exposing private data |
| Config precedence is CLI, environment, TOML, portable defaults | Prefer developer-machine paths | A clone should work without inheriting the author's directory layout |

## Not built yet

| Idea | Revisit when |
|---|---|
| Embedding search | A public synthetic evaluation set shows BM25 misses that embeddings can recover |
| Automatic graph refresh after commits | Stale graph warnings repeatedly interrupt work |
| Symbol-anchored note staleness | A decision becomes misleading because the referenced code changed |
| Linux and macOS release binaries | Users need downloads beyond the current Windows x64 release |
