"""Local bridges for the agent-led Untangle workflow. Run from the project root."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys

home = Path.home() / ".local/share/untangle"
plugin = home / "Understand-Anything/understand-anything-plugin"
caldo = home / "caldo/skills/untangle-codebase/SKILL.md"
understand = plugin / "skills/understand/SKILL.md"
cli = home / "node_modules/@colbymchenry/codegraph/npm-shim.js"


def codegraph(*args):
    subprocess.run(["node", str(cli), *args], check=True,
                   env={**os.environ, "CODEGRAPH_TELEMETRY": "0"})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=["check", "caldo", "understand", "map", "query"])
    parser.add_argument("symbol", nargs="?")
    args = parser.parse_args()
    sys.stdout.reconfigure(encoding="utf-8")
    if args.stage in ("caldo", "understand"):
        path = caldo if args.stage == "caldo" else understand
        print(path.read_text(encoding="utf-8"))
        return
    if args.stage == "query":
        if not args.symbol or args.symbol.startswith("-"):
            parser.error("provide a symbol")
        codegraph("query", args.symbol, "--limit", "10", "--json")
        return
    root = Path.cwd().resolve()
    if root in (Path.home(), Path(root.anchor)) or not (root / ".git").exists():
        sys.exit("Run from the target Git worktree root.")
    if args.stage == "check":
        for path in (caldo, understand, plugin / "packages/core/dist/index.js", cli):
            if not path.is_file():
                sys.exit(f"Missing {path}. See setup instructions.")
        print(f"PROJECT_ROOT={root}\nPLUGIN_ROOT={plugin}\nSKILL_DIR={understand.parent}", flush=True)
        codegraph("--version")
        return
    folder = Path(".understand-anything") if Path(".understand-anything").is_dir() else Path(".ua")
    graph = json.loads((folder / "knowledge-graph.json").read_text(encoding="utf-8"))
    if not isinstance(graph.get("nodes"), list) or not graph["nodes"] or not isinstance(graph.get("edges"), list):
        sys.exit("Missing or invalid Understand Anything graph. Finish analysis first.")
    print(f"{folder}: {len(graph['nodes'])} nodes, {len(graph['edges'])} edges", flush=True)
    if Path(".codegraph").is_dir():
        codegraph("sync")
    else:
        codegraph("init", "--local-only")
    codegraph("status", "--json", "--strict")


if __name__ == "__main__":
    main()
