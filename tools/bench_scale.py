"""Time hive on a big made-up vault and code graph, through one MCP server, as a client runs it.

    cargo build --release --locked
    python tools/bench_scale.py target/release/hive

Prints the table in docs/performance.md. Everything is generated from a fixed seed in a temp folder, about 200 MB, and removed at
the end. Takes about a minute. Stdlib only.
"""

import argparse
import json
import os
import platform
import random
import statistics
import subprocess
import tempfile
import time
from pathlib import Path


def words(rng, vocabulary, n):
    """`n` words, a few of them very common and most of them rare, as in real text."""
    return " ".join(vocabulary[int(len(vocabulary) * rng.random() ** 3)] for _ in range(n))


def make_vault(root, notes, rng, vocabulary):
    for i in range(notes):
        project = f"p{i % (notes // 100)}"
        folder = root / "projects" / project
        kind, name = "note", folder / "notes" / f"n{i}.md"
        if i < notes // 100:
            kind, name = "project-memory", folder / "_memory.md"
        elif i % 25 == 0:
            kind, name = "adr", folder / "adrs" / f"{i:05}-decision.md"
        name.parent.mkdir(parents=True, exist_ok=True)
        head = f"type: {kind}\nproject: {project}\nagent: user\nstatus: active\nupdated: 2026-12-01\nsource: made up"
        parts = [f"## {words(rng, vocabulary, 3)}\n\n{words(rng, vocabulary, rng.randint(30, 90))}." for _ in range(4)]
        name.write_text(f"---\n{head}\n---\n# {words(rng, vocabulary, 5)}\n\n" + "\n\n".join(parts) + "\n")


def make_graph(repo, nodes, edges, rng, vocabulary):
    """A graphify graph with 20 hub symbols that take 1 edge in 5."""
    label = [f"{rng.choice(vocabulary)}_{rng.choice(vocabulary)}_{i}" for i in range(nodes)]
    label[:20] = [f"shared_hub_{i}" for i in range(20)]
    out = repo / "graphify-out"
    out.mkdir(parents=True)
    with open(out / "graph.json", "w") as f:
        f.write('{"nodes": [')
        for i in range(nodes):
            node = {"id": f"n{i}", "label": label[i], "file_type": "code", "source_location": f"L{i % 900 + 1}",
                    "source_file": f"packages/p{i % 400}/src/m{i % 7000}.ts", "community_name": f"c{i % 400}"}
            f.write((", " if i else "") + json.dumps(node))
        f.write('], "links": [')
        for i in range(edges):
            target = rng.randrange(20) if i % 5 == 0 else rng.randrange(nodes)
            link = {"source": f"n{rng.randrange(nodes)}", "target": f"n{target}",
                    "relation": rng.choice(["calls", "imports", "references"]), "confidence_score": 1.0}
            f.write((", " if i else "") + json.dumps(link))
        f.write('], "built_at_commit": "0000000"}')
    return label, (out / "graph.json").stat().st_size


class Server:
    """`hive serve` with one call at a time over stdin and stdout."""

    def __init__(self, hive, env):
        self.process = subprocess.Popen([hive, "serve"], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        self.id = 0

    def seconds(self, tool, **arguments):
        self.id += 1
        call = {"jsonrpc": "2.0", "id": self.id, "method": "tools/call", "params": {"name": tool, "arguments": arguments}}
        start = time.perf_counter()
        self.process.stdin.write(json.dumps(call).encode() + b"\n")
        self.process.stdin.flush()
        reply = json.loads(self.process.stdout.readline())
        took = time.perf_counter() - start
        if "result" not in reply or reply["result"].get("isError"):
            raise SystemExit(f"{tool} failed: {reply}")
        return took

    def memory_mb(self):
        try:
            rss = subprocess.run(["ps", "-o", "rss=", "-p", str(self.process.pid)], capture_output=True, text=True).stdout
            return int(rss) / 1024
        except (OSError, ValueError):
            return None  # no `ps` on Windows


def shown(times):
    unit = (lambda s: f"{s * 1000:.0f} ms") if max(times) < 1 else (lambda s: f"{s:.1f} s")
    return unit(times[0]) if len(times) == 1 else f"{unit(statistics.median(times))} (slowest {unit(max(times))})"


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument("hive", type=lambda p: str(Path(p).resolve()))
    cli.add_argument("--notes", type=int, default=20_000)
    cli.add_argument("--nodes", type=int, default=300_000)
    cli.add_argument("--edges", type=int, default=1_000_000)
    cli.add_argument("--pause", type=float, default=2.5,
                     help="seconds before each call, so that hive looks for changed notes again. It does so after 2 s, or "
                     "after 10 times what the last look took: about 30 s on Windows with 20,000 notes")
    args = cli.parse_args()
    rng = random.Random(7)
    vocabulary = ["".join(rng.choice("bcdfglmnprstv") + rng.choice("aeiou") for _ in range(rng.randint(2, 4)))
                  for _ in range(12_000)]
    with tempfile.TemporaryDirectory() as tmp:
        tmp = Path(tmp)
        make_vault(tmp / "vault", args.notes, rng, vocabulary)
        label, size = make_graph(tmp / "projects" / "p0", args.nodes, args.edges, rng, vocabulary)
        env = {k: v for k, v in os.environ.items() if not k.startswith("HIVE_")}
        env.update(HIVE_VAULT=str(tmp / "vault"), HIVE_PROJECTS=str(tmp / "projects"), HIVE_DB=str(tmp / "hive.sqlite"),
                   HIVE_LEDGER=str(tmp / "ledger.jsonl"), HIVE_ARTIFACTS=str(tmp / "artifacts"))
        ask = lambda: words(rng, vocabulary, 3)
        project = lambda: f"p{rng.randrange(1, args.notes // 100)}"
        server = Server(args.hive, env)

        def calls(tool, **arguments):
            """5 calls with a pause before each, as agents make them: without it hive skips the look for changed notes."""
            times = []
            for _ in range(5):
                time.sleep(args.pause)
                times.append(server.seconds(tool, **{name: make() for name, make in arguments.items()}))
            return times

        rows = [("First search, builds the index", [server.seconds("hive_search", query=ask())]),
                ("`hive_search`", calls("hive_search", query=ask, project=project)),
                ("`hive_context` with a task", calls("hive_context", project=project, task=ask))]
        before = server.memory_mb()
        symbol = lambda: rng.choice(label[20:])
        rows += [("First `hive_graph`, reads the graph", [server.seconds("hive_graph", repo="p0", query=symbol())]),
                 ("`hive_graph`", calls("hive_graph", repo=lambda: "p0", query=symbol)),
                 (f"`hive_graph`, a symbol with {args.edges // 100:,} links",
                  calls("hive_graph", repo=lambda: "p0", query=lambda: "shared_hub_3"))]
        after = server.memory_mb()
        server.process.stdin.close()
        server.process.wait()
        version = subprocess.run([args.hive, "--version"], capture_output=True, text=True).stdout.strip()
    print(f"{version}, {platform.system()} {platform.machine()}, {os.cpu_count()} CPUs: "
          f"{args.notes:,} notes, {args.nodes:,} nodes, {args.edges:,} edges ({size / 1e6:.0f} MB graph)\n")
    print("| Call | Time |\n|---|---|")
    for name, times in rows:
        print(f"| {name} | {shown(times)} |")
    if before and after:
        print(f"| Memory of the server, before and after reading the graph | {before:.0f} MB, {after:.0f} MB |")


if __name__ == "__main__":
    main()
