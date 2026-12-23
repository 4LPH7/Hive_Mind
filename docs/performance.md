# Speed and search quality

## Speed

Measured in December 2026 on a Linux cloud machine with 4 CPUs: 20,000 made-up notes and a
code graph with 300,000 symbols and 1 million links, through one MCP server, with a pause before each call as in real use.

| Call | Time |
|---|---|
| First search, builds the index | 3 s (one-time) |
| `hive_search` | 0.1 s |
| `hive_context` with a task | 0.1 s |
| First `hive_graph`, reads the 142 MB graph | 5 s |
| `hive_graph` | 0.04 s |
| `hive_graph`, a symbol with 10,000 links | 0.2 s |

Repeat it on your machine with [`tools/bench_scale.py`](../tools/bench_scale.py). Expect more on Windows, which takes about
3 s just to list that many files. On typical graphs (1-4k nodes) a graph load takes tens of milliseconds. These are
reference measurements, not guarantees; see [Setup](setup.md#large-and-messy-projects) for the limits.

## Search quality

The tests ask [50 questions](../tests/fixtures/eval_fixture.json) about [48 made-up notes](../tests/fixtures/eval_vault). A
right note is among the first 5 results for 47 of them, and for 49 when the agent adds rewordings, as `hive_search` tells
it to. These are the results of the first run: the questions were written before it, and the misses stay in. The weak spot
is a question that uses none of the note's words. The set guards against getting worse. It does not compare Hive with
other tools.

```sh
hive --vault tests/fixtures/eval_vault --db target/eval.sqlite eval tests/fixtures/eval_fixture.json --multi
```
