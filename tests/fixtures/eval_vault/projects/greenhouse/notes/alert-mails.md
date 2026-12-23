---
type: note
project: greenhouse
agent: claude
status: active
updated: 2026-04-18
source: synthetic fixture
---
# Dry bed mails

A mail goes out when a bed stays under its limit for 2 hours. Each box sends at most one every 6 hours, and none between
22:00 and 06:00. The texts are in `mails/`. The Postmark key is in the password manager under "greenhouse mail".
