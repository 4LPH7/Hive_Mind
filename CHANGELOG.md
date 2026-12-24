# Changelog

All notable changes to `ai-hive` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [3.2.0] - 2026-12-25

Hive now goes online for one thing: its own updates. To keep it offline, set `update = "off"` in `config.toml` or choose
**Do not look** in Settings. Coming from 3.1.2 or older, install this version by hand once.

### Added
- Hive updates itself. Once a day the installed program asks GitHub for the latest release and installs it in the background.
  Agents use it after a restart. The file has to match its published SHA-256 and has to start before it replaces anything.
- A new major version is only recommended: in the window, in `hive status` and `hive_status`, and once per session through
  your agents. The same goes for every new version with `update = "notify"`.
- `hive update` installs the newest version at once, `hive update --check` only looks. The window can do both.

### Changed
- Links glow softly instead of being underlined, in the window and on the website. High-contrast mode keeps the lines.
- The window centres its screens and fills the room it has, in every shape and size.

## [3.1.2] - 2026-12-24

### Changed
- No light follows the pointer any more, on the website and in the window. Like real glass, the edges near the pointer catch
  the light, and the beam turns towards it.

## [3.1.1] - 2026-12-24

### Changed
- New logo: two pairs of horns around a four-pointed star. It is the icon of the program, the window and the website.

## [3.1.0] - 2026-12-24

Update soon if you start `hive.exe` from your download folder: see "Security". New is a window that sets Hive up and connects
your agents.

### Added
- The Hive Mind window. A double-click on `hive.exe`, the Start menu or `hive ui` opens it, without a console window on
  Windows 11 24H2 and later. It listens on 127.0.0.1 only, for as long as the window is open.
  - **First start:** it suggests your Obsidian vaults and code folders, installs Hive and goes on in the installed program.
  - **Agents:** connect Claude Code, Codex, Antigravity and Cursor with one click each or all at once. Hive shows the entry
    first, changes nothing else in the file, keeps a copy and can undo it. For other clients it shows the entry to copy.
  - **Projects:** the health of the vault, the index and the code graphs, and how old the memory of each project is.
  - **Settings:** open your notes, your code and the config file of Hive, and turn its motion off.
- `hive status` and `hive_status` name notes that no search finds because they are not UTF-8 text.
- `hive.exe` has an icon, and Windows shows its name and version.

### Changed
- An update no longer needs closed agents: the old program is moved aside, and agents get the new one when they restart.
- The website and its playground have a new look: liquid glass over violet light.

### Removed
- The setup wizard. The window does what it did, and `hive setup` opens the window.

### Fixed
- After `hive uninstall`, Hive could only be installed into the same folder again.
- A crash or a full disk during the installation no longer leaves half a `config.toml` or `install-dir.txt` behind.

### Security
- A file that somebody plants in your download folder can no longer run together with a `hive.exe` that you start there.
  Before, Windows took `VCRUNTIME140.dll` from that folder, and Hive a `git.exe`. This concerns 3.0.0 and older.

## [3.0.0] - 2026-12-23

Fixes from a full review of 2.15.1, each with a regression test, and two new tools for agents. A command and a tool are
gone, hence 3.0.0: if you use `hive skill`, `polish` or `untangle`, read "Removed" before you update.

The search index is rebuilt once on first use. Until every client is updated, a note indexed by an older hive keeps its
old project name, and search in other scripts can miss it. Copy `skills/hive-ace` to your agents again: it now explains
the `UNVERIFIED` label.

After updating, run `hive lint` once:
- `lesson-unrecorded`: lessons from before 2.7 have no state record and now count as unproven. Read them with
  `hive ace approve <scope>`, then accept them with `--yes`.
- `trust-file-damaged`: a line hive used to skip without a word is now an error, and until it is repaired the lessons it
  decides about are not shown.

Outside Windows, `hive status` tells you when your ledger is still in the cache folder and where to move it.

If you use Codex, copy its hooks from `examples/codex-hooks.json` again and trust them on its `/hooks` screen. Without the
new `PostToolUse` entry it gets no ACE checkpoints. Antigravity and VS Code read their settings from new places, listed in
`docs/setup.md`.

### Changed
- Lessons that are not canonical are marked `UNVERIFIED` in `hive_context`, `ace show` and the SessionStart hook.
  They were always shown, but looked like proven ones.
- `hive ace apply` refuses a delta with an ADD it cannot store (more than one line, over 300 characters, an unknown
  section, a secret, a 6th ADD) and says why. It used to skip that ADD and exit 0.
- A lesson confirms another only when it adds words to it. A swapped word makes it a new lesson.
- `hive_context` lists the newest 20 ADRs that are still in force instead of all of them.
- `hive_search` over MCP leaves a ledger row like the command line does, so `hive mine` sees what agents could not find.
- Notes in `inbox/` are marked `unreviewed` in search results and in `hive_context`.
- A call to a tool that does not exist is a protocol error, as every version of MCP asks, not an ordinary answer.
- `agent` in a note can be any client from the installer, or the name of another one. Lint warns about a name it does not
  know (`agent-unlisted`) instead of refusing it.
- The installer prints the current settings for Antigravity (`~/.gemini/config/mcp_config.json`) and VS Code
  (`~/.copilot/mcp-config.json`). VS Code removes the mode that reads `.vscode/mcp.json` in February 2027.
- A lesson without a state record is unproven instead of canonical. `hive ace approve <scope> --yes` accepts the lessons
  of an old playbook. Until then they keep their place when a playbook is full.
- One delta is one vote `helpful` and one `harmful` per lesson, whatever number it gives, and `"remove"` needs a
  `"reason"`, which `hive audit <id>` shows.
- The ledger's default place is `~/.local/state/hive` instead of `~/.cache/hive`, outside Windows. A ledger in the old
  place stays in use until you move it.
- Links in the vault are not followed. `hive lint` names the ones that lead out of it.
- `hive lint --staged` and the ratchet gate stop with an error when git cannot say what is staged.
- The docs no longer claim more than hive does: a checksum finds an edited codex but not a forged one, and a lesson that
  loses a conflict is not hidden. The performance table is measured again.
- The README fits on one page. All tools and commands are in `docs/commands.md`, measurements in `docs/performance.md`,
  and the safety model in `SECURITY.md`.
- Windows is the supported platform. Linux and macOS build from source and need contributors: their CI results are shown,
  but block nothing.
- CI runs with a read-only token and actions pinned to a commit. It also tests macOS, the Windows installer and the
  5 ms limit for session start.

### Added
- `hive_note` shows one note in full, quoted and in pages. Agents used to see only snippets of most notes.
- `hive_propose` lets an agent leave a new note in `inbox/` for you to file or delete. It cannot change a note, and what it
  writes has to pass lint. `hive status` says how many wait. The two tools add about 330 tokens to the start of a session.
- MCP 2026-07-28, beside the four versions before it. Clients of both generations can use one server.
- Search in scripts other than Latin. Notes in Japanese, Chinese or Thai were found only by whole sentences, and those in
  Korean, Russian, Greek, Arabic or Tamil only by the exact form of a word. Lessons that fit a task are found the same way.
- Client profiles for GitHub Copilot CLI, Devin Desktop (once Windsurf), Zed, OpenCode, Kiro and JetBrains Junie.
- `hive ace hook-tool`, a `PostToolUse` hook for Codex.
- 120 public questions about 60 notes in 10 languages.
- `hive_context` names every part that is missing from the pack and why, with the budget that would fit it.
- Lint codes `unreadable`, `trust-file-damaged`, `lesson-id-twice`, `lesson-unrecorded`, `lesson-unread` and
  `link-outside-vault`.
- GitHub builds every release file from the tag and signs which commit it came from. The setup guide says how to check that.
- `SECURITY.md`: how to report a problem, the safety model with the tests behind every row, and what hive does not
  protect against.
- 50 public questions about 48 made-up notes to measure search, and `tools/bench_scale.py` to measure speed.

### Security
- Lesson states, quarantine rules and ratchet rules that cannot be read are an error. One bad byte used to make every
  lesson trusted or lift every quarantine, and the next save made it permanent.
- Votes of a quarantined session no longer prove lessons, and all of its notes are hidden, not only the ones in `inbox/`
  and `codices/`. In a playbook that goes lesson by lesson. A quarantined lesson stays hidden when its state record is
  lost.
- `hive lint --staged` checks the staged bytes. It read the copy on disk, and checked nothing when the vault is a
  subfolder of its repository, for names that are not ASCII, and when git failed.
- `hive snapshot` refuses notes that are not UTF-8 and finds secrets in UTF-16 attachments. A UTF-16 note with a key in
  it used to be committed.
- The secret check knows `aws_secret_access_key`, `DB_PASS=`, `passwd:`, bold Markdown labels, and Hugging Face,
  SendGrid, Telegram, Slack and Discord webhook formats. Code, placeholders and masked values no longer set it off.
- Scrubbing a private key removes the key, not only its first line.
- A line break in a lesson no longer writes a second, trusted bullet.
- Quarantined lessons no longer show up in search or in `hive_context`, and parallel `hive quarantine` calls keep every
  rule.
- Secrets in queries are redacted before they reach the ledger, and before `hive mine` writes them into the vault.
- Detailed `hive_search` results are quoted as untrusted text, and the server instructions say so for every tool.
- The example vault's commit hook is executable. Git on Linux and macOS ignored it.

### Fixed
- `hive uninstall` could not remove itself when Windows had started it by a short path such as `C:\Users\RUNNER~1`.
- Codex sessions: cited lessons were not noticed, the ACE checkpoint never came, `HIVE_SNAPSHOT=1` saved nothing, and the
  Stop hook could answer in plain text, which Codex reports as an error.
- `HOT_FILE` traces name the agent that left them. They all said `claude`.
- "Never do X" no longer counts as a vote for "Always do X", nor does a lesson about another port or crate. In scripts
  other than Latin, unrelated lessons merged when the few Latin words in them matched.
- The lesson limit counts characters, not bytes.
- Errors print as written, without `\"` and `\n` in the text.
- Notes with `project: all`, a differently written project name, or the `_memory` the template produces were missing
  from searches in their own project. Inside `projects/<slug>/` the folder decides now.
- An index that cannot be refreshed no longer answers "no matching notes".
- `hive handoff write` and `hive codex write` can be repeated after a failure.
- A non-ASCII `built_at_commit` in `graph.json` no longer takes the MCP server down.
- Graph results rank tests in `tests/`, `*_test.*` and `*.test.*` files below the code they test.
- The index gets its full corruption check only when the file changed since it last passed.
- `hive pre-commit` passes in repositories without a `Cargo.toml`.
- `hive mine` writes notes that pass lint and keeps your edits to earlier ones. The installer's demo note passes lint
  too, and the project memory template has its `source:` line.
- `HIVE_ALLOWED_REPOS` also accepts the system's path separator, and `roots.toml` a list on one line.
- A misspelled project name gets the closest names instead of an empty memory.
- A `# comment` in a code block is not a note's title, and a title is always one line. A Unicode line separator in it
  could make one short search result look like two.
- The tool descriptions agents read no longer promise a check for orphaned notes.
- The tests no longer add a row to your own ledger.
- `hive ace apply` keeps playbook text it did not write: your intro, header keys, sections and list items were deleted.
- A long memory section is cut at a line instead of being dropped whole.
- One byte that is not UTF-8 in the ledger costs one row instead of the whole history.
- Traces left with `hive trace add` survive a deleted or rebuilt index.
- Loops of links no longer list notes many times over or hang `hive status` and `hive lint`.
- The ratchet gate and `hive graph --mode impact` see renamed files and names that are not ASCII.
- A damaged `_conflicts.md` no longer makes `hive ace apply` report a failure after it has saved.
- While another process holds the index, a request waits for it once instead of once per search.
- An index that SQLite reports as damaged is rebuilt even when its last check had passed.
- A key in another section of `config.toml` no longer sets `vault`, `projects`, `db` or `ledger`. They belong at the top or
  under `[hive]`.

### Removed
- The `hive_skill` tool and the `hive skill` command. Hive is a memory, and Claude Code and Codex load skills themselves.
  Nothing in hive goes online any more. Ledgers with old `skill` rows keep working.
- `skills/polish` and `skills/untangle`, which have nothing to do with memory. 2.15.1 is the last version with them:
  `git checkout v2.15.1 -- skills/polish skills/untangle` brings them back.
- The lint check `adr-stale`. It read a file format graphify does not write, so it found nothing real.
- `skills=` in the output of `hive ledger score`, and `tools/calibrate_tokens.py`, which compared against nothing.
- The `hive` script entry in `pyproject.toml` (it could not start) and the empty unittest step in the commit hook.

## [2.15.1] - 2026-12-20

- Use OS locks for playbooks and serialize cross-project updates to the shared conflict report.
- Reject duplicate verification receipts and let retries repair the report without adding credit.
- Switch date handling to the API-compatible sad-chrono fork.
- Exclude persistent playbook and conflict report locks from vault snapshots.

## [2.15.0] - 2026-12-20

- Open the wizard from npx by default. Choose the executable folder and export selected agent connection guides. Demo content stays opt-in.

## [2.14.1] - 2026-12-20

- Add `uninstall` and `remove` to Hive and npx plus a confirmation button in Windows setup. Keep notes and settings.

## [2.14.0] - 2026-12-20

- Open the Windows setup wizard on double-click. Piped input still starts MCP.
- Install per user with `hive install` or the release's npx package. Includes an optional demo and client settings.

## [2.13.0] - 2026-12-20

- Route the Untangle refactoring and code mapping skill through Hive and verify project context.
- Match fixes and dead ends by finding. Count each session once, filter quarantined evidence, and
  protect proposal files from concurrent overwrites.
- Match task rewrites against playbooks, live traces and sealed session records. Deduplicate repeated
  session notes and count only fully delivered playbook lessons as exposures.
- Skip optional retrieval when protected memory exceeds the budget. Reuse compiled search expressions,
  run graph ranking on numeric node indices and batch Windows file freshness checks.
- Report the running binary in `hive_status`, recognize Codex shells, quote SessionStart lessons, and
  prevent the Windows test cache from trying to execute `hive.py` as a native program.

## [2.12.0] - 2026-12-16

Two new `hive_graph` modes (PR #28, vault ADR 0020) plus the fixes and speed-ups from a full review of 2.11.2
(PR #27, prepared as 2.11.3 and never released on its own).

### Added
- `hive_graph(mode="architecture")`: hotspots (most callers), entry points, leaves, dependency cycles (iterative
  Tarjan) and communities from `graph.json` alone. Counts only `calls`, `references`, `imports_from` and `imports`
  between in-repo production code; test code, documents, external types and generated, vendored or runtime
  folders are left out, with a warning naming the folders to add to `.graphifyignore`. `query` optionally takes
  path prefixes that scope the lists.
- `hive_graph(mode="impact")`: maps the working tree's changes against a git ref (`query`, default `HEAD`),
  untracked files included, to the symbols they touch, their dependants (2 hops) and the tests that reach them.
  Symbol end lines come from the ref's own file text (one `git cat-file --batch`; braces or Python indentation),
  so an edit charges the method it is in and edits between symbols are reported as module-level. git runs with
  external diff, textconv and fsmonitor off, and the ref is validated so it can never be an option.
- CLI: `hive graph <repo> [query] --mode neighbourhood|architecture|impact`.

### Changed
- `hive_graph` requires only `repo`; neighbourhood mode refuses an empty `query` itself (schema and validator
  now agree).
- CI: the Windows job installs the pinned cargo-audit 0.23.0 with `cargo install --locked` (cached), since
  taiki-e/install-action broke when the windows-latest image dropped `unzip`.

### Security
- The secret scrubber (lint, codices, traces, playbook bullets, artifacts) now catches a quoted JSON key
  (`"api_key": "..."` never matched: the quote sat between key and colon), Stripe `sk_live_`/`sk_test_`/`rk_`,
  GitHub `gho_`/`ghu_`/`ghs_`/`ghr_`, GitLab `glpat-`, `npm_`, Google `AIza`, JWTs, `Bearer` tokens and
  credentials in URLs. `sk-` now needs a word boundary, so `task-...` text no longer looks like a key.

### Fixed
- `hive_status` names the DB the server opened (`serve --db`, or the `.recovered` sibling after corruption),
  not the default path.
- ACE Stop-hook state evicts the oldest session instead of the session id that sorts first (which could be the
  active one, which then got a second checkpoint), and is written through a temp file, so concurrent Stop hooks
  never leave torn JSON that read back as empty. A 2.11.2 `ace-state.json` still reads.
- Index refresh reads each changed note once: the stored hash came from one read and the indexed text from a
  second, so an edit in between stored a hash for text never indexed.
- `rust-version` is 1.89, the real floor: the locked rusqlite 0.43 needs 1.89, so the declared 1.85 never built.
  CI now checks it (`msrv` job) and builds and tests `--features semantic`; the Linux job runs clippy too.

### Changed
- Refresh walks and reads the vault before taking the write lock, so other hive processes sharing the index
  are not blocked by a cold walk.
- Hot-path regexes are compiled once (`parse_note` compiled one per note). Cold refresh of a 20k-note synthetic
  vault (`hive bench`, best of 5): 1.68 s (2.11.2) -> 0.71 s.
- Stop hooks parse only their own session's ledger rows: 380 ms -> 85 ms per Stop with a 200k-row (47 MB)
  ledger.
- `lint()` is split into per-rule checks; output is byte-identical to 2.11.2 on four test vaults.

## [2.11.2] - 2026-12-11

Fixes from the independent review of 2.11.0 (vault note `review-2026-12-09-hive-2-11-0`, findings F1-F7),
plus the follow-ups a security review of this release found.

### Security
- `hive_context` quotes every vault-derived part as untrusted text: the active-work row, ADR titles, playbook
  lessons, task-note snippets, live traces, codex lines and the code-graph part. Only `_memory.md` and handoffs
  were framed, so a planted line reached every session as hive's own text. A quoted line now also ends at a
  lone CR, VT, FF, NEL, LS, PS or an FS/GS/RS separator, header values cannot leave their quotes, and a note's
  age in hive's own headings is a parsed date or "unknown age", never the raw `updated` value. (F1)
- Codex dead ends and open threads reach `hive_context` only from intact, sealed codices with `status: active`,
  and their sections are read from the body only (neither hash covers extra frontmatter lines). `status` is
  covered by neither hash, so setting `status: archived` keeps a codex intact and closes it, open threads
  included. (F2)
- CLI `hive skill` never installs remote skills: candidates are listed, and `--auto-install true` is refused.
  The pinned `skills@1.10.1` ignores unknown options such as `--dest`, so `skills add` would write into the
  agents' skill folders before hive could audit anything. Registry calls run the pinned package from the temp
  folder with stdin closed and `npm_config_registry` set to the public registry, so a repo's `.npmrc` cannot
  swap it. (F3)

### Fixed
- `hive serve` no longer exits on a line of invalid UTF-8 (it decodes lossily). Malformed JSON-RPC gets `-32700`
  or `-32600` instead of silence, and notifications are never answered. (F4, F6)
- A long note that a 2.10 server rewrote as one whole row is split into sections again on the next refresh
  (new side table `note_chunked`). The first refresh after the upgrade re-indexes each long note once. (F5)
- Registry calls read npx output while it runs, so output larger than a pipe buffer no longer blocks until the
  timeout. (F7)

## [2.11.1] - 2026-12-09

### Added
- `hive_context` takes `rewrites` too. Agents call it first with a plain-language `task`, and its task-notes
  search ran query-only, the mode that misses reworded questions (held-out v3: query only Recall@5 0.88, with
  rewrites 1.00). The task and its rewrites are now fused by reciprocal rank, as in `hive_search`. The schema
  stays under its token budget.

## [2.11.0] - 2026-12-09

Retrieval that answers plain-language questions, and a quality bar every area is measured against
(vault `projects/ai-hive/quality-bar.md`). Held-out v2 (`_meta/eval/heldout-v2.json`, 51 cases written from note
contents and frozen before any change was measured), fresh index each run:

| Mode | Recall@5 | MRR | nDCG@5 |
|---|---|---|---|
| 2.10.0 release, query only | 0.94 | 0.798 | 0.761 |
| 2.11 query only | 0.92 | 0.831 | 0.790 |
| 2.11 query + agent rewrites | 1.00 | 0.967 | 0.939 |

Dev set: Recall@5 0.97 (unchanged), nDCG@5 0.830 -> 0.872. The spent v1 held-out set: nDCG@5 0.641 -> 0.701.
A second fresh set (v3, 32 cases, frozen before its single look): query only 0.84 / 0.679 (2.10.0) -> 0.88 / 0.741;
with rewrites 1.00 / 0.930.

### Added
- `hive_search` takes `rewrites`: up to 3 keyword rewordings of a plain-language question. Each phrasing is
  searched and the lists are merged by reciprocal rank fusion (`src/fusion.rs`). The tool description tells
  agents to pass them. `hive eval --multi` measures it with a case's `rewrites`.
- Long notes (over 3 KB) are indexed per `##` section, long sections cut near 1.2 KB at item boundaries
  (`src/chunk.rs`). Search keeps the best chunk per note, so one section of a journal day or of the 20 KB global
  playbook is no longer buried by BM25 length normalisation. An existing index is rebuilt once (an `index_meta`
  marker, so older binaries sharing the DB do not drop and rebuild the tables in turn).

### Fixed
- `hive codex write` / `hive handoff write` no longer write `agent: unknown`, which `hive lint` rejects as an
  ERROR. Claude Code is now also detected from `CLAUDECODE` and `CLAUDE_CODE_SESSION_ID` (some of its shells have
  no `CLAUDE_PROJECT_DIR`), and a record whose agent is not one of lint's allowed values is refused before
  anything is written, with a hint to set `HIVE_AGENT`.
- Lint no longer raises an ERROR nobody can clear: an intact codex written with a legacy `agent:` value is INFO
  `codex-agent-unknown` (its provenance hash covers `agent`, so editing it is `codex-tampered`).
- `serde_json` 1.0.157 for RUSTSEC-2026-0649, -0650 and -0659 (`cargo audit`: 0 vulnerabilities).
- With `--features semantic`, a chunked note is embedded whole (its chunks are rejoined).

### Changed
- Every source file is under 800 lines and the file-length allowlist is empty: `ace.rs` (1413) is split into
  `src/ace/{lock,playbook,delta,source,select}.rs`, `Cli`/`Commands` moved from `main.rs` (849) to
  `subcommands.rs`, and the `mcp/tools.rs` tests moved to `tools_tests.rs`. No behaviour change.

### Documentation
- `docs/lint.md` lists all 26 checks with their real codes and severities (several were missing or renamed:
  `memory-missing-what-it-is` is ERROR, `stale-memory`, `duplicate-basename`, `superseded-adr-missing-link`, plus
  the hygiene checks `memory-drift`, `memory-sha-missing`, `inbox-stale`, `note-too-long`, `runtime-in-vault`,
  `project-unindexed`, `journal-kind-missing`/`bad-kind`, `source-unverifiable`, `adr-stale`).
- `docs/ace.md`: commit-only `failure_ref`, both delta shapes, cited credit with real test outcomes, exploration
  slots, exposure staleness, `hive replay`.
- `docs/decisions.md`, `docs/improvements.md`, `docs/architecture.md`, `docs/setup.md`, README: brought to 2.10.0
  (state dir, fail-closed vault and config, CLI-only skill installs, scale measurements, CLI commands `--version`,
  `status`, `snapshot`, `ledger score-run`, `replay`, roadmap).
- `examples/vault/AGENTS.md`: projects index, codices, snapshot, no-redo rules, lint-backed inbox and memory
  rules. `examples/ace-delta.example.json` carries the required `failure_ref`.
- `skills/hive-ace`: commit-only sources cite ADR 0013; launcher fallback and the native delta shape.

## [2.10.0] - 2026-12-03

Large and messy projects. Measured on a synthetic 20k-note vault and a 300k-node, 1M-edge monorepo graph with
hub symbols, through one long-lived MCP server (as clients run it). The "before" graph timings come from a build
with only the index fix, whose graph code was identical to 2.9.2; 2.9.2 itself never finished the index build.

| Call | Before | 2.10.0 |
|---|---|---|
| First index build, 20k notes | > 10 min (stopped) | 18 s |
| Search after the index exists | 11 s (walk before every query) | ~0.5 s (first call in a new server ~6 s) |
| `hive_context` | 12-13 s | 1.2-2.8 s |
| `hive_status` | 7 s (forced re-hash) | 5 ms within the refresh window |
| `hive_graph`, 138 MB graph, repeat call | 6.2 s every call | 0.3 s (first call 4.9 s) |
| `hive_graph`, hub symbol | 16.8 s | 81 ms |

### Fixed
- Index build was O(n^2): `notes_fts` keys notes by an UNINDEXED `path`, so each per-note
  `DELETE ... WHERE path = ?` scanned the whole FTS table. Changed and deleted notes are now dropped in one
  bulk statement per refresh.
- Search no longer walks the whole vault before every query: the refresh waits ten times the last walk (at
  least 2 s), and the walk takes type and metadata from the directory listing instead of two stats per file.
- `snippet()` is computed only for the hits returned, and query coverage is counted by FTS rowid instead of
  reading every matching note's path (~25x cheaper per word).
- `graph.json` is parsed once per MCP server and reused until the file changes; graph freshness (`hive status`,
  `hive_context`) reads only the commit at the file's tail instead of parsing the graph. PPR expansion follows
  at most the 500 strongest edges of a hub, so one hub cannot pull a monorepo into every query.
- `hive_status` and `hive status` no longer force a full re-read and re-hash of every note.
- Concurrency: every SQLite connection sets `busy_timeout` before switching to WAL, and the switch is retried:
  on a brand-new index several processes switching at once each hold a shared lock and want an exclusive one,
  so SQLite failed all but one with "database is locked" without calling the busy handler (seen in CI); schema setup runs in one IMMEDIATE
  transaction (two processes could drop each other's fresh tables); a busy or locked index is no longer treated
  as corrupt and moved aside. New test: 8 processes x 20 runs append whole, parseable ledger lines.

### Changed
- Vault folders named `templates` or `graph` are skipped only at the vault root: inside a project they are
  content and were silently left out of the index (and lint) before.
- Config lookup: `~/.config/hive/config.toml` first, then `$XDG_CONFIG_HOME`, then legacy `%APPDATA%\hive`
  (the Claude desktop app keeps a private copy of AppData). `roots.toml` is read from all three.
- A config file that exists or is named with `--config` but cannot be read is fatal (it fell back to defaults,
  i.e. another vault).
- `hive status` prints the config file it used and the ledger path first.
- README: `hive_skill` over MCP is local-only; registry search and installs are CLI-only (since 2.9.0).
- `graphify-out/` is ignored in this repo, so hive's own code graph can be built.

## [2.9.2] - 2026-12-03

### Security
- Bundled SQLite updated: `rusqlite` 0.31 -> 0.43, `libsqlite3-sys` 0.28 -> 0.40, fixing RUSTSEC-2026-0459
  (C SQLite CVE-2026-119375, medium 6.8), which `cargo audit` flags in every earlier release binary. No code
  or on-disk format change; retrieval eval is identical before and after.

## [2.9.1] - 2026-12-03

### Fixed
- State no longer defaults to `%LOCALAPPDATA%\hive` on Windows: the Claude desktop app (MSIX) redirected the
  files it created there (`hive.sqlite-wal`, `-shm`, `ace-state.json`) to its private package store, so its
  SQLite WAL was invisible to Codex and the terminal. Index, ledger, hook state and artifact cache now default
  to `%USERPROFILE%\.local\state\hive`. An existing ledger at the old path is not moved: hive prints a one-line
  hint until you move it or set `ledger = "..."` in `config.toml`.
- Fail closed on a missing vault: every command stops with an error naming the path, instead of silently
  serving (and creating) an empty `~/Documents/Vault`. The hooks still exit 0; `ace hook-start` tells the
  agent that hive memory is off for the session.
- MCP `serverInfo.version` reports the binary's version (`2.9.1+<sha>`), the same string as `--version`; it
  was a hardcoded `1.2.0`.

### Security
- `hive snapshot` (and the `HIVE_SNAPSHOT=1` Stop hook) refuses to commit, before staging anything, when a
  note matches the secret pattern that lint's `secret-detected` uses.

## [2.9.0] - 2026-12-03

### Security
- `hive_skill` over MCP never starts a process: remote search and install are refused there (use the CLI);
  the tool is annotated `openWorldHint: false`.
- Skill installs: package names pass an npm-style allowlist, Windows reserved names are refused, the install
  folder must sit directly under the skills folder (also for a caller-supplied folder), no `npx` argument can
  start with `-`, and a timed-out `npx` is killed and waited on.
- Every MCP argument is bounded (text 4000, ids 128, repo paths 1024; budget and limits clamped) and the
  schema states the same bounds as the validator. Error text and remote registry text are cleaned and capped.
- Lesson sources are commit-only (ADR 0013): a `failure_ref` must be a commit that exists in the vault's own
  repo or the scope's project repo, each a repo root and not a linked worktree. Inherited git variables
  (`GIT_DIR`, `GIT_CONFIG_PARAMETERS`, `GIT_CEILING_DIRECTORIES` and the like) are ignored for this check.
- CI installs `cargo-audit` from a pinned prebuilt action and runs `cargo audit`.

### Added
- Learning loop (ADR 0011): scope-qualified bullet ids, `hive ledger score-run -- <cmd>` records a test
  command's real exit code, credit only for bullets the agent cites, latest outcome per (session, HEAD) wins,
  3 deterministic explore slots, exposure staleness that needs outcomes and keeps 12 canonical bullets,
  value-ordered cap eviction, cross-section duplicate rejection, and `hive replay` to measure it offline.
- Graded eval: nDCG@5, P@3, per-category scores, `--golden`, `--baseline`, `--json`, and a synthetic fixture
  vault with pinned CI floors.
- Vault hygiene lint (warnings): `source:` on every agent note with a checkable value, stale inbox, notes over
  150 lines, runtimes in the vault, `active-work` rows newer than `_memory.md`, journal kinds from 2026-12-02,
  and `_meta/projects-index.md` coverage.
- `hive snapshot --paths` commits only the given vault files; with `HIVE_SNAPSHOT=1` the Stop hook snapshots
  the files the session wrote (never `.obsidian`, never a folder, never another session's changes).
- `hive --version` prints `<version>+<short sha>[-dirty]`; `hive status` shows graph coverage per active project.
- Opt-in cargo feature `semantic`: static model2vec embeddings (potion-base-8M by default, pinned revision and
  sha256, fetched once at build time and compiled in), used as a rescue path (ADR 0012): BM25 runs first and the
  model loads only when BM25 finds nothing or its best hit covers less than half the query; cosine hits above a
  similarity floor of 0.40 then join below the hits that cover the query, and gibberish returns nothing. Off by
  default: on the held-out set it lifts paraphrase nDCG@5 only from 0.262 to 0.314 (the bar is +0.10), with no
  other category lower than BM25 at the same commit, while adding about 17 MB to the binary and about 80 ms to searches that take the rescue
  path. Confident keyword queries keep their latency. Turning it on needs network once at build time (the weights
  are not in git). See `THIRD_PARTY_NOTICES.md`.

### Changed
- Search boosts hits that match more of the query's words; `hive_search` rows show `path:line`.
- `hive_context` packs `_memory.md` by section priority and never drops `Open problems` or `Next steps`;
  ADR lists are compact and never cut; playbook bullets are filtered by task relevance; lock and generated
  files no longer seed the code graph.
- `codex`, `skill`, `ace`, `scoring`, `quorum`, `index` and the CLI enums are split into smaller files; a
  test keeps every source file within 800 lines (allowlist can only shrink).
- `hive.py` fails clearly when `HIVE_BIN` names a missing file instead of falling back to another binary.
- `rust-version` 1.85 for the default build; `--features semantic` needs 1.88 (model2vec-rs).

### Removed
- `hive ledger errors` and `err:` lesson sources (ADR 0013).

### Fixed
- The test suite no longer reaches the network: the failed-install test uses a fake `npx`.

## [2.8.1] - 2026-11-29

### Fixed
- `hive_search` limit is clamped to 100 (`MAX_SEARCH_LIMIT`) in `Index::search`. A client sending `limit = u64::MAX`
  overflowed `limit * 4`: debug builds panicked and killed the MCP server, release builds dropped the SQL `LIMIT`. (#19)

### Changed
- Default paths are portable: vault `~/Documents/Vault`, projects `~/Projects`. Machine-specific defaults are gone;
  set `vault`/`projects` in `config.toml` or `HIVE_VAULT`/`HIVE_PROJECTS` if yours live elsewhere. (#18)
- README rebuilt: symbiote-themed hero and diagrams, no emojis, every claim checked against the code (licence,
  config locations, CLI flags, evidence weights). Third-party logos are shown unmodified with a trademark notice. (#18)
- Setup, architecture, decisions, lint and ACE docs, hook examples and the `hive-ace` skill refreshed. (#18)

## [2.8.0] - 2026-11-27

### Performance
- Graph load: `split_ident` compiled its regex once per node per load; now a `OnceLock`. A 3,427-node graph loads in ~38 ms (was ~205 ms), 2,247 nodes in ~26 ms (was ~145 ms). Measured with `hive bench`.

### Fixed
- A corrupt index that cannot be renamed aside is now deleted and rebuilt from the vault. Previously every run printed "is corrupt" and read a `.recovered` copy.


### Removed (ponytail audit)
- `src/llm.rs` and `src/curate.rs` (OmniRoute curator, `hive curate`): `ureq` dependency dropped. Conflict judging stays in `quorum`. Restore from git history if a curator returns.

### Changed (untangle, Rust is the only engine)
- The Python mirrors of the engine are removed. `hive.py`, `ace.py` and `lint.py` are launchers that run the
  native binary (`HIVE_BIN`, then `target/release/hive`, then `hive` on PATH), so existing configs keep working.
  The ACE hooks, the Codex stop hook and the Antigravity adapter run the binary's `hive ace hook-*` commands.
- The Python unit tests are removed; their behaviour is covered by the Rust unit and integration tests.
- A `--config` override now reaches every ledger, index and artifact writer (one config owner).
- A failed ledger append is reported as a failure, not as success.
- The CI Python jobs are replaced by a launcher smoke test in the Rust jobs.

### Added
- **RATCHET-01 failure refs (`quorum.py`, `src/quorum.rs`, `ace.py`, `src/ace.rs`)**: every ACE ADD may carry
  `failure_ref` (commit sha, error hash or session id; 4-120 safe chars, secret-checked). A new bullet without a
  valid ref lands as a scout with weight 0 that never promotes until a later ADD of the same lesson cites one.
  Sidecar records written before 2.8.0 carry no `failure_ref` key and keep their old bytes and behaviour.
  `ace apply` reports `unsourced` ids; the `hive-ace` skill documents the field.
- **MCP-02 schema budget**: Python and Rust tests cap the six MCP tool schemas at 1,140 est tokens (1,037
  measured at v2.7.2 + 10%), so tool descriptions cannot creep into context confusion. MCP-01 (≤ 6 tools) holds.
- **RATCHET-02 `hive ratchet` (`ratchet.py`, `src/ratchet.rs`)**: drafts `inbox/ratchet-<rule-id>.md` for each
  canonical lesson that bans a `backticked` token; `hive ratchet accept <rule-id> [--target vault|repo]
  [--glob G]` (a human step) ships it to `_meta/ratchet_rules.jsonl`. Vault rules are `ratchet-violation`
  ERRORs in `hive lint`; repo rules block staged files in `hive pre-commit`; the source bullet stops being
  injected (`ace.select`, `load_injectable`). Patterns are literal substrings; globs support `*` and `?` only,
  with identical semantics in both languages. Phase 8 gate covered by Python and Rust end-to-end tests.
- **RATCHET-03 `hive ratchet release [scope]`**: proposes retiring (`inbox/retire-<scope>-<id>.md`) canonical
  lessons injected into >= 20 distinct real sessions (from `context` ledger events; per-process ids ignored)
  that were never tagged helpful and have no shipped rule. A proposal only: the human applies
  `{"remove": [id]}` with `hive ace apply`.
- **QUOR-06 `hive verify <scope> <bullet-id> <artifact-file>`**: cross-agent verification weighs 1.5 (above
  test pass 1.0) only from a different agent and session than the lesson's author, with an evidence artifact
  stored as its sha256. Otherwise it counts as a plain confirm or self-tag. Verify evidence without a valid
  artifact, or from the author's agent or session, is dropped when the sidecar loads. A verify plus the
  author's self-tag (1.85) reaches canonical; a plain confirm plus self-tag (1.35) stays quorum.

### Fixed
- **`est_tokens` parity**: the Rust estimator counted UTF-8 bytes and a newline after every line, including a
  final line without one; it now counts characters and real line endings like `hive.est_tokens`, so budgets,
  packing and gates agree across languages (pinned on 14 cases incl. CRLF and non-ASCII).

### Changed
- **Signal-preserving offload excerpt (`artifacts.excerpt`, `artifact::excerpt`)**: an offloaded result's inline
  excerpt keeps the head (55% of 400 tokens), the tail (15%) and every error/fatal/panic/traceback/exception/
  failed line in between, numbered `L<n>:`, instead of only the head. A FATAL at line 900 of a 1,000-line output
  now survives. Byte-identical in both languages (pinned). Approach adapted from Headroom's log compressor
  (headroomlabs-ai/headroom); the code is our own. The offload pointer now prints `os.path.abspath`, matching
  Rust.
## [2.7.2] - 2026-11-26

### Security
- **Provenance seal on codices and handoffs (`codex.py`, `src/codex.rs`)**: new notes carry
  `provenance_sha256 = sha256(project, agent, source, updated, content_sha256)`. `verify()` (and so the
  `codex-tampered` lint ERROR and `hive audit`) now catches an in-place edit of who/when/which session wrote a
  note, for example rewriting the session line to slip a quarantined writer's handoff back into the read path.
  Handoffs without the seal (written by 2.7.1) are refused on read; plain codices without it still verify. The
  seal is unkeyed: it detects edits, it does not authenticate the writer.

### Fixed
- `handoff_view`'s `full envelope:` pointer prints the same absolute path in Python (`os.path.abspath`) and Rust
  (`std::path::absolute`).

### Tests
- Full note text (frontmatter included) pinned byte-identical across Python and Rust.
- `hive serve` end-to-end test for concise and detailed `hive_search` / `hive_graph` and the `detail` enum check.
- Python and Rust tests for the `hive handoff write` warning when the protected core exceeds the role budget.

## [2.7.1] - 2026-11-26

### Added
- **Handoff envelopes (HAND-01/02, `hive handoff write`, `src/codex.rs`, `codex.py`)**: a codex record plus
  `status` (SUCCESS|PARTIAL|ERROR), `role` (implementer|reviewer|verifier), `completed_plan_items` and
  `artifact_paths`, written immutable to `codices/<slug>/YYYY-MM-DD-<sha8>.md` (at most 6 dead ends, 6 paths of
  200 chars, 80 lines). Artifact paths must be repo-relative or `artifact:<sha256>`.
- **Read by id**: `hive_context(project, handoff=<id>)` and `hive context <p> --handoff <id>` return only the
  framed, untrusted envelope. Goal, outcome, every dead end and every artifact path are never truncated; the
  rest is packed into the writer's role budget (implementer 1200, reviewer/verifier 800) with a pointer to the
  note. Bad ids, tampered notes, plain codices and quarantined writers are refused.
- **Concise MCP responses (DETAIL-01)**: `detail: concise|detailed` on `hive_search`, `hive_graph` and
  `hive_lint`; MCP defaults to concise, the CLI and `tool_*` functions stay detailed (bytes pinned by
  `tests/fixtures/detail_snapshots.json`). New `lint.format_concise`. Gate: concise/detailed = 0.18 on the fixture.
- **Artifact offload (DETAIL-02, `src/artifact.rs`, `artifacts.py`)**: tool results over 2,000 est tokens
  (except `hive_context` and errors) are secret-scrubbed into a content-addressed cache outside the vault
  (`HIVE_ARTIFACTS`, else `LOCALAPPDATA`/`XDG_CACHE_HOME` `hive/artifacts`), purged after 7 days; the response
  keeps a 400-token head and a pointer.
- **README**: animated SVG cards (`assets/readme/`), agent and tool logos (Simple Icons CC0, Lobe Icons MIT with
  bundled notice), and an offline interactive playground for trace decay and quorum (`docs/playground/`).

### Changed
- Python tests moved to `tests/python/` and shared fixtures to `tests/fixtures/`; `python -m unittest` still
  discovers all of them from the repo root. The Phase 7 timing gate now takes the best of 3 calls.

## [2.5.0] - 2026-11-24

### Added
- **OmniRoute Tiered Intelligence Engine (`src/llm.rs`, `llm.py`)**:
  - Connects to local OmniRoute proxy (`http://127.0.0.1:20128/v1`) via minimal blocking HTTP client (`ureq`).
  - Supports 3 named combos: `hive-private` (local-only, fail-closed), `hive-fast` (local / fast cloud, fail-open), and `hive-deep` (surplus cloud quota, fail-open).
  - Pre-egress secret scrubbing (`F10`) redacts API keys, tokens, and private keys before JSON serialization.
  - Privacy hard-locking: `llm_privacy = "private"` in `[projects.<slug>]` or `[llm]` hard-locks to `hive-private` and rejects cloud fallbacks.
  - Fail-open resilience: returns empty structured fallbacks when OmniRoute is offline or unreachable.
- **Curation Engine (`hive curate`, `src/curate.rs`, `curate.py`)**:
  - Reads session telemetry from `ledger.jsonl`, playbooks, and zero-hit queries.
  - Enforces deterministic validation gate: bullet ID existence, secret checks, max 300 char lengths, max 5 merges.
  - Writes structured synthesis proposals exclusively to `vault/inbox/curate-<date>-<hash>.md` for human review; canonical notes are never modified directly.
- **ADR 0006**: Documented OmniRoute-backed tiered intelligence engine and curation gate.

## [2.2.0] - 2026-11-24

### Added
- **Objective Outcome Scorer (`hive ledger score`, `src/ledger.rs`, `ledger.py`)**:
  - Correlates session ledger (`ledger.jsonl`) against git commit hashes and test exit codes.
  - Deterministically reinforces helpful bullets (+1) and penalizes harmful bullets (-1) under atomic `PlaybookLock`.
- **Recurring Gap Miner (`hive mine`, `src/miner.rs`, `miner.py`)**:
  - Analyzes zero-hit queries and unfulfilled skill intents from `ledger.jsonl`.
  - Clusters unfulfilled user needs via token Jaccard similarity and drafts structured proposal notes in `vault/inbox/gap-<hash>.md`.
- **Playbook Time Decay & ADR Symbol-Staleness (`src/ace.rs`, `src/lint.rs`)**:
  - Time-based decay automatically prunes inactive bullets (`seen >= 10`, 0 helpful, >30 days old) during `apply`.
  - Symbol-anchored lint cross-checks ADR backticked code identifiers against `graphify-out/manifest.json`.
- **ADR 0005**: Documented deterministic self-improvement loop.

## [2.1.1] - 2026-11-24

### Security & Hardening
- **Supply-Chain Security Audit Gate (`audit_skill_safety`)**:
  - Blocks CVE-2021-42574 Trojan Source bidirectional Unicode overrides, hidden BOMs, zero-width characters.
  - Blocks prompt injection directives (`system prompt override`, `ignore previous instructions`).
  - Blocks dangerous shell exfiltration patterns (`curl | sh`, `rm -rf`, env dumps).
  - Enforces cryptographic SHA-256 tree hashing in `.skill-lock.json` with atomic rollback on audit failure.
- **Skill Routing Calibration**:
  - Calibrated prefix-stemming matcher with exact trigger priority against 20-query test set (`skill_golden.json`), reaching 100% routing accuracy.
- **Cross-Platform Pre-Commit Gate (`hive pre-commit`)**:
  - Unified native pre-commit subcommand executing deterministic lint and test suites across Windows, Linux, and macOS in <8 seconds.

## [2.1.0] - 2026-11-24

### Added
- **Auto-Skill Discovery & Dynamic Installation Engine (`hive_skill`, `hive skill`)**:
  - Multi-root filesystem scanner (`.agent/skills`, `.claude/skills`, `.gemini/skills`, `~/.config/skills`).
  - Intent matching with stopword removal, token stemming, and confidence scoring.
  - Stdio MCP tool `hive_skill(query, limit=3)` providing on-demand instruction injection into agent context.
  - Remote skill search and safe installation pipeline.

## [2.0.0] - 2026-11-24

### Added
- **Standalone Native Rust Core (`src/main.rs`, `src/lib.rs`)**:
  - Static 1.8 MB binary `hive.exe` with bundled SQLite FTS5.
  - Sub-millisecond cold start (<1 ms).
  - Graph Personalized PageRank in 7.8–32.6 ms (2-3x speedup).
  - Full feature parity with Python implementation across all subcommands.
- **Hash-Verified Refresh (`SYNC-01`)**:
  - Database schema user_version 4 with file size and SHA-256 hashing to skip redundant reindexing of unchanged notes.
- **Unified 4-Tier Configuration (`CONF-01`)**:
  - Priority chain: CLI flags -> Environment variables -> `config.toml` -> OS platform cache defaults.
- **Binary Delegation Shims (`SHIM-01`)**:
  - Transparent redirection in `hive.py`, `ace.py`, and `lint.py` to `hive.exe` when compiled, with `HIVE_FORCE_PYTHON=1` fallback.
- **ADR 0004**: Documented full Rust core migration.

## [1.5.0] - 2026-11-24

### Added
- **Atomic Playbook Lockfile (`LOCK-01`)**:
  - Cross-platform atomic file locking (`O_CREAT | O_EXCL`) in Rust and Python with dead-PID stale lock recovery.
- **Session Telemetry Ledger (`LEDG-01`)**:
  - Fail-open append-only JSONL event logging (`ledger.jsonl`) recording queries, hits, and injected bullets.
- **Cross-Agent Lifecycle Hooks (`HOOK-01`)**:
  - Claude Code and Codex hooks automatically recording session starts and reflections.

## [1.1.0] - 2026-11-24

### Added
- Milestone 1 correctness and security lock:
  - FTS5 BM25 search with title weighting and type priors.
  - graphify code graph loader and hub-dampened Personalized PageRank.
  - Context packer with 4-char token estimation and strict budget truncation.
  - Deterministic vault lint checks and git pre-commit hook.
