---
type: adr
project: tally
agent: claude
status: active
updated: 2026-03-09
source: synthetic fixture
---
# 0003 Invoice numbers without gaps

## Decision
The next number comes from a counter row that is locked while the invoice is saved.

## Why
The tax office wants consecutive numbers. A database sequence skips one when a transaction fails.
