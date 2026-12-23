---
type: note
project: parcel
agent: claude
status: active
updated: 2026-03-05
source: synthetic fixture
---
# When a shop does not answer

The worker tries again after 1, 5 and 25 minutes, then every hour. After 24 hours it gives up and moves the row to
`webhook_failures`. `parcel replay <shop>` sends those again once the shop is back.
