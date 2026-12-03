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
- Every ADD cites the failure it came from in `failure_ref`, a new lesson and a near-duplicate alike. Exactly two
  kinds are accepted (ADR 0011):
  (a) a commit sha (`commit:448a90f`, or bare hex; 7-40 hex digits) that exists in the vault repo or the scope's project repo;
  (b) `session:<id>` of a session whose failing test run `hive ledger score-run -- <test command>` recorded
  (it runs the command and records its real exit code; this is what testcache uses). Failures from hive
  hooks, `hive pre-commit` or a hand-run `hive ledger score` (only `--via manual`) do not count. A command
  given to `score-run` (or testcache) is refused before it runs when any argument, not only the program, has
  the file name `hive` or `ace` without extension (`hive.exe`, `python -I ace.py apply`, `python hive.py`,
  any case). A longer name such as `hive-notes.txt` or `archive.py` is not refused, but a bare `hive` or `ace`
  test filter (`cargo test ace`) is. It returns `hive commands cannot be recorded as outcomes`, records
  nothing, so its session cannot be cited.
  Nothing else sources a lesson. An `err:` ref is refused, in any case and length, so do not cite error hashes
  or tool output. A rejected delta is refused whole (ADR 0011). Every rejected ADD is listed, each with one of:
  - not a source: `ADD rejected (<section>: "<lesson>"): failure_ref "<ref>" is not a commit sha (commit:<7-40 hex>) or session:<id> of a session the ledger shows failing; cite the failure this lesson came from`
  - a commit that is not there: `ADD rejected (<section>: "<lesson>"): failure_ref "<ref>": commit <sha> could not be verified (<where it looked>); cite a commit that exists there`
  - an `err:` ref: `ADD rejected (<section>: "<lesson>"): failure_ref "<ref>": err: refs are not accepted; cite a commit sha, or record a failing run with hive ledger score-run and cite session:<id>`
  - a session with no such run: `ADD rejected (<section>: "<lesson>"): failure_ref "<ref>": the ledger shows no failing test run recorded by `hive ledger score-run` for session "<id>" (a hand-run `hive ledger score` does not count); cite a commit sha instead, or record the failing run with `hive ledger score-run` and cite its session`
  The delta then ends with `ace: nothing was applied; fix the rejected ADDs (or drop them) and apply again`.
  Fix the ref or drop that ADD, then apply again; the tags in the same delta were not applied either. A
  near-duplicate of a bullet in its own section reinforces that bullet only with a source from (a) or (b): a
  missing or weak ref (`PR#8`, `ENOENT`) is refused. With no source, TAG the bullet helpful instead.
- Why the check exists (threat model): the provenance checks stop an honest agent from adding an unsourced
  lesson by mistake. They are not authentication: the ledger is a plain appendable file, so a local agent with
  shell access can still forge a row. Known residuals, all deliberate forgery by a local agent that the code
  does not catch: a renamed copy of the hive binary; a shell or interpreter wrapper that receives hive inside
  one string (`sh -c "hive ..."`, `cmd /c "hive ..."`, `powershell -Command "hive ..."`); a failing command run
  on purpose; and commit refs checked for existence only, not for relation to the lesson. Do none of these.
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
