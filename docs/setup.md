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

Python compatibility launchers call the same binary; they are not a second engine. Set `HIVE_BIN` if the binary is not on `PATH`.

## Configure the vault

Set paths in `config.toml` or with environment variables. Precedence is CLI flags, environment, config file, then defaults.

```toml
vault = "/absolute/path/to/your/vault"
projects = "/absolute/path/to/your/projects"
```

Default config locations:

- Windows: `%APPDATA%/hive/config.toml`.
- macOS and Linux: `$XDG_CONFIG_HOME/hive/config.toml`, or `~/.config/hive/config.toml`.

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

Keep `graphify-out/` out of Git and outside the vault. `hive graph` reads the graph and reports when it is stale.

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

## Maintenance

| When | Command |
|---|---|
| Run the test suite | `cargo test` |
| Check the vault | `hive lint` |
| Evaluate retrieval with your private question set | `hive eval [path/to/eval_golden.json]` |
| Refresh a repository graph | `graphify update .` |

`hive bench` force-refreshes the configured index before measuring. It updates the local disposable index, so expect a refresh when you run it.
