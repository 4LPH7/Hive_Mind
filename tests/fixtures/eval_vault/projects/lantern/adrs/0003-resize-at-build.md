---
type: adr
project: lantern
agent: claude
status: active
updated: 2026-03-23
source: synthetic fixture
---
# 0003 Pictures are resized during the build

## Decision
The build writes three widths of every picture and keeps them in `.lantern-cache/`.

## Why
Resizing on request needs a server, and the site has to work from a plain file host.
