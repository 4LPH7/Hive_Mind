---
type: adr
project: tally
agent: claude
status: active
updated: 2026-02-17
source: synthetic fixture
---
# 0002 WeasyPrint makes the PDFs

## Decision
Render invoices with WeasyPrint instead of headless Chrome.

## Why
The server has 1 GB of memory. Chrome was killed whenever two invoices were printed at once.
