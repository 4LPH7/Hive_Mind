# Design decisions

These decisions describe the current v2.10.0 implementation. Historical release
trade-offs remain in the [changelog](../CHANGELOG.md).

| Decision | Alternative | Reason |
|---|---|---|
| Markdown vault is canonical; the SQLite index is rebuildable, with traces left by hand kept in the ledger | Store notes and indexes as equal sources of truth | One source avoids sync drift and makes the index disposable |
| What hive cannot read never counts as empty, and a lesson without a state record is unproven | Skip damaged lines; treat a missing record as canonical | One bad byte or one lost file made every lesson trusted and lifted every quarantine without a word |
| hive keeps every playbook line it did not write | Rewrite the file from the lessons it understood | An intro, extra header keys and your own sections were lost at the next `hive ace apply` |
| Native Rust binary is the engine; Python files are compatibility launchers | Maintain two engines | One implementation keeps behavior and fixes consistent |
| MCP uses stdio and exposes read-only vault tools | Run a daemon or expose a network port | No service needs to stay running and MCP cannot directly edit vault notes |
| SQLite FTS5 BM25 searches notes; graphify JSON provides code relationships | Embeddings by default, or duplicate graph data in SQLite | BM25 met the retrieval targets; embeddings exist only as the opt-in `semantic` cargo feature, used as a rescue when BM25 is weak, because the held-out gain stayed below the bar |
| Plain-language questions are answered by multi-query fusion: the calling agent passes 2-3 keyword rewrites, each is searched and the lists are merged by reciprocal rank | Embeddings to bridge wording | The caller is already a language model; its rewrites lifted held-out v2 nDCG@5 from 0.79 to 0.94, where static embeddings never cleared the +0.10 paraphrase bar |
| Long notes are indexed per `##` section (pieces near 1.2 KB); search keeps the best chunk per note | Index whole files, or chunk every note | BM25 length normalisation buried one section of a journal day or the 20 KB global playbook; short notes stay whole |
| Lint never raises an ERROR nobody can clear | Flag every bad value as ERROR | An immutable codex with a legacy `agent:` can only be fixed by tampering, so it is INFO |
| PPR ranks graph neighborhoods; BM25 handles note search | Apply graph ranking to every note query | Code structure and note retrieval are different signals |
| ACE merges small deltas deterministically; lessons that are not canonical are shown with an `UNVERIFIED` label | Rewrite the full playbook after each task, or hide unproven lessons | Itemized edits preserve evidence and are reviewable; a lesson nobody sees can never be proven |
| A lesson's source must be a commit in the vault or the scope's project repo | Accept error strings, session ids or PR numbers as sources | A commit can be checked by anyone; free-text sources could be forged to push a lesson through quorum |
| Lesson credit needs a citation and a real test outcome | Credit every bullet shown in a session | Showing a bullet proves nothing; a cited bullet in a session whose tests ran is the closest cheap signal of use |
| Skill discovery and installs are CLI-only; installs pass a content audit | Let MCP clients install remote instructions | Skill text becomes agent context, so a model call must never fetch it; scan before writing it locally |
| Hive core makes no model API requests | Route inference through a bundled provider | Keep storage and retrieval independent of model providers; OmniRoute curation was removed in v2.8.0 |
| Outside Windows the ledger defaults to `~/.local/state/hive`, the index and other caches to `~/.cache/hive` | One folder for all of it | Cleaners may empty a cache folder, and nobody can rebuild a ledger |
| State (index, ledger, hook state, artifacts) defaults to `~/.local/state/hive` on Windows | `%LOCALAPPDATA%\hive` | The Claude desktop app (MSIX) redirects files it creates under AppData to a private store, which split the SQLite WAL from every other client |
| A missing vault or unreadable config stops hive with an error; hooks report it instead of failing the session | Fall back to `~/Documents/Vault` and continue | A silent empty vault gave every agent no memory and no error |
| Config lookup: `~/.config/hive` first, `%APPDATA%\hive` last | AppData first | One path every client can see |
| Scale through cheap fixes: bulk FTS deletes, a walk-cost refresh throttle, one cached graph per server, capped hub expansion | File watcher, background daemon, interned graph ids | Measured on a 20k-note vault and a 300k-node graph, these removed every multi-second call without a new dependency |
| Releases are versioned folders with a SHA-stamped binary and a manifest; clients use `HIVE_BIN` | Serve `target/release` | A build that cargo overwrites cannot be traced or rolled back |
| Personal retrieval questions stay outside the public repository | Publish private project queries | The example file documents the format without exposing private data |
| Config precedence is CLI, environment, TOML, portable defaults | Prefer developer-machine paths | A clone should work without inheriting the author's directory layout |

## Not built yet

| Idea | Revisit when |
|---|---|
| Automatic graph refresh after commits | Stale graph warnings repeatedly interrupt work (graphify's own `graphify hook install` covers one repository) |
| Symbol-anchored note staleness beyond `adr-stale` | A decision becomes misleading because the referenced code changed |
| Linux and macOS release binaries | Users need downloads beyond the current Windows x64 release |
| Clients that call the release binary directly instead of the Python launchers | A broken development checkout takes every client down |
| Interned graph ids to cut memory | A real repository's graph passes about 100k symbols (a 300k-node graph holds ~550 MB per server) |
| A failure-loop guard (redirect a turn that keeps failing), as in [TokenEconomizer](https://github.com/microsoft/TokenEconomizer) | A transcript replay shows real loops in at least ~1 of 100 turns. On 2,958 real Claude Code turns (12,183 shell calls, 907 failures) the same command failed the same way 3 times in a turn 0 times, and a looser rule found 1 real loop; a guard would need a hook on every shell call |

## Rejected integrations

| Tool | Why not in hive |
|---|---|
| TokenEconomizer micro-skills | Same job as the ACE playbook; a second fact set at session start, learned through model calls |
| [rtk](https://github.com/rtk-ai/rtk) | Shell-output compression belongs to the shell hook layer (lean-ctx or rtk, never both); hive's artifact offload already keeps head, signal lines, tail and a pointer for its own large results |
| [pxpipe](https://github.com/teamchong/pxpipe) | Renders context as images through a local API proxy; by its own measurements the Claude 5.5 family reads dense rendered text poorly (0-3 of 15 exact), and hive does not proxy model traffic |
