# ACE playbooks: how the hive learns

The hive implements **Agentic Context Engineering** (Zhang et al., [arXiv 2510.04618](https://arxiv.org/abs/2510.04618),
reference code [ace-agent/ace](https://github.com/ace-agent/ace)). Instead of fine-tuning a model, ACE grows a
*playbook*: an itemized list of lessons that is injected into context and improved after every task.

The key finding behind the design: when an LLM rewrites its whole context each time, it drifts into short,
generic summaries and loses the details that made it useful ("context collapse"). ACE therefore changes the
playbook only through small, itemized deltas that a deterministic program merges.

## Playbook format

One Markdown note per scope, `_meta/playbook.md` (global) and `projects/<slug>/playbook.md`:

```markdown
## pitfalls

- [pit-00001] helpful=3 harmful=0 :: graphify indexes untracked runtimes; add Python/ to .graphifyignore before graphify update . --force.
```

Sections: `strategies`, `pitfalls`, `commands`, `conventions` (id prefixes `str`, `pit`, `cmd`, `con`).
Never edit a lesson by hand. The rest of the file is yours: an intro, extra header keys and your own `##` sections stay
as they are when hive saves. Agents only see lessons in the format above, and `hive lint` names a list item that is not.

## Roles

| ACE role | In ai-hive |
|----------|-----------|
| Generator | The live agent doing the task, with playbook bullets in its context |
| Reflector | The same agent running skill `hive-ace`: what failed, why, what the reusable rule is, which bullets helped or misled |
| Curator | `hive ace apply`: a deterministic merge, no LLM |

## Delta format

Two equivalent shapes are accepted. Every ADD must cite the failure it came from in `failure_ref`: a commit sha
(`commit:<7-40 hex>` or the bare sha) that exists in the vault's own repo or in the scope's project repo (its
folder under the projects root, a repo root, not a linked worktree). Anything else (`err:...`, `session:...`, a
PR number, empty) rejects the ADD and nothing is applied (see [design decisions](decisions.md)).

```json
{"add": [{"section": "pitfalls", "content": "one concrete sentence", "failure_ref": "448a90f"}],
 "tag": [{"id": "pit-00001", "helpful": 1}]}
```

```json
{"operations": [{"type": "ADD", "section": "pitfalls", "content": "...", "failure_ref": "commit:448a90f"}],
 "bullet_tags": [{"id": "pit-00001", "tag": "helpful"}]}
```

Taking a lesson out needs a reason. The ledger keeps it, and `hive audit <id>` shows it:

```json
{"remove": ["pit-00001"], "reason": "graphify skips untracked runtimes since 0.9"}
```

```bash
hive ace apply global delta.json        # or a project slug instead of global
```

A failing test run is not a lesson source: record it with `hive ledger score-run -- <test command>`, which counts
as an outcome (credit) only.

## Merge rules (`apply_ops`)

| Rule | Value |
|------|-------|
| Max ADD operations per apply | 5 (the skill asks for at most 3) |
| Lesson length | one line, at most 300 characters |
| Secret guard | rejects known key formats and values under names like `password`, `api_key` or `DB_PASS`; placeholders and code are fine |
| Near-duplicate | the ADD or a bullet in its section has every word of the other and at most a quarter more, with the same polarity: counts as this session confirming that bullet. A swapped word (`never` for `always`, another port or crate) makes it a new lesson |
| Tags | one vote `helpful` and one `harmful` per lesson and delta, whatever number the tag gives |
| Prune | drop a bullet once harmful >= helpful + 3 |
| Cap | 80 bullets per playbook; when over, the least valuable bullets go first |

`apply` prints the number of changes. When an ADD cannot be stored, the whole delta is refused: every problem is
listed, nothing is applied and the exit code is 1. New lessons start as scouts, and agents see them marked
`UNVERIFIED` until they are canonical (2+ sessions, quorum score 1.5 or higher).

## Lesson states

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

Try the rules in the [playground](playground/index.html): it is one offline page, open it in any browser.

The state of each lesson and the votes behind it live in `playbook.meta.jsonl` next to the playbook, one JSON row per
lesson. Commit both files together.

- **No row:** the lesson counts as unproven. Playbooks from before 2.7 have none, and a lost file leaves none. Restore a
  lost file from git. For an old playbook, `hive ace approve <scope>` lists the lessons and `--yes` makes all of them
  canonical on your word, once. The ledger keeps who did it.
- **A row that cannot be read** (or a merge conflict, or 2 rows for one lesson): an error that names the line. No lesson
  of that playbook is shown and nothing is saved over the file until it is repaired. `_meta/quarantine.jsonl` and
  `_meta/ratchet_rules.jsonl` work the same way.
- **Votes of a quarantined session** do not count towards a state. They stay in the file, so releasing the rule brings
  them back. The counters in the playbook stay as they are: they set the order, and a lesson that was already voted out
  is gone from the file (git still has it).
- **While a quarantine rule is active,** lessons without a row stay hidden too: one of them may be the one it is for.

Quorum guards against accidents and hasty lessons, not against a hostile agent: one with a shell can invent sessions.

## Read path

`hive_context`, the `SessionStart` hook (`hive ace hook-start`) and `hive ace show` share one selection:

- Exploit: injectable lessons ranked by net evidence (helpful minus harmful) times overlap with the task; with a
  task, lessons sharing no content word with it are dropped, except the 2 best global ones.
- Explore: 3 slots, and any slot canonical lessons leave free, go to the best deterministic UCB score over the
  last 14 days of exposures, so new lessons get seen. Each one that is not canonical is marked `UNVERIFIED`.
- The hook injects up to 12 bullets for the global scope and the scope of the current folder. Hook examples
  are provided for Claude Code and Codex.

## Choosing what to review

Open `_meta/_conflicts.md` after applying a delta or verifying a lesson.
Within each scope, check pairs with two canonical lessons first because both can
guide agents. Next compare challengers with incumbents, then gather evidence
for pairs with no canonical lesson. Shared anchors are clues, not proof.
The report keeps both lessons and never resolves a conflict by itself.

Use `hive verify <scope> <bullet-id> <artifact>` with fresh output.
Once a cross-agent verification is recorded, identical bytes for that lesson
cannot earn credit again, even under a different filename or session.
Earlier records stay intact. Different bytes alone cannot prove independence.

## Concurrent writers and verification retries

Writers take an OS file lock per playbook, then a shared lock while updating the conflict report.
The empty `playbook.lock`, `_conflicts.lock` and `quarantine.lock` files stay in place. Ignore them in version
control.
Deleting or replacing one while clients are running can break mutual exclusion.
Use a filesystem that supports file locks and restart all clients together when upgrading from PID locks.

Each session gets one entry per evidence kind for a lesson. A second verification in that session
returns a no-credit error even with a different artifact. A saved verification remains valid if the
report update fails, and so does a saved delta, with a warning. After correcting the reported I/O problem, repeat the same command to refresh
the report. The duplicate still returns a nonzero exit status and adds no credit.

## Credit and staleness

- Bullet ids are scope-qualified in the ledger (`ai-hive:pit-00003`).
- Only complete lessons delivered in the playbook section count as exposures. A mention of the same
  ID in another note cannot give a hidden lesson credit. SessionStart quotes playbook text as untrusted.
- A bullet earns credit only when the agent cites its id in a reply and the session has a real test outcome:
  `hive ledger score-run -- <cmd>` (what `scripts/testcache.py` calls) or `hive pre-commit`. The latest outcome
  per (session, HEAD) wins.
- A canonical bullet shown to 10 sessions since its last evidence, with none new, drops back to quorum. At least
  12 canonical bullets always stay.
- `hive replay [--days 14]` replays the ledger and vault through selection, credit and staleness and prints the
  learning-loop targets. It is read-only, but point `HIVE_LEDGER` and `HIVE_VAULT` at copies.

## Triggers

- Claude Code and Codex `Stop` hooks (`hive ace hook-stop`): after at least 25 additional tool calls and one
  edit, the hook requests an ACE checkpoint. For Codex the `PostToolUse` hook (`hive ace hook-tool`) counts them. It respects the client's active-stop flag to prevent loops.
  Set `HIVE_ACE_DISABLE=1` to disable the checkpoint prompt.
- Antigravity: follow the vault's session-end protocol and run the `hive-ace` skill.

## Writing good lessons

Bad: "be careful with graphs". Good: "graphify update leaves graph.json untouched when code topology is
unchanged, so built_at_commit lags HEAD; trust manifest-based freshness, not the commit." A lesson names the
tool, file, command or symptom, and says what to do. Project state belongs in `_memory.md`; decisions belong
in ADRs. The playbook holds how-to knowledge only.
