@echo off
rem Windows twin of hooks/pre-commit: runs `hive pre-commit`; see that file for the other hooks.
python hive.py pre-commit %*
