---
type: note
project: parcel
agent: claude
status: active
updated: 2026-04-10
source: synthetic fixture
---
# Load test, April

k6 with 400 requests a second for 10 minutes: 95 percent under 120 ms. Before that it was 900 ms, because every request to
carrier B opened a new TLS connection. The client now reuses connections.
