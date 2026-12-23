# Vault lint

The Rust `hive lint` command checks a Markdown vault against its `AGENTS.md` rules. It is deterministic and
read-only: it reports issues; you or an agent fix them. `lint.py` is a compatibility launcher.

```sh
hive lint [vault]            # exit code 1 when any ERROR is found
hive lint [vault] --staged   # only what is staged under the vault, as git would commit it (pre-commit)
python -I lint.py            # optional launcher
```

The example pre-commit hook at
[`examples/vault/.githooks/pre-commit`](../examples/vault/.githooks/pre-commit)
runs the staged vault lint check before a commit.

Agents call it as the `hive_lint` MCP tool before declaring a session done. The vault walk skips dot folders,
`_template`, `_attachments`, `node_modules` and `Python` at any depth, and `templates` and `graph` only at the
vault root. It does not follow links.

## Checks

New checks start as WARN and move to ERROR after triage.

### ERROR

| Code | Fires when | Fix |
|------|-----------|-----|
| `frontmatter-missing` | A note has no frontmatter, or a required key (`type`, `project`, `agent`, `status`, `updated`) is missing or empty. Root `AGENTS.md`, `CLAUDE.md`, `GEMINI.md` are exempt | Add the block from the matching template |
| `bad-value` | `type` is not `project-memory`, `adr`, `journal`, `note` or `codex`; `status` is not `active`, `superseded` or `archived`; `agent` is neither `user` nor a client's name in small letters, digits and hyphens (an intact codex is INFO instead, see below) | Use a listed value |
| `line-cap` | A `_memory.md` exceeds 150 lines or `_meta/active-work.md` exceeds 40 | Rewrite it shorter; these are state, not logs |
| `memory-missing-what-it-is` | A `_memory.md` has no `## What it is` section. Without it, search cannot match the project by what it is | Add one or two sentences saying what the project is |
| `superseded-adr-missing-link` | An ADR has `status: superseded` but links to no other ADR | Link the ADR that replaced it |
| `source-missing` | An agent-written note under `projects/` or `inbox/`, updated on or after 2026-11-23, has no `source:` (older ones are WARN; playbooks are exempt) | Add the commit, session, URL or file the claims come from, or `unknown-legacy` |
| `secret-detected` | A line holds a known key format, or a value under a name like `password`, `api_key` or `DB_PASS`. Placeholders (`<your-key>`, `$TOKEN`) and code (`getToken(session)`) are fine | Remove it; name where the secret lives instead |
| `unreadable` | A note is not UTF-8, or it or its folder cannot be read. Search and the secret check miss it | Save it as UTF-8, or fix the permissions |
| `trust-file-damaged` | `playbook.meta.jsonl`, `_meta/quarantine.jsonl` or `_meta/ratchet_rules.jsonl` has a line hive cannot read. Until it is repaired, the lessons it decides about are not shown | Repair the line, or restore the file from git |
| `lesson-id-twice` | Two lessons in a playbook have the same id, for example after a merge. Neither counts as verified | Give one of them an id that was never used, in its row of `playbook.meta.jsonl` too |
| `codex-tampered` | A codex note's body no longer matches its `content_sha256` | Codices are immutable: restore it from git, write a new codex instead |
| `ratchet-violation` | A line contains a token banned by an accepted ratchet rule with target `vault` | Rewrite the line, or remove the rule from `_meta/ratchet_rules.jsonl` (`hive ratchet accept` added it) |

### WARN

| Code | Fires when | Fix |
|------|-----------|-----|
| `agent-unlisted` | `agent` is no [client hive knows](setup.md#agent-profiles). `hive quarantine --agent` goes by this name, so a misspelled one escapes it | Fix the spelling. For another client there is nothing to do |
| `source-unverifiable` | `source:` holds no commit sha, URL, path, session or run id, or `unknown-legacy` | Make it checkable |
| `broken-link` | A `[[wikilink]]` matches no note or file. Code spans, fenced blocks, aliases (`\|`, including table-escaped `\\|`), headings and attachments are handled | Fix the target or create the note |
| `lesson-unrecorded` | Lessons have no row in `playbook.meta.jsonl`, so agents see them as `UNVERIFIED` | Restore a lost file from git. For a playbook from before 2.7, see `hive ace approve` in [ACE playbooks](ace.md#lesson-states) |
| `lesson-unread` | A list item in a lesson section of a playbook is not in the lesson format, so no agent sees it | Add it with `hive ace apply`, or move it to a section of your own |
| `link-outside-vault` | A symbolic link leads out of the vault. hive does not read what is behind it | Copy the notes into the vault, or remove the link |
| `quarantined-link` | A link points into a quarantined session's or agent's output | Remove the link or release the quarantine |
| `duplicate-basename` | Two notes share a file name, so `[[name]]` is ambiguous. `_memory`, `playbook` and journals are exempt | Rename one, or link by path |
| `journal-header` | A `## ` heading in a journal is not `## HH:MM <agent> - <task>` | Use the entry format |
| `journal-kind-missing`, `bad-kind` | In a journal dated 2026-12-02 or later, an entry header has no ` \| <kind>`, or the kind is not `build`, `fix`, `decision`, `research`, `setup` or `review` | Add a listed kind |
| `stale-memory` | An active `_memory.md` was not updated for 30 days | Verify it still describes the project |
| `memory-drift` | A project's row in `_meta/active-work.md` has a newer `Updated` date than its `_memory.md` | Refresh `_memory.md` |
| `memory-sha-missing` | An active-work row cites a commit sha that the project's `_memory.md` never mentions | Record that commit in `_memory.md`, or fix the row |
| `inbox-stale` | An inbox note is older than 14 days by `updated:` (else file date). hive's own `ratchet-` and `retire-` proposals are exempt | File it into a project folder or archive it |
| `note-too-long` | An ordinary note exceeds 150 lines. Journals, templates, codices, `playbook.md`, `_memory.md` and `active-work.md` are exempt | Split it into smaller notes |
| `runtime-in-vault` | A top-level vault folder holds `python.exe`, `pythonw.exe`, `node_modules` or a `pythoncore-*` folder | Delete or move the runtime |
| `project-unindexed` | A folder under the projects root is missing from the `_meta/projects-index.md` table | Add a row |

### INFO

| Code | Fires when | Fix |
|------|-----------|-----|
| `projects-index-missing` | `_meta/projects-index.md` does not exist, so `project-unindexed` cannot run | Create it (slug, path, tracked) |
| `codex-agent-unknown` | An intact codex carries an `agent` that is no client's name, such as `unknown` (written before 2.11, when `hive codex write` still accepted any agent). Its provenance hash covers `agent`, so editing it would be `codex-tampered` | Nothing; lint never raises an ERROR nobody can clear |

## Why `source:`

Agent memory compounds: a wrong note becomes the prior for every later session. A `source:` makes each claim
traceable, so it can be checked and superseded instead of silently trusted. The rule applies as ERROR only from
the day it was introduced, so the existing history does not light up.

## Changing the rules

Rule fields, thresholds and handling live in `src/lint.rs` and `src/hygiene.rs`; their tests sit beside them and
in `tests/integration_tests.rs`. Run `cargo test`.
