<div align="center">

<img src="assets/readme/hero.svg" alt="Hive Mind: one shared, self-improving memory for every coding agent on your machine. Claude Code, Codex, Google Antigravity and Obsidian connect to the hive core over MCP." width="100%">

<br>

[![Rust](https://img.shields.io/badge/core-Rust-1C1C26?style=for-the-badge&logo=rust&logoColor=EDEDF2&labelColor=050507)](src/)
[![MCP](https://img.shields.io/badge/MCP-stdio-1C1C26?style=for-the-badge&labelColor=050507)](#mcp-tools)
[![Obsidian](https://img.shields.io/badge/memory-Obsidian%20vault-1C1C26?style=for-the-badge&logo=obsidian&logoColor=EDEDF2&labelColor=050507)](docs/vault-conventions.md)
[![Release](https://img.shields.io/github/v/release/4LPH7/Hive_Mind?style=for-the-badge&color=1C1C26&labelColor=050507)](https://github.com/4LPH7/Hive_Mind/releases)
[![License: BSL 1.1](https://img.shields.io/badge/license-BSL_1.1-8B5CF6?style=for-the-badge&labelColor=050507)](LICENSE)

**[Quick start](#quick-start)** &nbsp;/&nbsp;
**[How it works](#how-it-works)** &nbsp;/&nbsp;
**[MCP tools](#mcp-tools)** &nbsp;/&nbsp;
**[CLI](#command-line)** &nbsp;/&nbsp;
**[Safety](#safety-model)** &nbsp;/&nbsp;
**[Docs](#documentation)**

</div>

<img src="assets/readme/works.svg" alt="Works with Claude Code, Codex, Antigravity, Obsidian, MCP, Rust, Python and SQLite FTS5" width="100%">

## Overview

**Hive gives coding agents a shared notebook on your computer.** Save a decision in a Markdown file
and ask another agent to find it later. You supply your own notes. The download contains no personal vault.

## Quick start

### 1. Install on Windows x64

**[Download the latest Windows EXE](https://github.com/4LPH7/Hive_Mind/releases/latest)** and double-click it.
Choose the file ending in `.exe`. The wizard uses Windows PowerShell and WPF, included on standard Windows desktops.
No administrator access, Git, Python or Rust required.

1. Choose your install folder, Markdown vault and parent folder for code projects.
2. Select any connection guides you want. A demo note and Start menu shortcut are optional.
3. Click **Install and check**. Copy the settings for each agent you use.

**One-line setup** with Node.js and npm on Windows x64 opens the same wizard:

```powershell
npx --yes https://github.com/4LPH7/Hive_Mind/releases/download/v2.15.1/hive-setup.tgz
```

For a **guided terminal setup**, append `--cli` to the command above (Node.js 18+). It asks for folders, client guides and confirmation.

**[Build a custom command on GitHub Pages](https://4lph7.github.io/Hive_Mind/#configure)** or run this PowerShell example without opening the wizard:

```powershell
npx --yes https://github.com/4LPH7/Hive_Mind/releases/download/v2.15.1/hive-setup.tgz install --install-dir "D:\Tools\Hive" --vault "D:\Notes" --projects "D:\Code" --agents cursor,trae,codex
```

No demo content is added unless you choose it. The CLI accepts `--demo` separately.
The installer installs Hive only. Selected profiles are saved to `hive-connections.txt` beside Hive for you to review.
Your agents, their config files and PATH stay untouched.

[Linux and macOS](docs/setup.md#linux-and-macos) · [Check a download](docs/setup.md#verify-a-download) ·
[Custom folders, troubleshooting, upgrades](docs/setup.md)

**[Uninstall](docs/setup.md#uninstall)** from the wizard or close your agents and run:

```powershell
npx --yes https://github.com/4LPH7/Hive_Mind/releases/download/v2.15.1/hive-setup.tgz uninstall
```

`remove` works too. Your vault and settings stay in place. Remove the Hive entry in each client.

### 2. Connect one agent

Merge the settings into the indicated file, keeping existing entries. Restart your agent.
The examples use Alex and the default install folder. Use your installed path.
For Cursor, merge the generated JSON in `~/.cursor/mcp.json`. For TRAE use its MCP settings to add
a local server with your Hive executable and the argument `serve`. See [all profiles](docs/setup.md#agent-profiles).

<details>
<summary><img src="assets/readme/logos/claude.svg" height="16" alt=""> <b>Claude Code</b></summary>

```powershell
claude mcp add hive -- "$HOME/.local/share/hive/bin/hive.exe" serve
```

Hooks for traces and ACE checkpoints: [`examples/claude-settings-hooks.json`](examples/claude-settings-hooks.json).

</details>

<details>
<summary><img src="assets/readme/logos/codex.svg" height="16" alt=""> <b>Codex</b> (<code>~/.codex/config.toml</code>)</summary>

```toml
[mcp_servers.hive]
command = "C:/Users/Alex/.local/share/hive/bin/hive.exe"
args = ["serve"]
```

See [`examples/codex-config.toml`](examples/codex-config.toml) and [`examples/codex-hooks.json`](examples/codex-hooks.json).

</details>

<details>
<summary><img src="assets/readme/logos/antigravity.svg" height="16" alt=""> <b>Antigravity</b> (<code>~/.gemini/antigravity/mcp_config.json</code>)</summary>

```json
{
  "mcpServers": {
    "hive": { "command": "C:/Users/Alex/.local/share/hive/bin/hive.exe", "args": ["serve"] }
  }
}
```

See [`examples/antigravity-mcp_config.json`](examples/antigravity-mcp_config.json).

</details>

<details>
<summary><b>Configuration</b> (CLI flag, then environment, then config file, then defaults)</summary>

1. **CLI flags:** `--vault`, `--projects`, `--db`, `--config`
2. **Environment:** `HIVE_VAULT`, `HIVE_PROJECTS`, `HIVE_DB`, `HIVE_LEDGER`, `HIVE_ARTIFACTS`, `HIVE_BIN`
3. **`config.toml`** in `~/.config/hive/` (first), then `$XDG_CONFIG_HOME/hive/`, then legacy `%APPDATA%\hive\`;
   `hive status` prints which file it used

   ```toml
   vault = "/path/to/Obsidian/Vault"
   projects = "/path/to/Projects"
   # optional: db = "...", ledger = "..." (index and session ledger)
   ```

4. **Defaults:** vault `~/Documents/Vault`, projects `~/Projects`; index in `~/.cache/hive/` and ledger in
   `~/.local/state/hive/`, or both in `~\.local\state\hive\` on Windows. hive stops with an error when the vault
   folder does not exist.

</details>

### 3. Check the connection

Ask your agent to **call `hive_status`, then, if you added the example, call `hive_context` for project `demo` and tell me
which database it uses**. If you opted into the demo, the answer should be SQLite. Check the reported executable and vault
if it finds different notes.

For your own project, replace `demo` with its folder name in lowercase, using hyphens for spaces.
Edit `_memory.md` to record decisions and next steps. Connect a second client to the same vault
to share them. Hive's MCP tools read notes. Saving new notes requires you or an agent with file access.

[Setup, upgrades and troubleshooting](docs/setup.md) · [Build from source](docs/setup.md#build-and-verify)

## How Hive shares memory

Agents write plain Markdown notes into an Obsidian vault. Hive indexes them, ranks them and packs what
matters into a fixed token budget, then serves that pack to <img src="assets/readme/logos/claude.svg" height="14" alt=""> **Claude Code**,
<img src="assets/readme/logos/codex.svg" height="14" alt=""> **Codex** and <img src="assets/readme/logos/antigravity.svg" height="14" alt=""> **Antigravity**
over MCP on stdio. Vault access through MCP is read-only.

It also learns. Each session leaves signals that decay, lessons that stay marked `UNVERIFIED` until a quorum of
sessions backs them, and session records with a checksum, so an edit shows.

<img src="assets/readme/stats.svg" alt="Native Rust engine, six MCP tools over stdio, Markdown as the source of truth, no model API calls from the core" width="100%">

> [!NOTE]
> **Notes are the single source of truth.** Every index is disposable: delete `hive.sqlite` and Hive
> rebuilds it. A corrupt index is moved aside (`hive.sqlite.corrupt-<time>`) and rebuilt on the next open.

## In action

One agent hits a dead end. The next agent, a different model in a different session, sees the warning
before it repeats the mistake:

<img src="assets/readme/terminal.svg" alt="Codex records a DEAD_END trace; Claude's hive context for the same task shows it, plus a codex open thread and a playbook lesson" width="100%">

## How it works

<img src="assets/readme/loop.svg" alt="The learning loop: session, trace, codex, quorum, canonical; hive_context puts proven lessons first and labels the rest" width="100%">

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
| **Untangle** (`$untangle`) | Run Caldo's behavior-preserving refactor, explain the result with Understand Anything, then index and verify symbols with CodeGraph. Use `$untangle --audit` to keep source unchanged. Copy [the skill](skills/untangle) into your agent's skills directory and follow [setup](skills/untangle/references/setup.md). | `skills/untangle` |
| **Polish** (`/polish`) | One combined UI skill (route by scope and mode, plan tokens from the subject, build still, gate, render and critique at 1440/768/390) plus `slopcheck.py`, 19 deterministic checks for generated-UI tells and floor violations, stdlib only | `skills/polish` |
| **Ratchet rules** | Canonical lessons that ban a token can be drafted into lint rules; a human accepts each one | `src/ratchet.rs` |

<details>
<summary><b>Why traces decay instead of piling up</b></summary>
<br>

<img src="assets/readme/decay.svg" alt="Trace strength curves: HOT_FILE half-life 12 h, DEAD_END 24 h, RECENT_FIX 48 h; hidden below 0.15" width="100%">

A warning that was true yesterday may be wrong next week. Traces live in the disposable index, never in
the vault; the ledger keeps the ones left with `hive trace add`, so a new index gets them back. They weaken as `w0 * 2^(-age / half-life)` (half-lives: `HOT_FILE` 12 h, `DEAD_END` 24 h,
`RECENT_FIX` 48 h), drop out of active results below `0.15`, and expire after 7 days. For a fix or dead end,
Hive matches the project, kind, target and summary after normalizing whitespace. Opposite findings on
the same file stay separate. Each identified session counts once. Two eligible sessions can draft an
`inbox/` proposal for review. `HOT_FILE` groups activity by target and never proposes a lesson.

</details>

<details>
<summary><b>The quorum state machine</b></summary>
<br>

```mermaid
%%{init: {'theme': 'dark', 'themeVariables': {'primaryColor': '#0C0C12', 'primaryBorderColor': '#8B5CF6', 'primaryTextColor': '#EDEDF2', 'lineColor': '#6B6B7B'}}}%%
stateDiagram-v2
    direction LR
    [*] --> scout: ace apply ADD
    scout --> quorum: evidence from 2+ sessions
    quorum --> canonical: score >= 1.5 (or incumbent + 1.0 in a conflict)
    scout --> canonical: 2+ sessions and score >= 1.5
    canonical --> quorum: beaten by a challenger
    canonical --> retired: pruned
    quorum --> retired: pruned
    note right of canonical: shown first, others are marked UNVERIFIED
```

Evidence weights: `verify` 1.5, `test_pass` 1.0, `confirm` 1.0, `self_tag` 0.35. Each session counts
**once**, at its strongest evidence. Session and evidence fields in a CLI delta are dropped, so a delta cannot set
its own weight.

</details>

<details>
<summary><b>Full architecture</b></summary>
<br>

```mermaid
%%{init: {'theme': 'dark', 'themeVariables': {'primaryColor': '#0C0C12', 'primaryBorderColor': '#8B5CF6', 'primaryTextColor': '#EDEDF2', 'lineColor': '#6B6B7B', 'clusterBkg': '#050507', 'clusterBorder': '#1C1C26'}}}%%
flowchart LR
    subgraph Agents["Agents"]
        CC["Claude Code"]
        CX["Codex"]
        AG["Antigravity"]
    end

    subgraph Hive["hive (Rust engine)"]
        direction TB
        MCP["read-only stdio MCP<br/>context · search · graph<br/>status · lint · skill"]
        LOOP["learning loop<br/>traces · codices · quorum<br/>governance"]
        IDX[("hive.sqlite<br/>FTS5 + traces<br/>disposable, self-healing")]
    end

    subgraph Truth["Single source of truth"]
        V[("Obsidian vault<br/>Markdown + playbooks")]
        GJ[("graphify-out/graph.json")]
        LD[("ledger.jsonl")]
    end

    Agents -- "MCP stdio" --> MCP
    Agents -- "notes, codices" --> V
    Agents -- "hooks, telemetry" --> LD
    V --> IDX --> MCP
    GJ --> MCP
    LD --> LOOP
    LOOP -- "lessons, codices, proposals" --> V
```

</details>

### Playground

[`docs/playground/index.html`](docs/playground/index.html) runs the real decay and quorum rules in one
static, offline page: drag a trace through time, stack evidence from different sessions, and watch a
lesson climb from scout to canonical or lose a conflict. Open it locally in any browser.


## MCP tools

Vault content is read-only through MCP, and large results may use the disposable artifact cache. `hive_skill`
over MCP only reads local skills and never starts a process. Searching the public registry is a command of its own
(`hive skill <task> --scope all`), and Hive never installs a skill.

| Tool | Returns |
|---|---|
| `hive_context(project, task?, rewrites?, budget=1500, handoff?)` | **Call first.** Project memory, ADRs, lessons, live traces, sealed session notes and ranked symbols. Hive quotes vault content as untrusted text. Up to three keyword `rewrites` help match lessons, traces and session records and feed the same note search as `hive_search`. `handoff` selects one bounded, untrusted handoff envelope |
| `hive_search(query, project?, scope?, rewrites?, limit=8, detail?)` | BM25 over every note (long notes per section), project-isolated by default; quarantined items never appear. `rewrites`: up to 3 keyword rewordings of a plain-language question, fused with the query by reciprocal rank. `detailed` rows are quoted as untrusted text |
| `hive_graph(repo, query?, mode?, limit=15, detail?)` | Code graph with `file:line`, edges, related notes and staleness. `mode="neighbourhood"` (default) ranks symbols for `query`; `mode="architecture"` lists hotspots (most callers), entry points, leaves, dependency cycles and communities (`query`: optional path prefixes to scope the lists) and warns when generated or runtime folders leaked into the graph; `mode="impact"` maps the working tree's changes against a git ref (`query`, default `HEAD`), untracked files included, to the symbols they touch (end lines read from the ref's source; innermost symbol; edits between symbols reported as module-level), their dependants (2 hops) and the tests that reach them. CLI: `hive graph <repo> [query] --mode neighbourhood\|architecture\|impact` |
| `hive_skill(task)` | Best-matching local skill instructions |
| `hive_status()` | Running server version, executable path, vault, indexed note count and database path. Compare clients here after changing `HIVE_BIN` |
| `hive_lint(detail?)` | Vault health: frontmatter, links, caps, stale memory, tampered codices |

`hive_search`, `hive_graph` and `hive_lint` accept `detail="detailed"` for full output. Results above
about 2,000 estimated tokens are scrubbed and offloaded to a cache outside the vault and project
repositories, except `hive_context` and errors. Set `HIVE_ARTIFACTS` to choose its directory.

## Command line

<details>
<summary><b>Every subcommand</b></summary>

| Command | Purpose |
|---|---|
| `hive setup` | Windows setup wizard (also opens on double-click) |
| `hive install --demo` | Install for this user and check a sample note |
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
| `hive ace hook-start` / `ace hook-stop` | SessionStart and Stop hooks (hook JSON on stdin) |
| `hive quarantine --session <id> \| --agent <a> [--since] [--reason]` / `--list` / `--release <rule>` | Hide a bad actor's notes, traces and unproven lessons and ignore its votes; release brings all of it back |
| `hive audit <bullet-id \| trace:<n> \| codex-stem>` | Provenance chain: who wrote it, which sessions backed it, integrity |
| `hive ledger [score] [--tail <n>] [--coverage]` | Session telemetry and objective outcome scoring |
| `hive ledger score-run -- <test command>` | Run a test command and record its real exit code as the session's outcome (what `scripts/testcache.py` calls) |
| `hive replay [--days <n>]` | Replay a ledger and vault copy through lesson selection, credit and staleness |
| `hive mine [--dry-run] [--min-count <n>]` | Cluster zero-hit queries into gap proposals |
| `hive skill <task> [--scope <scope>] [--auto-install <bool>]` | Print the best installed skill for a task. A skill with hidden characters is refused; one with a risky command or an injection phrase starts with a warning. `--scope all` also sends the task to the public registry and lists its candidates, never installed (`--auto-install true` is refused: the pinned `skills@1.10.1` ignores `--dest`, so hive cannot audit first) |
| `hive eval [golden-file]` / `hive bench` | Evaluate retrieval on a supplied question set; benchmark indexing, search and graph operations |
| `hive ratchet [scope]` / `ratchet accept <id>` / `ratchet list` / `ratchet release [scope]` | Draft, ship, list and retire lint rules from canonical lessons |
| `hive verify <scope> <bullet-id> <artifact-file>` | Record a cross-agent verification of a lesson, backed by an artifact |
| `hive pre-commit` | Lint, plus `cargo test` in a Rust project, as one cross-platform gate |

</details>

## Safety model

| Threat | Defence |
|---|---|
| A poisoned note steers an agent | Vault text is framed as an untrusted, quoted note with its path, agent, source and age. A short search row shows only the title, up to 80 characters, and the server tells the client that titles are untrusted too |
| One agent takes its own word for proof | Quorum counts distinct, non-anonymous sessions; a delta is one vote per lesson; evidence fields in CLI deltas are stripped. This guards against accidents: an agent with a shell can still make up sessions |
| A bad session spreads | `hive quarantine` hides its traces, notes and unproven lessons and ignores its votes, reversibly |
| A damaged or lost file adds trust | Lesson states, quarantine and ratchet rules that cannot be read are an error, and a lesson without a record is `UNVERIFIED` |
| Someone rewrites history | An edited codex no longer matches its checksum: lint reports an `ERROR`, `hive audit` shows it, and agents stop getting it. This finds edits, not forgeries: the checksum has no secret key, so anyone can make a new one |
| Hive routes private data to a model | Hive has no network code and makes no model requests. Only `hive skill <task> --scope all` sends something, the task, to the public skills registry through `npx`. Suspected secrets are removed from logged queries and large cached results |
| A malicious skill | One with hidden characters is refused; risky commands and injection phrases get a warning |
| Path traversal or query injection | Project slugs and repo names are validated and confined to configured roots; search terms are quoted before they reach FTS5 |
| Network exposure | MCP uses stdio with no listening port, and its tools only read your notes and repositories |
| Silent amnesia | A missing vault or unreadable config stops hive with an error; hooks tell the agent memory is off |
| A forged lesson source | A new lesson must cite a commit that exists in the vault or the project repo |
| A secret auto-committed | `hive snapshot` refuses, before staging, a file with a suspected secret and a note that is not UTF-8 |

[`SECURITY.md`](SECURITY.md) names the tests behind every row and says how to report a problem.

### What this does not protect against

Hive is a local tool for agents you already trust with your files. It catches mistakes, stale notes and planted text. It
cannot stop a program or a person working against you with your own rights.

- **Anything that can run commands as you.** It can edit notes, votes and the ledger directly, invent sessions, and make a
  new checksum for an edited codex. Keep the vault in git, so that you can see and undo such changes.
- **Planted instructions a model follows anyway.** Quotes and labels tell a model what a text is. They cannot make it obey.
- **Secrets in your notes.** Hive knows the common key formats. A key it does not recognise is treated like any other text.
- **Where your agent sends things.** What Hive returns goes to your agent, and from there to the provider of its model.
- **Other people with access to the files.** There are no accounts. Whoever can read the vault sees all of it, and whoever
  can write to it can change what your agents believe.

## Performance

Built for big, messy projects. Measured in December 2026 on a Linux cloud machine with 4 CPUs: 20,000 made-up notes and a
code graph with 300,000 symbols and 1 million links, through one MCP server, with a pause before each call as in real use.

| Call | Time |
|---|---|
| First search, builds the index | 3 s (one-time) |
| `hive_search` | 0.1 s |
| `hive_context` with a task | 0.1 s |
| First `hive_graph`, reads the 142 MB graph | 5 s |
| `hive_graph` | 0.04 s |
| `hive_graph`, a symbol with 10,000 links | 0.2 s |

Repeat it on your machine with [`tools/bench_scale.py`](tools/bench_scale.py). Expect more on Windows, which takes about
3 s just to list that many files. On typical graphs (1-4k nodes) a graph load takes tens of milliseconds. These are
reference measurements, not guarantees; see [Setup](docs/setup.md#large-and-messy-projects) for the limits.

### Search quality

The tests ask [50 questions](tests/fixtures/eval_fixture.json) about [48 made-up notes](tests/fixtures/eval_vault). A
right note is among the first 5 results for 47 of them, and for 49 when the agent adds rewordings, as `hive_search` tells
it to. These are the results of the first run: the questions were written before it, and the misses stay in. The weak spot
is a question that uses none of the note's words. The set guards against getting worse. It does not compare Hive with
other tools.

```sh
hive --vault tests/fixtures/eval_vault --db target/eval.sqlite eval tests/fixtures/eval_fixture.json --multi
```

## Roadmap

- [x] Native Rust core (Python files are launchers only), stdio MCP with read-only vault access
- [x] ACE playbooks, outcome scoring, gap mining
- [x] **v2.6:** stigmergic traces and immutable codices
- [x] **v2.7:** quorum promotion, conflict cross-inhibition, quarantine, audit, self-healing index
- [x] **v2.7.1:** role-aware handoffs, concise MCP responses and large-result artifact offload
- [x] **v2.8:** ratchet rules from canonical lessons, Rust-only engine, module cycles removed, OmniRoute curator removed, corrupt index deleted and rebuilt
- [x] **v2.9:** learning loop with cited credit, real test outcomes, exploration and staleness; commit-only lesson sources; bounded MCP arguments; registry search only from the command line; SHA-stamped builds
- [x] **v2.9.1-2.9.2:** state out of AppData, fail-closed vault, MCP version fixed, snapshot secret check; bundled SQLite security update
- [x] **v2.10:** big vaults and monorepo graphs (bulk index updates, walk throttle, graph cache, hub cap), multi-process SQLite locking, config lookup fixes
- [x] **v2.11:** section chunks for long notes, multi-query search with agent rewrites (Recall@5 1.00 on a private question set), no unfixable lint errors, every source file under 800 lines
- [ ] Learned retrieval weights from scored sessions

## Documentation

| Guide | Covers |
|---|---|
| [Architecture](docs/architecture.md) | Components, data flow, ranking maths |
| [Setup](docs/setup.md) | From an empty folder to three agents sharing one memory |
| [Vault conventions](docs/vault-conventions.md) | The folder and frontmatter contract agents follow |
| [ACE playbooks](docs/ace.md) | How Hive learns lessons from sessions |
| [Lint](docs/lint.md) | Every check, its severity and its fix |
| [Design decisions](docs/decisions.md) | What was built, what was rejected, and why |
| [Security](SECURITY.md) | How to report a problem, and the test behind every safety claim |
| [Changelog](CHANGELOG.md) | Release history |

<div align="center">
<br>

<sub>Hive Mind is an independent source-available project, not affiliated with, sponsored by, or endorsed by Anthropic, OpenAI, Google, Obsidian (Dynalist Inc.), LF Projects (Model Context Protocol), the Rust Foundation, or SQLite. Product names and logos are trademarks of their respective owners and identify compatibility only.</sub>

<sub>Shared memory for AI-assisted development. Business Source License 1.1; each version converts to GPL-2.0-or-later four years after its first public release. See <a href="LICENSE">LICENSE</a>.</sub>

</div>
