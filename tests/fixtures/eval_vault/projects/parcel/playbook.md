---
type: note
project: parcel
agent: user
status: active
updated: 2026-05-04
source: synthetic fixture
---
# parcel playbook

- [par-00001] Set `RUST_LOG=parcel=debug` to see the raw answer of a carrier. Never paste one into a ticket, it holds
  addresses.
- [par-00002] `sqlx prepare` must run after every query change, or the build in CI fails without a database.
