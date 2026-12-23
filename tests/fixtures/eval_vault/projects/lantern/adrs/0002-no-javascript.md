---
type: adr
project: lantern
agent: claude
status: active
updated: 2026-02-09
source: synthetic fixture
---
# 0002 No JavaScript unless a post asks for it

## Decision
Pages ship without scripts. A post can add one with `script = "demo.js"`.

## Why
Readers on old phones waited longer for the scripts than for the text.
