---
type: note
project: lantern
agent: user
status: active
updated: 2026-04-28
source: synthetic fixture
---
# Releasing a version

Update `CHANGELOG`, tag the commit, push the tag. The pipeline builds for three systems and signs the files. Then change the
version in the Homebrew formula by hand and tell the list.
