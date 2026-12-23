---
type: adr
project: parcel
agent: claude
status: active
updated: 2026-02-11
source: synthetic fixture
---
# 0002 An outbox for webhooks

## Decision
A state change writes a row to the `outbox` table in the same transaction. A worker delivers the rows.

## Why
Events were lost when a shop was unreachable and we restarted the service in the meantime.
