---
type: adr
project: greenhouse
agent: claude
status: active
updated: 2026-02-03
source: synthetic fixture
---
# 0001 TimescaleDB for sensor readings

## Decision
Keep the readings in a TimescaleDB hypertable next to the user tables. No separate InfluxDB.

## Why
One database to back up, and the charts join readings with the names of the beds. The team knows SQL.
