---
type: adr
project: teapot
agent: claude
status: active
updated: 2026-01-01
source: synthetic fixture
---
# 0001 SQLite for recipes

## Decision
Store brew recipes in an embedded SQLite file rather than a hosted Postgres server.

## Why
The app must work offline in the garden shed.
