---
type: adr
project: tally
agent: claude
status: active
updated: 2026-01-12
source: synthetic fixture
---
# 0001 Amounts are whole cents

## Decision
Every amount is an integer number of cents. Formatting happens in the templates.

## Why
With floats an invoice with three lines was one cent off, and the bank rejected the payment.
