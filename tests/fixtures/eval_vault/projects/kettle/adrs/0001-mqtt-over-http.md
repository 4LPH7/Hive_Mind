---
type: adr
project: kettle
agent: claude
status: active
updated: 2026-01-01
source: synthetic fixture
---
# 0001 MQTT over HTTP polling

## Decision
Publish temperature readings with MQTT instead of serving an HTTP endpoint that clients poll.

## Why
Polling every second drained the battery of the handheld display.
