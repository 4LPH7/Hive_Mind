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

- A note, a skill, a code graph or an MCP argument makes Hive run a program, or read or write outside the configured
  folders.
- Untrusted text reaches an agent without its quotes, or an unproven lesson without its `UNVERIFIED` label.
- A lesson gains trust, or a quarantine ends, because of a damaged file or the word of one session.
- Hive sends something over the network that you did not ask it to send.
- A download is not what its [attestation](docs/setup.md#verify-a-download) says.

The [known limits](README.md#what-this-does-not-protect-against) are no bugs. An agent with a shell, for example, can
always edit the files directly.

## The test behind every claim

Each row of the [safety model](README.md#safety-model) has tests. `cargo test` runs them, and it fails when a row or a
test is missing here.

| Threat | Tests |
|---|---|
| A poisoned note steers an agent | `test_context_frames_every_vault_section`, `test_frames_quote_every_visual_line`, `test_mcp_serve_concise_search_and_graph`, `test_search_concise_rows_carry_path_line`, `test_initialize_and_tool_list` |
| One agent takes its own word for proof | `test_evidence_weights_and_same_session_repeat`, `test_one_delta_is_one_vote_and_a_removal_needs_a_reason`, `test_reinforcement_only_from_another_session`, `test_anonymous_process_sessions_never_reinforce` |
| A bad session spreads | `test_quarantine_hides_every_note_of_the_session`, `test_votes_of_a_quarantined_session_do_not_count`, `test_quarantine_hides_lessons_from_search_and_context` |
| A damaged or lost file adds trust | `test_a_damaged_byte_is_reported_and_never_adds_trust`, `test_a_lost_state_file_does_not_lift_a_quarantine`, `test_lessons_without_a_record_are_unverified_until_someone_approves_them` |
| Someone rewrites history | `test_an_edited_record_is_reported_and_no_longer_used`, `test_edited_frontmatter_is_detected_and_legacy_notes_still_verify` |
| Hive routes private data to a model | `test_hive_has_no_network_code`, `test_cli_hive_skill_never_installs_by_default`, `test_offload_small_large_purge_and_guard`, `test_secrets_in_queries_are_not_stored` |
| A malicious skill | `test_skills_are_audited_before_they_are_served`, `test_skill_02_rust_audit_safety_trojan_and_injection` |
| Path traversal or query injection | `test_names_do_not_lead_out_of_your_folders`, `test_links_are_not_followed`, `test_search_syntax_in_a_query_is_plain_text` |
| Network exposure | `test_hive_has_no_network_code`, `test_mcp_tools_change_no_file_of_yours` |
| Silent amnesia | `test_missing_vault_fails_loudly_and_creates_nothing`, `test_unreadable_config_is_fatal_and_status_names_the_source` |
| A forged lesson source | `test_unsourced_add_is_rejected_and_nothing_is_applied`, `test_invented_and_uppercase_shas_are_refused`, `test_commit_of_an_unrelated_repo_is_refused` |
| A secret auto-committed | `test_snapshot_commits_only_given_paths`, `test_notes_that_are_not_utf8_are_refused`, `test_real_secrets_are_found_and_look_alikes_are_not` |
