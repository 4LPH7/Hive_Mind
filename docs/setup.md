# Setup

## Windows installation

[Download the Windows x64 executable](https://github.com/4LPH7/Hive_Mind/releases/latest) and double-click it.
The Hive Mind window opens. It suggests the Obsidian vaults and code folders it finds, and **Set up Hive Mind** installs
the program there. Then it lists the agents on your PC. **Connect** adds Hive's entry to the settings of Claude Code, Codex,
Antigravity or Cursor: it shows the entry first, leaves everything else in the file alone and can undo it. For any other
client it shows [the entry to copy](#agent-profiles). Nothing is changed before you click, and PATH is left alone.

The window is a page that Hive shows on your PC only, in Microsoft Edge without tabs. Hive ends when you close it. On Windows
before 11 24H2 a console window can flash up for a moment.

Or use Node.js with npm on Windows x64:

```powershell
npx --yes https://github.com/4LPH7/Hive_Mind/releases/download/v3.2.0/hive-setup.tgz
```

This versioned package contains the executable. No npm login or global package installation is required.
No arguments opens the window. With Node.js 18+, append `--cli` for guided prompts in your terminal.
Use `install` for unattended setup, or `--help` to see native installation flags.
Without Node, pass the same arguments directly to the downloaded executable.

```powershell
npx --yes https://github.com/4LPH7/Hive_Mind/releases/download/v3.2.0/hive-setup.tgz install --install-dir "D:\Apps\Hive" --vault "D:\Notes" --projects "D:\Code" --agents cursor,trae,vscode
```

All flags are optional. Choose absolute paths. `--install-dir` sets the executable folder
(default `~/.local/share/hive/bin`). Hive remembers it in `~/.local/share/hive/install-dir.txt`
for upgrades and removal. To move Hive, uninstall it first, reinstall and update your client paths.
Use `--demo` only if you want a sample note. The Start menu shortcut is a choice in the window.
Default vault and project paths are `~/Documents/Vault` and `~/Projects`. Existing configuration and environment overrides
take precedence in setup. To change locked fields, edit [your settings](#configure-the-vault) and reopen setup.
Choose a dedicated vault. Your AI client may send retrieved text to its provider.

```powershell
$hive = "$HOME\.local\share\hive\bin\hive.exe"
& $hive status
& $hive context demo   # look for SQLite if you added the sample
& $hive ui             # open the window
```

Use the installed path in place of `hive` in the examples below. The agent runs `serve` over stdio.
For other systems see [Linux and macOS](#linux-and-macos).

### Agent profiles

One installation serves all your clients. The window connects the first four in this table by itself and shows the
entry for the others under **Another agent**. On the command line pick any of them with `--agents` and comma-separated IDs:
Hive writes their settings to `hive-connections.txt` in the install folder. A new export replaces that file. Without a
selection, the command prints all of them and writes no file.

Add the entry to the settings your client already has. Keep the others.

| ID | Client | Where the settings go |
|---|---|---|
| `claude` | [Claude Code](https://code.claude.com/docs/en/mcp) | `.mcp.json` in your project. Claude Desktop takes the same entry in [`claude_desktop_config.json`](https://modelcontextprotocol.io/docs/develop/connect-local-servers) |
| `codex` | [Codex](https://learn.chatgpt.com/docs/extend/mcp) | `~/.codex/config.toml` |
| `antigravity` | [Antigravity](https://antigravity.google/docs/mcp), app, IDE and CLI | `~/.gemini/config/mcp_config.json` |
| `cursor` | [Cursor](https://cursor.com/docs/mcp), now called Grok Build | `~/.cursor/mcp.json` |
| `vscode` | [VS Code](https://code.visualstudio.com/docs/agents/reference/mcp-configuration) with Copilot | `~/.copilot/mcp-config.json` |
| `copilot` | [GitHub Copilot CLI](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-mcp-servers) | The same file as VS Code |
| `devin` | [Devin Desktop and CLI](https://docs.devin.ai/cli/extensibility/mcp/configuration), once Windsurf | `~/.config/devin/mcp_config.json`, on Windows `%APPDATA%\devin\mcp_config.json` |
| `zed` | [Zed](https://zed.dev/docs/ai/mcp) | `~/.config/zed/settings.json`, on Windows `%APPDATA%\Zed\settings.json` |
| `opencode` | [OpenCode 2](https://opencode.ai/docs/mcp-servers/) | `~/.config/opencode/opencode.json` |
| `kiro` | [Kiro](https://kiro.dev/docs/mcp/configuration/) | `~/.kiro/settings/mcp.json` |
| `junie` | [JetBrains Junie](https://junie.jetbrains.com/docs/junie-cli-mcp-configuration.html) | `~/.junie/mcp/mcp.json` |
| `trae` | [TRAE](https://docs.trae.ai/ide/add-mcp-servers) | **Raw Config (JSON)** in its MCP settings, or `.trae/mcp.json` in a project |
| `stdio` | Any other client that can start a local MCP server | Copy the command and its argument into the client's own format |

When a client's settings look different after an update, go by its own page, linked above. Avoid committing personal paths
to shared projects. Restart each agent and ask it to call `hive_status`. Compare the vault paths before sharing notes.
Clients that only connect to servers on the web need a different transport.

### Uninstall

In the window, open each connected agent and choose **Disconnect**. Close your agents, then run one of these in PowerShell:

```powershell
& "$HOME\.local\share\hive\bin\hive.exe" uninstall
# Or, including for older 2.14.0 installs
npx --yes https://github.com/4LPH7/Hive_Mind/releases/download/v3.2.0/hive-setup.tgz remove
```

`remove` and `uninstall` are aliases. The CLI runs without a prompt. It removes only the per-user
Hive executable and its matching Start menu shortcut. Windows may take a moment to release the executable.
Your downloaded installer, exported guide, notes, settings, index and ledger remain. An agent that still has Hive's entry
reports that it cannot start it.

### Upgrade

Since 3.2.0 Hive does this by itself. Once a day, when an agent or the window starts it, the installed program asks GitHub
for the latest release. It installs a new version in the background, checked against its published SHA-256. A new major version
can need a step from you, so Hive only recommends it: in the window, in `hive status` and through your agents. What it sends
is an ordinary request for a public page, which shows GitHub your IP address and nothing about you or your notes.

To update at once, choose **Install** in the window, or run:

```powershell
& "$HOME\.local\share\hive\bin\hive.exe" update          # --check only says whether there is a new version
```

Choose what Hive does by itself in the window under **Settings**, or in [your config file](#configure-the-vault):

| `update =` | By itself, Hive |
|---|---|
| `"auto"` | looks once a day and installs (default) |
| `"notify"` | looks once a day and only tells you |
| `"off"` or any other word | never goes online. `hive update` still works |

Hive uses the `curl.exe` that is part of Windows. Behind a proxy, set `HTTPS_PROXY`. To go back to an older version, set
`update` to `"notify"` or `"off"` first.

Coming from 3.1.2 or older, or without a connection, double-click the new download and choose **Install this version**.

Your vault and settings stay. Agents that are running keep the old version until you restart them. Then ask one to call `hive_status` and compare the version and the path of the
program. A client configured with an absolute path ignores changes to PATH.

## Linux and macOS

Hive is made for Windows, and there are no downloads for other systems. The code built and passed its
tests on Linux and macOS at 3.1.0, but CI no longer checks either one and nobody looks after them. [Build from source](#build-and-verify), then run
`./target/release/hive install --help` for the setup flags.

**Contributors are welcome.** Fixes, packaging and a release build for your system are all useful. Open an
[issue](https://github.com/4LPH7/Hive_Mind/issues) first and say which system you can test on.

## Verify a download

Since 3.0.0 GitHub builds every release from the tagged commit and signs which commit and workflow each file came from.
Check that with the [GitHub CLI](https://cli.github.com), signed in to any account:

```sh
gh attestation verify <file> --repo 4LPH7/Hive_Mind
```

It fails for a file that this repository's workflow did not build. It says where a file comes from, not that the code has
no bugs. The programs are not signed with a Microsoft certificate, so Windows may still warn you.

Each file also has a `.sha256` next to it in the release. That finds a damaged download, but not a swapped one: whoever
can replace the file can replace the checksum too. Before you rename the file, run this in PowerShell:

```powershell
$file = "hive-3.2.0-x86_64-pc-windows-msvc.exe"
$expected = ((Get-Content -LiteralPath "$file.sha256" -Raw) -split '\s+')[0]
if ((Get-FileHash -LiteralPath $file -Algorithm SHA256).Hash -ne $expected) {
    throw "Checksum mismatch. Do not run this download."
}
```

Files up to 2.15.1 have only the checksum.

## Requirements

- Rust 1.89 or newer and Cargo for source builds only.
- Git to clone the repository or use Git-based features.
- Python 3.10+ only if you use the compatibility launchers (`hive.py`, `ace.py`, `lint.py`) or the test-cache helper.
- Optional: [graphify](https://docs.graphify.com) for code-graph results.

## Build and verify

Run in a POSIX shell. On Windows, use the Cargo commands followed by the [PowerShell example](#windows-installation) with `$hive = "$PWD\target\release\hive.exe"`.

```sh
git clone https://github.com/4LPH7/Hive_Mind.git
cd Hive_Mind
cargo test
cargo build --release --locked
mkdir -p "$HOME/Documents/Vault/projects/demo"
note="$HOME/Documents/Vault/projects/demo/_memory.md"
if [ ! -e "$note" ]; then
  printf '%s\n' --- 'type: project-memory' 'project: demo' 'agent: user' 'status: active' \
    "updated: $(date +%F)" --- '# Demo' '' '## What it is' 'Demo uses SQLite for local storage.' > "$note"
fi
./target/release/hive status
./target/release/hive context demo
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

Create `~/.config/hive/config.toml` (including the parent folders) or edit the existing file.
On Windows use `%USERPROFILE%\.config\hive\config.toml`. Use forward slashes in quoted paths.
Set `vault` to the folder holding your notes and `projects` to the parent of your code repositories.
For example, if the repository is `C:/Code/demo`, use `projects = "C:/Code"`.
CLI flags take priority over environment variables, then the config file, then defaults.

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
([measurements](performance.md)):

- The index refreshes incrementally (mtime and size), and waits ten times the last vault walk before walking
  again, so a vault whose listing takes seconds does not slow every search. New notes can take up to that long
  to appear: 2 s in most vaults, and about 30 s on Windows with 20,000 notes, where a walk takes 3 s. The first index
  build is a one-time cost.
- An MCP server keeps the last parsed `graph.json` and reuses it until the file changes; graph freshness reads
  only the file's tail. A hub symbol (a logger or config wired to half the repo) expands through at most its
  500 strongest edges.
- Memory: a cached graph with 300,000 symbols takes about 750 MB per MCP server, and each client runs its own server.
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
| `HIVE_ALLOWED_REPOS` | More folders that contain repositories for `hive_graph`, separated by `:` (`;` on Windows). Same as `roots = ["..."]` in `roots.toml` |
| `HIVE_DB` | Disposable SQLite index path |
| `HIVE_LEDGER` | Session telemetry path |
| `HIVE_ARTIFACTS` | Large-result cache directory |
| `HIVE_ACE_STATE` | Stop-hook checkpoint state |
| `HIVE_ACE_DISABLE=1` | Disable the Claude/Codex stop checkpoint prompt |
| `HIVE_SNAPSHOT=1` | Stop hook commits only the vault files the session wrote (secret check first) |
| `HIVE_BIN` | Binary the Python launchers run |
| `HIVE_UPDATE` | `auto`, `notify` or `off`, as [`update`](#upgrade) in `config.toml` |

Without explicit paths, the vault defaults to `~/Documents/Vault`, projects to `~/Projects`, the index, hook state and artifact cache to `~/.cache/hive`, and the ledger to `~/.local/state/hive`. On Windows all of them are in `~\.local\state\hive`. `db = "..."` and `ledger = "..."` in `config.toml` override them. Keep them out of `%APPDATA%`/`%LOCALAPPDATA%`: the Claude desktop app redirects files it creates there to its private package store, which other clients cannot see.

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

Use the vault's `AGENTS.md` as the shared session protocol. `hive_context` reads project memory and matching notes. Over MCP hive changes no note. What agents propose lands in `inbox/` as `proposal-<date>-<title>.md`: move it into a project folder, or delete it. `hive status` says how many wait.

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

See the [agent profiles](#agent-profiles) for where to put each entry. For Claude Code, `claude mcp add --scope user hive -- <path> serve`
does the same.
On Unix replace the Windows example path with the full path from `realpath target/release/hive`
or your installed binary. Restart the client and confirm it can call `hive_status`.

If you added the demo note, ask the agent to call `hive_context` for project `demo` and tell you which database it uses. The
answer should be SQLite. If it finds other notes, compare the executable and vault that `hive_status` shows. For your own
project, use its folder name in lowercase, with hyphens for spaces. A second client on the same vault shares its notes.

### Troubleshooting

| Symptom | What to check |
|---|---|
| No window | Run the EXE with `ui --no-open` in PowerShell. It prints a link for any browser, which works once. `install` needs no window at all. |
| PowerShell cannot find the file | Run `Test-Path "$HOME\.local\share\hive\bin\hive.exe"`. Check the folder and enable file extensions in Explorer to catch `hive.exe.exe`. |
| Vault does not exist | Create the directory named in the error or correct the configured path. Check `HIVE_VAULT` for an override. |
| Search finds nothing | Save a Markdown file under the active vault, wait a few seconds and try `hive search SQLite demo` with the demo note. |
| Agent has no Hive tools | Check the absolute path and `serve` argument, then restart the client. Verify the CLI works separately. |
| No graph results | Graphs are optional. Markdown search works without graphify. |

## Optional session hooks

Copy the example for your client and replace `<absolute-path-to-hive>` with the path of the program:

- [Claude Code](../examples/claude-settings-hooks.json), into `~/.claude/settings.json`
- [Codex](../examples/codex-hooks.json), into `~/.codex/hooks.json`. Codex runs new or changed hooks only after you trust
  them on its `/hooks` screen

| Hook | What it does |
|---|---|
| SessionStart | Adds the lessons that fit the project |
| Stop | Notes which lessons the agent cited, and asks for an ACE checkpoint after 25 tool calls with an edit. `HIVE_ACE_DISABLE=1` turns off the question |
| PostToolUse, Codex only | Tells Stop which tools ran and which files a patch touched, since Codex advises against reading its transcript. It runs in the background and stores no commands and no contents |

Codex does not tell hooks about patches that fail, so it leaves no `HOT_FILE` traces.

The checkpoint runs the `hive-ace` skill, which proposes the [lessons](ace.md). Copy the folder
[`skills/hive-ace`](../skills/hive-ace) to `~/.claude/skills/` for Claude Code, and to `~/.agents/skills/` for Codex and
Antigravity.

## Maintenance

| When | Command |
|---|---|
| Run the test suite | `cargo test` |
| Run tests and record the outcome for the learning loop | `hive ledger score-run -- cargo test` (or `python scripts/testcache.py run -- cargo test`) |
| Check which binary, config and ledger a client uses | `hive --version`, then `hive status` |
| Check the vault | `hive lint` |
| Go through what agents proposed | `hive status` counts it. File or delete the notes in `inbox/` |
| Measure the learning loop on a ledger copy | `hive replay` with `HIVE_LEDGER` and `HIVE_VAULT` pointed at copies |
| Evaluate retrieval with your private question set | `hive eval [path/to/eval_golden.json]` |
| Rehearse a release | Start the `release` workflow by hand in GitHub Actions: it tests, builds and packs, and drafts nothing |
| Release | Set the version in `Cargo.toml` (then run `cargo check`, which updates `Cargo.lock`), `pyproject.toml` and the download links in the docs. A test names any you miss. Add new clients to the list in `docs/index.html` and give the changelog section its number. Once that is on `main`, push the tag `v<version>`. The `release` workflow makes a draft with all files. Read it, then publish it. Until then the new download links lead nowhere |
| Refresh a repository graph | `graphify update .` |

`hive bench` force-refreshes the configured index before measuring. It updates the local disposable index, so expect a refresh when you run it.
