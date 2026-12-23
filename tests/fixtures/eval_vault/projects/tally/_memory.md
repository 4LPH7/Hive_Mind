---
type: project-memory
project: tally
agent: claude
status: active
updated: 2026-05-05
source: synthetic fixture
---
# tally

## What it is
Invoices and payment reminders for a small bicycle workshop.

## Current status
Invoices, credit notes and reminders are in use. The accountant gets a monthly export.

## How to run
`uv run manage.py runserver`, with test data from `uv run manage.py seed`.

## Open problems
Some Polish letters print as empty boxes in the PDF.

## Next steps
Let customers pay with a QR code.
