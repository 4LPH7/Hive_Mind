---
type: note
agent: user
status: active
updated: 2026-01-01
source: synthetic fixture
---
# Global playbook

- [gen-00001] When the kettle daemon refuses to start with "port already bound", stop the old
  daemon process first; the stale socket file blocks the restart.
- [gen-00002] Rotate the teapot logs weekly so the disk does not fill up.
