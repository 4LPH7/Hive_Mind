# Security

## Report a problem

Please [report it privately](https://github.com/4LPH7/Hive_Mind/security/advisories/new). The same form is behind
**Report a vulnerability** in the security tab of this repository. If you cannot see it, open an issue that only asks
for a private contact, and leave out what you found.

Write what you did, what happened, and which version and system you use (`hive --version`). Made-up notes are enough to
show a problem. Never send real notes or keys.

## Supported versions

The latest release. Older ones get no fixes.

## What counts

Hive is a local tool for agents you already trust with your files. These are security bugs:

- A note, a code graph or an MCP argument makes Hive run a program, or read or write outside the configured
  folders.
- An MCP call changes or deletes a file of yours, or adds one anywhere but in `inbox/`.
- Untrusted text reaches an agent without its quotes, or an unproven lesson without its `UNVERIFIED` label.
- A lesson gains trust, or a quarantine ends, because of a damaged file or the word of one session.
- Hive goes online for anything but its own releases on GitHub, or at all by itself when `update` is `off`.
- An update installs a file that does not match the checksum published with the release.
- A download is not what its [attestation](docs/setup.md#verify-a-download) says.

The [known limits](#known-limits) are no bugs. An agent with a shell, for example, can
always edit the files directly.

## Safety model

Each row has tests. `cargo test` runs them, and it fails when a row names none, or one that does not exist.

| Threat | What Hive does | Tests |
|---|---|---|
| A poisoned note steers an agent | Vault text is framed as an untrusted, quoted note with its path, agent, source and age. A short search row shows only the title, up to 80 characters, and the server tells the client that titles are untrusted too | `test_context_frames_every_vault_section`, `test_frames_quote_every_visual_line`, `test_mcp_serve_concise_search_and_graph`, `test_search_concise_rows_carry_path_line`, `test_initialize_and_tool_list`, `test_a_note_can_be_read_in_full_but_not_around_the_checks` |
| An agent plants a note over MCP | `hive_propose` can only add a file to `inbox/`, at most 50 at a time. The file has to pass lint and names its client and session, so `hive quarantine` can hide it. Agents see it marked `unreviewed` until you move it | `test_a_proposal_is_one_checked_note_in_the_inbox`, `test_mcp_tools_change_no_file_of_yours` |
| One agent takes its own word for proof | Quorum counts distinct, non-anonymous sessions; a delta is one vote per lesson; evidence fields in CLI deltas are stripped. This guards against accidents: an agent with a shell can still make up sessions | `test_evidence_weights_and_same_session_repeat`, `test_one_delta_is_one_vote_and_a_removal_needs_a_reason`, `test_reinforcement_only_from_another_session`, `test_anonymous_process_sessions_never_reinforce` |
| A bad session spreads | `hive quarantine` hides its traces, notes and unproven lessons and ignores its votes, reversibly | `test_quarantine_hides_every_note_of_the_session`, `test_votes_of_a_quarantined_session_do_not_count`, `test_quarantine_hides_lessons_from_search_and_context` |
| A damaged or lost file adds trust | Lesson states, quarantine and ratchet rules that cannot be read are an error, and a lesson without a record is `UNVERIFIED` | `test_a_damaged_byte_is_reported_and_never_adds_trust`, `test_a_lost_state_file_does_not_lift_a_quarantine`, `test_lessons_without_a_record_are_unverified_until_someone_approves_them` |
| Someone rewrites history | An edited codex no longer matches its checksum: lint reports an `ERROR`, `hive audit` shows it, and agents stop getting it. This finds edits, not forgeries: the checksum has no secret key, so anyone can make a new one | `test_an_edited_record_is_reported_and_no_longer_used`, `test_edited_frontmatter_is_detected_and_legacy_notes_still_verify` |
| Hive routes private data to a model | Hive makes no model requests, and the only addresses it knows are those of its own releases. Suspected secrets are removed from logged queries and large cached results | `test_only_updates_go_online_and_only_to_the_releases`, `test_offload_small_large_purge_and_guard`, `test_secrets_in_queries_are_not_stored` |
| Path traversal or query injection | Project slugs and repo names are validated and confined to configured roots; search terms are quoted before they reach FTS5 | `test_names_do_not_lead_out_of_your_folders`, `test_links_are_not_followed`, `test_search_syntax_in_a_query_is_plain_text` |
| Network exposure | MCP uses stdio with no listening port, and no tool changes or deletes a file of yours. The only port is the one of the Hive Mind window: on 127.0.0.1, with a random number, for as long as the window is open | `test_only_updates_go_online_and_only_to_the_releases`, `test_mcp_tools_change_no_file_of_yours`, `test_hive_ends_with_its_window` |
| A website or another program uses the port of the window | The window gets a link that works once and for one minute. Every request after it needs a token that only this window has, and one that names another host or origin is refused | `test_only_the_static_page_answers_without_the_token`, `test_other_sites_and_other_names_are_refused`, `test_the_code_works_once_briefly_and_not_by_guessing` |
| Connecting an agent damages its settings | Hive changes only its own entry, refuses a file that it cannot parse or that changed in the meantime, and keeps a copy to undo the change. The file is replaced as a whole and keeps its access rights. Claude Code is changed through its own command, and values such as `env` never go onto a command line | `test_json_keeps_everything_else_and_undo_gives_the_bytes_back`, `test_files_hive_does_not_understand_stay_untouched`, `test_later_changes_by_others_are_never_undone_or_overwritten`, `test_a_backup_that_fails_changes_nothing`, `test_access_rights_stay`, `test_values_of_an_entry_never_go_onto_a_command_line` |
| A file planted beside a downloaded `hive.exe` | Hive loads libraries from Windows' own folder only and has the C runtime built in. It starts `git`, `cargo` and `claude` by their full path from `PATH`, never one that lies beside it, and no agent is told to start a copy in your downloads | `test_the_program_needs_no_library_beside_it`, `test_a_program_beside_hive_is_never_started`, `test_only_an_installed_program_goes_into_settings` |
| A damaged or forged update | Hive downloads over HTTPS from the releases of this repository only. The file has to match the SHA-256 published with the release, be a Hive, and start as the right version before it takes the place of the old one. By itself Hive never installs a new major version, and never replaces a build of your own. With `update = "off"` it does not go online | `test_a_damaged_or_wrong_download_changes_nothing`, `test_only_a_version_and_a_checksum_are_taken_from_github`, `test_a_new_major_version_is_only_recommended`, `test_off_and_copies_never_look_by_themselves` |
| Silent amnesia | A missing vault or unreadable config stops hive with an error; hooks tell the agent memory is off | `test_missing_vault_fails_loudly_and_creates_nothing`, `test_unreadable_config_is_fatal_and_status_names_the_source` |
| A forged lesson source | A new lesson must cite a commit that exists in the vault or the project repo | `test_unsourced_add_is_rejected_and_nothing_is_applied`, `test_invented_and_uppercase_shas_are_refused`, `test_commit_of_an_unrelated_repo_is_refused` |
| A secret auto-committed | `hive snapshot` refuses, before staging, a file with a suspected secret and a note that is not UTF-8 | `test_snapshot_commits_only_given_paths`, `test_notes_that_are_not_utf8_are_refused`, `test_real_secrets_are_found_and_look_alikes_are_not` |

## Known limits

Hive is a local tool for agents you already trust with your files. It catches mistakes, stale notes and planted text. It
cannot stop a program or a person working against you with your own rights.

- **Anything that can run commands as you.** It can edit notes, votes and the ledger directly, invent sessions, and make a
  new checksum for an edited codex. Keep the vault in git, so that you can see and undo such changes.
- **Planted instructions a model follows anyway.** Quotes and labels tell a model what a text is. They cannot make it obey.
- **Proposals you file without reading.** An agent wrote them, maybe because a web page told it to. Read one before you move
  it out of `inbox/`. Obsidian loads pictures from the web as soon as it shows a note that links to some.
- **A stolen GitHub account of this project.** Whoever can publish a release here can publish a bad one, and Hive would install
  it. An update checks the published checksum, not the [attestation](docs/setup.md#verify-a-download). If that is not enough for
  you, set `update = "notify"` and check each file yourself.
- **Secrets in your notes.** Hive knows the common key formats. A key it does not recognise is treated like any other text.
- **Where your agent sends things.** What Hive returns goes to your agent, and from there to the provider of its model.
- **Other people with access to the files.** There are no accounts. Whoever can read the vault sees all of it, and whoever
  can write to it can change what your agents believe.
