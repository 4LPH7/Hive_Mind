---
type: adr
project: parcel
agent: claude
status: active
updated: 2026-01-20
source: synthetic fixture
---
# 0001 Keep carrier answers for 10 minutes

## Decision
Answers of the carriers stay in Redis for 10 minutes.

## Why
Carriers charge per request, and three shops often ask about the same parcel.
