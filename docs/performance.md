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

### Other languages

A second set asks [120 questions](../tests/fixtures/eval_scripts.json) about 60 short notes in Japanese, Chinese, Korean,
Russian, Greek, Arabic, Hebrew, Hindi, Tamil and Thai, in other word forms than the notes have. The right note comes first
for 118 of them and is among the first 3 for all. Up to 2.15.1 it came first for 29, and 81 questions found nothing. With 6
notes per language this shows that search works there, not how well it ranks among thousands.

```sh
cargo test other_scripts -- --nocapture
```

Such notes take about twice as much room in the index as before, 5 to 6 times their own size. A question over 5,000
Japanese notes takes 0.1 s, a pasted page of 4,000 letters 0.5 s. A vault with only English notes gives the same results as
before. In one with both, an English note can drop a place: with these 60 notes added, 1 of the 50 questions above lost
its note from the first 5.
