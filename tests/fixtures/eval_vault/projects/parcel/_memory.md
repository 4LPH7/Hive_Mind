---
type: project-memory
project: parcel
agent: claude
status: active
updated: 2026-05-04
source: synthetic fixture
---
# parcel

## What it is
A service that asks five carriers where a parcel is and gives web shops one answer in one format.

## Current status
All five carriers work. Shops get a webhook when a parcel changes state.

## How to run
`cargo run -- --config dev.toml` needs Redis and Postgres from `docker compose up`.

## Open problems
Carrier C answers with 429 after 60 requests a minute.

## Next steps
Show shops how old an answer is.
