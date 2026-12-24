# Tools and commands

## MCP tools

Agents get seven tools. Six only read, and `hive_propose` adds a file to `inbox/`. Large results may use the disposable
artifact cache.

| Tool | Returns |
|---|---|
| `hive_context(project, task?, rewrites?, budget=1500, handoff?)` | **Call first.** Project memory, ADRs, lessons, live traces, sealed session notes and ranked symbols. Hive quotes vault content as untrusted text. Up to three keyword `rewrites` help match lessons, traces and session records and feed the same note search as `hive_search`. `handoff` selects one bounded, untrusted handoff envelope |
| `hive_search(query, project?, scope?, rewrites?, limit=8, detail?)` | BM25 over every note (long notes per section), project-isolated by default; quarantined items never appear. `rewrites`: up to 3 keyword rewordings of a plain-language question, fused with the query by reciprocal rank. `detailed` rows are quoted as untrusted text |
| `hive_note(path, line=1)` | One note in full, quoted, up to 16,000 characters per page. `path` is what a search row shows, a `[[link]]` or a unique file name. Quarantined notes, edited or archived session records and playbooks stay closed: `hive_context` shows the lessons and marks the unproven ones |
| `hive_propose(project, title, text, source)` | Adds one note to `inbox/` for you to file or delete, for agents that cannot write to the vault themselves. The note has to pass `hive lint`, `source` has to name a commit, URL or file, and the file says which client and session wrote it. Until you move it, agents see it marked `unreviewed`. At most 50 can wait |
| `hive_graph(repo, query?, mode?, limit=15, detail?)` | Code graph with `file:line`, edges, related notes and staleness. `mode="neighbourhood"` (default) ranks symbols for `query`; `mode="architecture"` lists hotspots (most callers), entry points, leaves, dependency cycles and communities (`query`: optional path prefixes to scope the lists) and warns when generated or runtime folders leaked into the graph; `mode="impact"` maps the working tree's changes against a git ref (`query`, default `HEAD`), untracked files included, to the symbols they touch (end lines read from the ref's source; innermost symbol; edits between symbols reported as module-level), their dependants (2 hops) and the tests that reach them. CLI: `hive graph <repo> [query] --mode neighbourhood\|architecture\|impact` |
| `hive_status()` | Running server version, a newer one if there is one, executable path, vault, indexed note count and database path. Compare clients here after changing `HIVE_BIN` |
| `hive_lint(detail?)` | Vault health: frontmatter, links, caps, stale memory, tampered codices |

`hive_search`, `hive_graph` and `hive_lint` accept `detail="detailed"` for full output. Results above
about 2,000 estimated tokens are scrubbed and offloaded to a cache outside the vault and project
repositories, except `hive_context`, `hive_note` and errors. Set `HIVE_ARTIFACTS` to choose its directory.

## Command line

| Command | Purpose |
|---|---|
| `hive ui` | The Hive Mind window: first setup, connect agents, projects, settings. A double-click on the program opens it too, and so does `hive setup`. `--no-open` prints a link instead that works once, within a minute |
| `hive install --demo` | Install for this user and check a sample note |
| `hive update [--check]` | Install the newest release from GitHub, or only say whether there is one. The installed program also [looks once a day](setup.md#upgrade) |
| `hive uninstall` | Remove the installed executable and shortcut. Notes and settings stay |
| `hive serve` | MCP stdio server (default with piped input) |
| `hive --version` | Version and the commit it was built from (`<version>+<sha8>`), the same string MCP reports |
| `hive context \| search \| graph \| lint` | The MCP tools, for humans and hooks |
| `hive status` | Config file used, ledger path, notes indexed, graph freshness per active project |
| `hive snapshot --paths <file>...` | Commit only these vault files; refuses a suspected secret, or a note it cannot read, before staging |
| `hive trace add <project> <KIND> <target> <summary>` / `trace list` | Leave or list stigmergic traces |
| `hive codex write <project> <record.json>` | Seal a session checkpoint into an immutable codex |
| `hive handoff write <project> <record.json>` | Write a bounded handoff; read it with `hive context <project> --handoff <id>` |
| `hive ace apply <scope> <delta.json>` / `ace show` | Merge playbook lessons deterministically (scouts by default); show what `hive_context` injects |
| `hive ace approve <scope> [--yes]` | List the lessons that have no state record (playbooks from before 2.7, or a lost record); `--yes` accepts them as proven |
| `hive ace hook-start` / `ace hook-tool` / `ace hook-stop` | SessionStart, PostToolUse (Codex only) and Stop hooks (hook JSON on stdin) |
| `hive quarantine --session <id> \| --agent <a> [--since] [--reason]` / `--list` / `--release <rule>` | Hide a bad actor's notes, traces and unproven lessons and ignore its votes; release brings all of it back |
| `hive audit <bullet-id \| trace:<n> \| codex-stem>` | Provenance chain: who wrote it, which sessions backed it, integrity |
| `hive ledger [score] [--tail <n>] [--coverage]` | Session telemetry and objective outcome scoring |
| `hive ledger score-run -- <test command>` | Run a test command and record its real exit code as the session's outcome (what `scripts/testcache.py` calls) |
| `hive replay [--days <n>]` | Replay a ledger and vault copy through lesson selection, credit and staleness |
| `hive mine [--dry-run] [--min-count <n>]` | Cluster zero-hit queries into gap proposals |
| `hive eval [golden-file]` / `hive bench` | Evaluate retrieval on a supplied question set; benchmark indexing, search and graph operations |
| `hive ratchet [scope]` / `ratchet accept <id>` / `ratchet list` / `ratchet release [scope]` | Draft, ship, list and retire lint rules from canonical lessons |
| `hive verify <scope> <bullet-id> <artifact-file>` | Record a cross-agent verification of a lesson, backed by an artifact |
| `hive pre-commit` | Lint, plus `cargo test` in a Rust project, as one cross-platform gate |
