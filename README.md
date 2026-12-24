<div align="center">

<img src="assets/readme/hero.svg" alt="Hive Mind: one shared, self-improving memory for every coding agent on your machine. Claude Code, Codex, Google Antigravity and Obsidian connect to the hive core over MCP." width="100%">

<br>

[![Rust](https://img.shields.io/badge/core-Rust-1C1C26?style=for-the-badge&logo=rust&logoColor=EDEDF2&labelColor=050507)](src/)
[![MCP](https://img.shields.io/badge/MCP-stdio-1C1C26?style=for-the-badge&labelColor=050507)](docs/commands.md)
[![Obsidian](https://img.shields.io/badge/memory-Obsidian%20vault-1C1C26?style=for-the-badge&logo=obsidian&logoColor=EDEDF2&labelColor=050507)](docs/vault-conventions.md)
[![Release](https://img.shields.io/github/v/release/4LPH7/Hive_Mind?style=for-the-badge&color=1C1C26&labelColor=050507)](https://github.com/4LPH7/Hive_Mind/releases)
[![License: BSL 1.1](https://img.shields.io/badge/license-BSL_1.1-8B5CF6?style=for-the-badge&labelColor=050507)](LICENSE)

[Website](https://4lph7.github.io/Hive_Mind/) · [Playground](https://4lph7.github.io/Hive_Mind/playground/) · [Download for Windows](https://github.com/4LPH7/Hive_Mind/releases/latest)

</div>

**Hive gives your coding agents a shared notebook on your computer.** One agent writes down a decision, a dead end or a
lesson in a plain Markdown file. The next one finds it, even if it is a different agent in a different session. All of it
stays in a folder of yours that you can open in Obsidian.

<img src="assets/readme/terminal.svg" alt="Codex records a DEAD_END trace; Claude's hive context for the same task shows it, plus a codex open thread and a playbook lesson" width="100%">

## Install

**Windows x64:** [download the EXE](https://github.com/4LPH7/Hive_Mind/releases/latest), double-click it and choose your
folders. You need no administrator rights. With Node.js, one line opens the same window:

```powershell
npx --yes https://github.com/4LPH7/Hive_Mind/releases/download/v3.2.0/hive-setup.tgz
```

**Linux and macOS:** no downloads, and I only work on Windows. Hive [builds from source](docs/setup.md#linux-and-macos) there,
and contributors who want to look after either one are welcome.

[Check a download](docs/setup.md#verify-a-download) · [All setup options](docs/setup.md) ·
[Upgrade](docs/setup.md#upgrade) · [Uninstall](docs/setup.md#uninstall)

## Connect an agent

<img src="assets/readme/window.jpg" alt="The Hive Mind window: Claude Code, Codex, Antigravity and Cursor are connected and share this memory" width="100%">

The Hive Mind window lists the agents on your PC. **Connect** adds one entry to the settings of Claude Code, Codex,
Antigravity or Cursor. It shows the entry first, leaves the rest of the file alone and can take it back. By hand it is as
short: for <img src="assets/readme/logos/claude.svg" height="14" alt=""> **Claude Code** one command:

```powershell
claude mcp add --scope user hive -- "$HOME/.local/share/hive/bin/hive.exe" serve
```

<img src="assets/readme/logos/codex.svg" height="14" alt=""> **Codex**, <img src="assets/readme/logos/antigravity.svg" height="14" alt=""> **Antigravity**, Cursor, TRAE, VS Code and others need
[one entry in their settings](docs/setup.md#agent-profiles). Then restart the agent and ask it to call `hive_status`.

## Use it

Each project gets a note, `projects/<project>/_memory.md` in your vault: what it is, where it stands, what is open. You or
an agent write it, and the [vault manual](examples/vault/AGENTS.md) tells agents how. Agents get seven tools. None of them
can change or delete a file of yours:

| Tool | What an agent gets |
|---|---|
| `hive_context` | Call it first: the project's memory, decisions, lessons and warnings that fit the task, within a token budget |
| `hive_search` | The notes that match a question |
| `hive_note` | One note in full |
| `hive_propose` | A place for what it found out: a new note in `inbox/`, marked as unreviewed until you file it |
| `hive_graph` | Where code lives, what depends on it and what a change affects, from a [graphify](https://docs.graphify.com) graph |
| `hive_status` | Which version, vault and index it is connected to |
| `hive_lint` | What is wrong in the notes: dead links, stale memory, edited records, secrets |

The same works in a terminal, along with commands that record lessons, warnings and handoffs:
[all tools and commands](docs/commands.md).

## How it learns

<img src="assets/readme/loop.svg" alt="The learning loop: session, trace, codex, quorum, canonical; hive_context puts proven lessons first and labels the rest" width="100%">

1. While agents work, they leave **traces**: a dead end, a fix, a file that keeps failing. Traces fade within days.
2. After a bigger task, an agent proposes **lessons**. Each one has to name the commit it comes from.
3. A lesson is marked `UNVERIFIED` until at least 2 sessions back it. After that it comes first for every agent.
4. A lesson that 10 sessions saw and none confirmed drops back, and `hive quarantine` hides what a bad session wrote.

[How lessons work](docs/ace.md) · [Turn it on](docs/setup.md#optional-session-hooks) ·
[Play with the rules](https://4lph7.github.io/Hive_Mind/playground/)

## Safety

Hive makes no model requests, and its window talks to it on your PC only. It goes online for one thing: once a day the
installed program asks GitHub for a [new version](docs/setup.md#upgrade). It sends nothing about you or your notes, and you
can turn it off.
Notes reach agents quoted and marked as untrusted text, and what Hive cannot read never counts as trusted. [Every rule has a test](SECURITY.md#safety-model).

It is a local tool for agents you already trust. It cannot stop a program that runs with your rights, or a model that
follows a planted instruction anyway, and it does not recognise every secret. [Read the limits](SECURITY.md#known-limits).

## Documentation

| Guide | Covers |
|---|---|
| [Setup](docs/setup.md) | Install, connect, configure, troubleshoot |
| [Tools and commands](docs/commands.md) | Every tool and command with its options |
| [Vault conventions](docs/vault-conventions.md) | Folders and headers that agents follow |
| [Lessons](docs/ace.md) | How lessons are proposed, proven and retired |
| [Lint](docs/lint.md) | Every check and how to fix it |
| [Speed and search quality](docs/performance.md) | Measurements on 20,000 notes, and 50 public questions |
| [Architecture](docs/architecture.md) and [decisions](docs/decisions.md) | How it is built, and why |
| [Security](SECURITY.md) | Report a problem, the safety model and its limits |
| [Changelog](CHANGELOG.md) and [plans](docs/improvements.md) | What changed, and what may come |

<div align="center">
<br>

<sub>Hive Mind is an independent source-available project, not affiliated with, sponsored by, or endorsed by Anthropic, OpenAI, Google, Obsidian (Dynalist Inc.), LF Projects (Model Context Protocol), the Rust Foundation, or SQLite. Product names and logos are trademarks of their respective owners and identify compatibility only.</sub>

<sub>Shared memory for AI-assisted development. Business Source License 1.1; each version converts to GPL-2.0-or-later four years after its first public release. See <a href="LICENSE">LICENSE</a>.</sub>

</div>
