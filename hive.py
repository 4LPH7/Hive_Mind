"""Launcher for the hive engine. The engine is the native Rust binary; this file exists so existing configs
(`python -I hive.py serve`, `python hive.py status`) keep working. Build it once with `cargo build --release`.
Lookup: HIVE_BIN, then target/release/hive(.exe) in this repo, then `hive` on PATH."""
import os
import shutil
import subprocess
import sys
from pathlib import Path


def find_binary():
    if os.environ.get("HIVE_BIN"):
        # an explicit choice that is missing must fail, never fall through to another hive
        if not Path(os.environ["HIVE_BIN"]).is_file():
            sys.stderr.write(f"hive: HIVE_BIN={os.environ['HIVE_BIN']} is not a file\n")
            sys.exit(127)
        return os.environ["HIVE_BIN"]
    here = Path(__file__).resolve().parent
    for name in ("hive.exe", "hive"):
        candidate = here / "target" / "release" / name
        if candidate.is_file():
            return str(candidate)
    # PATHEXT can select this launcher (hive.py) ahead of the native executable.
    return shutil.which("hive.exe" if os.name == "nt" else "hive")


def run(argv):
    exe = find_binary()
    if not exe:
        sys.stderr.write("hive: native binary not found; run `cargo build --release` in the repo\n")
        return 127
    return subprocess.call([exe, *argv])


if __name__ == "__main__":
    sys.exit(run(sys.argv[1:]))
