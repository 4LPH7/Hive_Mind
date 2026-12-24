# Design decisions

These decisions describe the current implementation. Historical release
trade-offs remain in the [changelog](../CHANGELOG.md).

| Decision | Alternative | Reason |
|---|---|---|
| Markdown vault is canonical; the SQLite index is rebuildable, with traces left by hand kept in the ledger | Store notes and indexes as equal sources of truth | One source avoids sync drift and makes the index disposable |
| What hive cannot read never counts as empty, and a lesson without a state record is unproven | Skip damaged lines; treat a missing record as canonical | One bad byte or one lost file made every lesson trusted and lifted every quarantine without a word |
| hive keeps every playbook line it did not write | Rewrite the file from the lessons it understood | An intro, extra header keys and your own sections were lost at the next `hive ace apply` |
| Native Rust binary is the engine; Python files are compatibility launchers | Maintain two engines | One implementation keeps behavior and fixes consistent |
| MCP uses stdio, and all it can write to the vault is a new file in `inbox/` | Run a daemon or open a port; let agents edit notes over MCP | No service has to stay running. An agent without access to the vault can still leave what it found, and it stays marked as unreviewed until you have filed it |
| The window (`hive ui`) is a page on 127.0.0.1 that Edge shows without tabs. It is there only while the window is open, and only a click changes anything | A daemon; a desktop framework; the old setup wizard | One program, no service, no big toolchain. A page can look like the website and is easy to test |
| Website and window share one drawing program, `docs/glass.js`: glass over light in WebGL2, adapted from React Bits and Nexus UI, without React | The components as they are, with React, Tailwind and Motion; CSS blur | The window has a strict security policy and no build step, and a page stays under 200 kB. CSS cannot bend light in every browser |
| Hive edits the settings of an agent only after a click, only its own entry, with a copy and an undo. Claude Code is changed through its own command | Print the entry and let everybody paste it; rewrite the file | Pasting was the step where people got stuck. Claude Code writes to its file while it runs, so a second writer could lose changes |
| Each MCP request is served by the version it names, old and new ones side by side | One protocol generation per process | The new version has no session, so there is nothing to remember, and no client has to update first |
| One table of clients (`src/clients.rs`) for installer, lint and ledger. Any other client may sign notes with its own name | A list in each place | The installer offered clients whose notes lint then refused |
| Codex hooks use the fields that Codex documents, and hive notes each tool call itself | Read Codex's transcript | Codex says that its format can change at any time |
| SQLite FTS5 BM25 searches notes; graphify JSON provides code relationships | Embeddings by default, or duplicate graph data in SQLite | BM25 met the retrieval targets; embeddings exist only as the opt-in `semantic` cargo feature, used as a rescue when BM25 is weak, because the held-out gain stayed below the bar |
| Plain-language questions are answered by multi-query fusion: the calling agent passes 2-3 keyword rewrites, each is searched and the lists are merged by reciprocal rank | Embeddings to bridge wording | The caller is already a language model; its rewrites lifted held-out v2 nDCG@5 from 0.79 to 0.94, where static embeddings never cleared the +0.10 paraphrase bar |
| Words outside Latin are also indexed as pieces of 2 or 3 letters | A word splitter per language; SQLite's own `trigram` index | No dictionaries to ship, and it also copes with changing endings. SQLite's index needs 3 letters, and many Chinese and Japanese words have 2 |
| Long notes are indexed per `##` section (pieces near 1.2 KB); search keeps the best chunk per note | Index whole files, or chunk every note | BM25 length normalisation buried one section of a journal day or the 20 KB global playbook; short notes stay whole |
| Lint never raises an ERROR nobody can clear | Flag every bad value as ERROR | An immutable codex with a legacy `agent:` can only be fixed by tampering, so it is INFO |
| PPR ranks graph neighborhoods; BM25 handles note search | Apply graph ranking to every note query | Code structure and note retrieval are different signals |
| ACE merges small deltas deterministically; lessons that are not canonical are shown with an `UNVERIFIED` label | Rewrite the full playbook after each task, or hide unproven lessons | Itemized edits preserve evidence and are reviewable; a lesson nobody sees can never be proven |
| A lesson's source must be a commit in the vault or the scope's project repo | Accept error strings, session ids or PR numbers as sources | A commit can be checked by anyone; free-text sources could be forged to push a lesson through quorum |
| Lesson credit needs a citation and a real test outcome | Credit every bullet shown in a session | Showing a bullet proves nothing; a cited bullet in a session whose tests ran is the closest cheap signal of use |
| hive is a memory, not a skill manager | Find and serve skills for a task, as until 2.15 | Claude Code and Codex load skills themselves, and hive could not even find a standard skill by its name. |
| The installed program looks for a new version once a day and installs it, except a new major one, which it recommends. A setting turns it off | Never go online, as in 3.0 and 3.1; only recommend | Without it a fix such as the one for planted files in 3.1.0 reaches nobody who does not look. The check knows two addresses and sends nothing of yours |
| Windows' own `curl.exe` fetches updates, in a process of its own | An HTTP and TLS library in hive | No new dependency to audit, and a failed update cannot take an agent's server down |
| Hive core makes no model API requests | Route inference through a bundled provider | Keep storage and retrieval independent of model providers; OmniRoute curation was removed in v2.8.0 |
| Outside Windows the ledger defaults to `~/.local/state/hive`, the index and other caches to `~/.cache/hive` | One folder for all of it | Cleaners may empty a cache folder, and nobody can rebuild a ledger |
| State (index, ledger, hook state, artifacts) defaults to `~/.local/state/hive` on Windows | `%LOCALAPPDATA%\hive` | The Claude desktop app (MSIX) redirects files it creates under AppData to a private store, which split the SQLite WAL from every other client |
| A missing vault or unreadable config stops hive with an error; hooks report it instead of failing the session | Fall back to `~/Documents/Vault` and continue | A silent empty vault gave every agent no memory and no error |
| Config lookup: `~/.config/hive` first, `%APPDATA%\hive` last | AppData first | One path every client can see |
| Scale through cheap fixes: bulk FTS deletes, a walk-cost refresh throttle, one cached graph per server, capped hub expansion | File watcher, background daemon, interned graph ids | Measured on a 20k-note vault and a 300k-node graph, these removed every multi-second call without a new dependency |
| Releases are versioned folders with a SHA-stamped binary and a manifest; clients use `HIVE_BIN` | Serve `target/release` | A build that cargo overwrites cannot be traced or rolled back |
| GitHub Actions builds the release files from the tag and signs which commit they came from; a person publishes the draft | Build on one computer and upload by hand | Nobody could check that a file was built from the public source |
| Windows is the supported platform. CI does not test Linux or macOS | Support all three | One maintainer, who has only Windows. Contributors can take on the others |
| Personal retrieval questions stay outside the public repository; the public set in `tests/fixtures` is made up | Publish private project queries | Anyone can repeat the public set, and no private data is exposed |
| Config precedence is CLI, environment, TOML, portable defaults | Prefer developer-machine paths | A clone should work without inheriting the author's directory layout |

## Not built yet

| Idea | Revisit when |
|---|---|
| Automatic graph refresh after commits | Stale graph warnings repeatedly interrupt work (graphify's own `graphify hook install` covers one repository) |
| A lint check for notes that name changed or deleted code | A decision becomes misleading because the referenced code changed |
| Downloads for Linux and macOS | A contributor who can test on that system looks after them |
| Clients that call the release binary directly instead of the Python launchers | A broken development checkout takes every client down |
| Interned graph ids to cut memory | A real repository's graph passes about 100k symbols (a 300k-node graph takes about 750 MB per server) |
| A failure-loop guard (redirect a turn that keeps failing), as in [TokenEconomizer](https://github.com/microsoft/TokenEconomizer) | A transcript replay shows real loops in at least ~1 of 100 turns. On 2,958 real Claude Code turns (12,183 shell calls, 907 failures) the same command failed the same way 3 times in a turn 0 times, and a looser rule found 1 real loop; a guard would need a hook on every shell call |

## Rejected integrations

| Tool | Why not in hive |
|---|---|
| TokenEconomizer micro-skills | Same job as the ACE playbook; a second fact set at session start, learned through model calls |
| [rtk](https://github.com/rtk-ai/rtk) | Shell-output compression belongs to the shell hook layer (lean-ctx or rtk, never both); hive's artifact offload already keeps head, signal lines, tail and a pointer for its own large results |
| [pxpipe](https://github.com/teamchong/pxpipe) | Renders context as images through a local API proxy; by its own measurements the Claude 5.5 family reads dense rendered text poorly (0-3 of 15 exact), and hive does not proxy model traffic |
