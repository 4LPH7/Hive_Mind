---
type: project-memory
project: greenhouse
agent: claude
status: active
updated: 2026-05-06
source: synthetic fixture
---
# greenhouse

## What it is
A web dashboard that charts soil moisture, light and air temperature from 14 sensor boxes in a community garden.

## Current status
Charts load from hourly averages. Mails go out when a bed gets too dry.

## How to run
`pnpm dev` starts the API on port 4310 and the page on 4311. `pnpm test` runs everything.

## Open problems
Box 9 reports moisture above 100 percent after heavy rain.

## Next steps
CSV export for one box and one month.
