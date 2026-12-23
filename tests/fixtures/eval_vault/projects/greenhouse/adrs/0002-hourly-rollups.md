---
type: adr
project: greenhouse
agent: claude
status: active
updated: 2026-03-02
source: synthetic fixture
---
# 0002 Hourly rollups

## Decision
A continuous aggregate stores one average per box and hour. Raw rows are dropped after 90 days.

## Why
The chart of a whole season read 11 million rows and took 40 seconds.
