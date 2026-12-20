# Setup

Set up the native Hive binary, a Markdown vault, and MCP connections for your agents.

## Requirements

- Rust stable and Cargo to build the engine.
- Git.
- Python 3.10+ only if you use the compatibility launchers (`hive.py`, `ace.py`, `lint.py`) or the test-cache helper.
- Optional: [graphify](https://docs.graphify.com) for code-graph results.

## Build and verify

```sh
git clone https://github.com/4LPH7/Hive_Mind.git
cd Hive_Mind
cargo test
cargo build --release
cargo run --release -- status
```

The binary is `target/release/hive` (`target/release/hive.exe` on Windows). The tests use temporary data.

Python compatibility launchers call the same binary; they are not a second engine. They use `HIVE_BIN` first (a
missing file is an error, never a fallback), then `target/release/hive(.exe)` in the checkout, then `hive` on
`PATH`. `hive --version` prints `<version>+<commit>`. MCP `hive_status` shows the running version and
executable. On Windows, restart the parent applications together after changing the user environment.
Check each client's `hive_status` before sharing an index. An older process may still point at a checkout build.

Use a stable `HIVE_SESSION_ID` for all CLI calls from one session if the client supplies no session ID.
Give each independent session its own ID. Set `HIVE_AGENT` when the client cannot be detected.
The test cache honors `HIVE_BIN` and otherwise searches PATH for the native executable.

When upgrading, earlier traces remain readable until expiry. Their old session lists recorded no
per-session summary, agent or timestamp, so new proposals require fresh evidence. No vault migration is needed.

## Configure the vault

Set paths in `config.toml` or with environment variables. Precedence is CLI flags, environment, config file, then defaults.

```toml
vault = "/absolute/path/to/your/vault"
projects = "/absolute/path/to/your/projects"
```

Default config locations, first match wins (since 2.10; `roots.toml` is read from all three):

1. `~/.config/hive/config.toml` (all platforms; on Windows `%USERPROFILE%\.config\hive`). Use this one.
2. `$XDG_CONFIG_HOME/hive/config.toml`.
3. `%APPDATA%/hive/config.toml` (legacy). The Claude desktop app keeps a private copy of AppData, so a config
   written there from inside it is invisible to every other client.

`hive status` prints the config file it used and the ledger path: run it from each client's shell to check they
all resolve the same files. A config file that exists or is named with `--config` but cannot be read stops hive
with an error instead of falling back to defaults.

### Large and messy projects

hive is built for vaults of tens of thousands of notes and monorepo graphs of hundreds of thousands of symbols
(measured on a synthetic 20k-note vault and a 300k-node, 1M-edge graph):

- The index refreshes incrementally (mtime and size), and waits ten times the last vault walk before walking
  again, so a vault whose listing takes seconds does not slow every search. New notes can take up to that long
  to appear (about 30 s on a 20k-note vault; 2 s on small vaults). The first index build is a one-time cost
  (~20 s for 20k notes).
- An MCP server keeps the last parsed `graph.json` and reuses it until the file changes; graph freshness reads
  only the file's tail. A hub symbol (a logger or config wired to half the repo) expands through at most its
  500 strongest edges.
- Memory: one cached 300k-node graph holds ~550 MB per MCP server, and each client runs its own server.
  `hive_context(project)` uses the graph in the project's top-level folder (`<projects>/<folder>/graphify-out`).
  Per-package graphs in a monorepo work with `hive_graph(repo="<full path to the package>")` only, so keep one
  graph at the repo root if you want the code-graph section in `hive_context`.
- Vault folders named `templates` or `graph` are skipped only at the vault root; inside a project they are
  indexed. Dot folders, `_template`, `_attachments`, `node_modules` and `Python` are skipped at any depth.

Set these environment variables when you prefer not to edit the config file:

| Variable | Purpose |
|---|---|
| `HIVE_VAULT` | Markdown vault root |
| `HIVE_PROJECTS` | Parent directory containing code repositories |
| `HIVE_DB` | Disposable SQLite index path |
| `HIVE_LEDGER` | Session telemetry path |
| `HIVE_ARTIFACTS` | Large-result cache directory |
| `HIVE_ACE_STATE` | Stop-hook checkpoint state |
| `HIVE_ACE_DISABLE=1` | Disable the Claude/Codex stop checkpoint prompt |
| `HIVE_SNAPSHOT=1` | Stop hook commits only the vault files the session wrote (secret check first) |
| `HIVE_BIN` | Binary the Python launchers run |

Without explicit paths, the vault defaults to `~/Documents/Vault`, projects to `~/Projects`, and the index, ledger, hook state and artifact cache to `~\.local\state\hive` on Windows (`~/.cache/hive` elsewhere). `db = "..."` and `ledger = "..."` in `config.toml` override them. Keep them out of `%APPDATA%`/`%LOCALAPPDATA%`: the Claude desktop app redirects files it creates there to its private package store, which other clients cannot see.

If the vault folder does not exist, every command stops with an error naming the path; the hooks exit 0 instead, and `ace hook-start` tells the agent that hive memory is off for the session.

## Prepare the vault

Start with the template at [`examples/vault/AGENTS.md`](../examples/vault/AGENTS.md). A typical layout is:

```text
vault/
├── AGENTS.md
├── CLAUDE.md
├── GEMINI.md
├── _meta/active-work.md
├── _meta/environment.md
├── projects/<slug>/_memory.md
├── projects/<slug>/adrs/
├── journal/
├── inbox/
└── templates/
```

Use the vault's `AGENTS.md` as the shared session protocol. `hive_context` reads project memory and matching notes; MCP does not write vault notes.

Check the vault with `hive status` and `hive lint`. The Python launcher equivalents are `python -I hive.py status` and `python -I lint.py`.

## Build code graphs (optional)

In a code repository, run:

```sh
graphify extract . --code-only
graphify update .
```

Keep `graphify-out/` out of Git (add it to `.gitignore`) and outside the vault, and list runtimes and build output
(`target/`, `Python/`, `node_modules/`) in `.graphifyignore`. `hive graph` reads the graph and reports when it is
stale; after a change that leaves the code topology alone, `graphify update . --force` rewrites it.

## Connect agents

Register the absolute path to the built `hive` binary as an MCP server with the `serve` argument. Copy the client-specific example and replace its path placeholder:

- [Claude Code MCP](../examples/claude-mcp.json)
- [Codex MCP](../examples/codex-config.toml)
- [Antigravity MCP](../examples/antigravity-mcp_config.json)

Restart the client and confirm it can call `hive_status`.

## Optional session hooks

The hook examples use the native `hive ace hook-start` and `hive ace hook-stop` commands. Replace `<absolute-path-to-hive>` with the built binary path:

- [Claude Code hooks](../examples/claude-settings-hooks.json)
- [Codex hooks](../examples/codex-hooks.json)

Review and trust changed Codex hooks in Codex's `/hooks` screen before relying on them.

SessionStart adds relevant playbook lessons. Stop asks for an ACE checkpoint after enough tool calls and edits; `HIVE_ACE_DISABLE=1` turns off that prompt.

## Untangle with Hive (optional)

Follow the [dependency setup](../skills/untangle/references/setup.md). Put the complete
`skills/untangle` directory in `~/.codex/skills/untangle` or `~/.claude/skills/untangle`.
For shared installs link those paths to one maintained copy. Antigravity uses
`~/.gemini/antigravity/skills/untangle` and Hive also scans `~/.gemini/config/skills`.

Verify with `hive skill "untangle" --scope local --auto-install false`. This returns
instructions. Ask the agent to run `$untangle` to refactor, explain and map the worktree,
or `$untangle --audit` to leave source untouched. Hive supplies project decisions and
checks the result against Graphify. CodeGraph and Understand Anything keep separate local indexes.

## Frontend skill (optional)

Copy `skills/polish/` to `~/.claude/skills/`, `~/.codex/skills/` and `~/.gemini/antigravity/skills/`.
Agents load it for any UI work. Its gate needs no install:

```bash
python -I ~/.claude/skills/polish/scripts/slopcheck.py src/
```

## Maintenance

| When | Command |
|---|---|
| Run the test suite | `cargo test` |
| Run tests and record the outcome for the learning loop | `hive ledger score-run -- cargo test` (or `python scripts/testcache.py run -- cargo test`) |
| Check which binary, config and ledger a client uses | `hive --version`, then `hive status` |
| Check the vault | `hive lint` |
| Measure the learning loop on a ledger copy | `hive replay` with `HIVE_LEDGER` and `HIVE_VAULT` pointed at copies |
| Evaluate retrieval with your private question set | `hive eval [path/to/eval_golden.json]` |
| Refresh a repository graph | `graphify update .` |

`hive bench` force-refreshes the configured index before measuring. It updates the local disposable index, so expect a refresh when you run it.
