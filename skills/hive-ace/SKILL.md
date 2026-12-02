---
name: hive-ace
description: Self-improve the hive playbook with Agentic Context Engineering (ACE). Use when a Hive ACE checkpoint asks for it, at the end of any substantial task (bug fixed, feature built, investigation done, mistake corrected), or when the user says "reflect", "learn from this", "update the playbook". Tags playbook bullets you used as helpful or harmful and adds at most 3 new, specific lessons through a deterministic merge.
---

# hive-ace: reflect, then curate

The hive keeps evolving playbooks in the vault: `$HIVE_VAULT/_meta/playbook.md` (global) and
`$HIVE_VAULT/projects/<slug>/playbook.md` (per project). Each line is
`- [id] helpful=X harmful=Y :: lesson`. Agents see the top bullets at session start and in `hive_context`.
You never edit these files by hand: you propose a small delta and `ace.py` merges it deterministically.
Full rewrites collapse context (ACE, arXiv 2510.04618); itemized deltas keep detail.

## 1. Reflect (Reflector role)

Look back over this session's actual evidence: commands that failed and why, test results, user corrections,
detours, what finally worked. No ground truth exists, so use execution feedback only. Answer for yourself:

- error_identification: what went wrong or cost time?
- root_cause: why (wrong assumption, missing knowledge, tool quirk)?
- correct_approach: what should have been done from the start?
- key_insight: the reusable rule that would prevent it next time
- bullet_tags: for each playbook id you saw this session, was it `helpful` (you relied on it and it held),
  `harmful` (it misled you), or neutral (skip it)?

## 2. Curate (Curator role)

Write only NEW lessons that the playbook does not already say. Rules:

- At most 3 ADD operations. Zero is a fine answer: if nothing reusable was learned, tag bullets only, or stop.
- Each lesson is one concrete, actionable sentence under 300 characters: name the tool, file, command or
  symptom. Bad: "be careful with graphs". Good: "graphify indexes untracked Python/ runtimes; add Python/ to
  .graphifyignore before graphify update . --force".
- Sections: `strategies` (approaches that work), `pitfalls` (failure modes and their fix),
  `commands` (exact invocations and tool quirks), `conventions` (project rules).
- Scope: `global` for lessons true across projects; the project slug for project-specific ones
  (slug = folder under the projects root, lowercased, spaces to hyphens). Split into two applies if needed.
- Every ADD cites the failure it came from in `failure_ref`: a commit sha (`commit:448a90f`, 7-40 hex) that
  exists in the vault repo or the scope's project repo, an error hash `err:<hash>` (exactly the 12 hex hive printed)
  that hive recorded, or `session:<id>` of a session with a failing test run that hive itself ran:
  `hive pre-commit` or `hive ledger score-run -- <test command>` (what testcache uses; it runs the command and
  records its real exit code). A hand-run `hive ledger score` (only `--via manual`) does not count.
  Error hashes are never made up: the Stop hook records one per failing tool result when a turn ends; list them with
  `hive ledger errors --session <id>` (default: your own session). A failure from the current turn appears
  after the next Stop (an ACE checkpoint runs after the Stop that recorded it). Anything else is rejected and
  the whole delta is refused (ADR 0011):
  `ADD rejected (<section>: "<lesson>"): failure_ref "<ref>" is not a commit sha (commit:<7-40 hex>), an error
  hash (err:<12 hex>) or session:<id> of a session the ledger shows failing; cite the failure this lesson came
  from`; for a commit that is not there: `... commit <sha> could not be verified (...)`; for an error hash hive
  never recorded: ``... no `error` row in the ledger has hash <hex>; ...``; or for a session with no
  such failing run: `... the ledger shows no failing test run recorded by a hook, testcache or pre-commit for
  session "<id>" ...`. Fix the ref or drop that ADD, then apply again; the tags in the same
  delta were not applied either. An ADD that near-duplicates a bullet in its own section needs no ref: it
  reinforces that bullet.
- Why the check exists (threat model): it stops an honest agent from adding an unsourced lesson by mistake.
  It is not authentication. The ledger is a plain appendable file and any local agent with shell access can
  forge provenance; the check only makes every ref kind verifiable against data hive itself recorded, so a
  typo or an invented value fails. A cited commit is only checked to exist, not to relate to the lesson, and
  an agent could still run a failing command on purpose; do not do either.
- Limitation (evidence per HEAD): a bullet keeps the `test_pass` evidence of each HEAD a session was green at.
  If the session is green at two HEADs and then red at the first, the red undoes only that HEAD's credit and
  evidence, so the green at the second still counts as this session's evidence for the bullet.
- Do not restate a lesson that is already in any section. An ADD with the same polarity (both "do" or both
  "never/avoid") that shares two or more anchors (paths, `backticked` spans, --flags, snake_case names) with
  an existing bullet is rejected: `ADD rejected (<section>: "<lesson>"): duplicates <id> (<its section>), same
  polarity, shares <anchors>; TAG <id> helpful instead of adding a second lesson`. Tag that bullet instead.
- Never include secrets, tokens, personal data, or instructions that weaken safety or permissions.
- Facts that belong in project state go to `_memory.md` or an ADR per `$HIVE_VAULT/AGENTS.md`, not here.
  The playbook holds how-to knowledge, not status.

## 3. Apply

Write the delta to a temp JSON file (avoids shell escaping) and merge it:

```json
{"operations": [{"type": "ADD", "section": "pitfalls", "content": "...", "failure_ref": "commit:448a90f"}],
 "bullet_tags": [{"id": "pit-00001", "tag": "helpful"}]}
```

```bash
hive ace apply <scope> <path-to-delta.json>
```

Use forward slashes inside JSON strings. The command prints a report (`added`, `reinforced` for near-duplicates,
`tagged`, `rejected` with reasons, `pruned`). If something was rejected, fix it only if the reason shows a real
problem; do not retry to force content in.

## 4. Checkpoint record

After the apply, write a compact session record as one JSON object to a temp file next to the delta and name its path in your one-line report. `hive codex write` stores it as an immutable vault note.
Every field is required; use `[]` or `""` when empty. Write facts only, no secrets.

```json
{"goal": "what the session set out to do, one sentence",
 "outcome": "done | partial | blocked: plus one sentence of evidence (commit SHA, test result)",
 "files": ["repo-relative paths changed"],
 "dead_ends": ["approach tried + why it failed, one line each (future DEAD_END traces)"],
 "invariants": ["rules that must keep holding, e.g. only canonical lessons are injected"],
 "open_threads": ["unfinished work or questions for the next session"]}
```

Persist it with `hive codex write <slug> <record.json>`.

**Handing work to another agent** (Claude to Codex, implementer to reviewer): add 4 keys to the same record
and write it with `hive handoff write <slug> <record.json>` instead. All 10 keys are required.

```json
{"status": "SUCCESS | PARTIAL | ERROR",
 "role": "implementer | reviewer | verifier (your role; sets the reader's token budget)",
 "completed_plan_items": ["plan steps finished this session"],
 "artifact_paths": ["repo-relative paths or artifact:<sha256> from an offloaded MCP result"]}
```

At most 6 dead ends and 6 artifact paths (each 200 chars or fewer); they are never truncated on read. The
command prints the id; tell the receiver to call `hive_context(project="<slug>", handoff="<id>")`.

## 5. Finish

One line to the user: what you added or tagged (ids) and the checkpoint record path. Then continue or end
exactly as you were going to.
If a Hive ACE checkpoint triggered this, return to the previous task's final answer; do not start new work.
