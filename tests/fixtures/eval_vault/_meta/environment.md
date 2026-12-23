---
type: note
project: all
agent: user
status: active
updated: 2026-04-20
source: synthetic fixture
---
# Machines and tools

- Production is one server in Helsinki, reached with `ssh harbour`. All services run under systemd.
- Certificates renew by themselves with Caddy.
- Postgres 17 and Redis 8 run on the same machine. Logs go to journald and are kept for 14 days.
- Passwords are in the shared password manager, in the folder "Workshop".
