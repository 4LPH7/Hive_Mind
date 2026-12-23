---
type: adr
project: greenhouse
agent: claude
status: active
updated: 2026-03-20
source: synthetic fixture
---
# 0003 Polling, not websockets

## Decision
The page asks for new values every 30 seconds.

## Why
The router at the garden cuts idle connections after a minute. All browsers then reconnected at once and the API fell over.
