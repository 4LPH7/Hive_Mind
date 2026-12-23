---
type: project-memory
project: lantern
agent: claude
status: active
updated: 2026-04-28
source: synthetic fixture
---
# lantern

## What it is
A small program that turns a folder of Markdown files into a blog.

## Current status
Version 0.9 builds 600 posts in 2 seconds.

## How to run
`go run . build ./example` writes the site to `public/`. `go run . serve` reloads on every change.

## Open problems
Footnotes with the same number on one overview page jump to the wrong post.

## Next steps
Search without a server.
