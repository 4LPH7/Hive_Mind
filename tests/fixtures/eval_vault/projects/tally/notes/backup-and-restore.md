---
type: note
project: tally
agent: user
status: active
updated: 2026-04-01
source: synthetic fixture
---
# Backups

`pg_dump` runs at 03:15 and copies the file to the storage box. The last 30 days are kept.

To bring one back: stop the app, `createdb tally_new`, `pg_restore -d tally_new <file>`, change `DATABASE_URL`, start the
app. Tried on 1 April, it took 9 minutes.
