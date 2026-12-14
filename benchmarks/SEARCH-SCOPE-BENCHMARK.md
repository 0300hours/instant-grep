# Search scope and watcher verification

The December 13, 2026 rerun used the same five pinned checkouts and corpora
as the preceding ranking benchmarks. A Rust 1.96.0 Linux release build
produced the `ig 2.5.1` binary with SHA-256
`3e53eb154261a595f3e290c873d3eed5b0587a99db565a1892903b5c74a83656`.
[Django, ripgrep, and Redux Toolkit baselines](CODE-RANK-RESILIENCE-RERUN.md) ·
[Preact and Cobra baselines](JAVASCRIPT-GO-CODE-RANK.md)

## Code ranking

Each workload used 24 queries and 42 rounds per mode. Every one of the
15,120 timed searches used a ready lexical index. The 5,040 cold searches
reported zero cache hits, and the 5,040 warm searches parsed zero files.
The paired added times subtract the plain search for the same query and
round.

| Workload | Intended first, plain / cold / warm, out of 1,008 each | Cold added p50 / p95 | Warm added p50 / p95 |
|---|---:|---:|---:|
| Django | 42 / 756 / 756 | +18.54 / +50.71 ms | +1.11 / +3.53 ms |
| ripgrep | 126 / 712 / 714 | +40.05 / +55.92 ms | +1.59 / +4.87 ms |
| Redux Toolkit | 210 / 920 / 924 | +51.44 / +69.12 ms | +1.42 / +3.75 ms |
| Preact | 336 / 840 / 840 | +23.80 / +51.27 ms | +0.71 / +2.83 ms |
| Cobra | 84 / 840 / 840 | +32.53 / +53.42 ms | +0.98 / +3.04 ms |

All warm intended-first hits had verified definition metadata. The
corresponding cold verified counts were 756, 712, 888, 840, and 840.
Cold and warm result rows matched in 1,008, 982, 777, 1,004, and 1,008
pairs respectively. Every difference reached the verification budget in
at least one arm.

All 5,040 plain responses matched the latest baseline rows byte for byte,
excluding statistics. Warm output matched in 5,039 of 5,040 runs.
The only change was a Cobra `Find` observation that had reached the
budget in the prior run and now verified the intended declaration.
Preact's `ProfilerDemo` and Redux Toolkit's `createAction` verified the
intended definition in all 42 rounds of both ranked modes.

## One-shot watcher

Both arms started from the same ready lexical index. The table reports
paired time added by `--syntax-cache` over lexical-only `watch --once`,
with five initial-creation pairs and ten unchanged-scan pairs per repo.
The in-project cache feedback loop is covered by the watcher regression.

| Workload | Syntax records | Initial added p50 / p95 | Unchanged added p50 / p95 |
|---|---:|---:|---:|
| Django | 2,865 | 3,941.52 / 4,121.78 ms | 255.31 / 266.98 ms |
| ripgrep | 98 | 333.10 / 351.31 ms | 14.63 / 15.17 ms |
| Redux Toolkit | 668 | 620.90 / 705.17 ms | 44.14 / 47.99 ms |
| Preact | 244 | 416.41 / 441.39 ms | 17.02 / 17.79 ms |
| Cobra | 36 | 111.59 / 112.10 ms | 5.03 / 8.66 ms |

## Regression checks

The full Linux suite passed 805 tests with three existing ignores. The
regressions cover invalid paths, unions of directories and explicit files,
index coverage and ignore overrides, indexed cache artifact removal,
watcher idle behavior and publication, partial JSX recovery, and Unicode
and JavaScript identifier boundaries.
[Search scope](../tests/search_scope.rs) · [Watcher](../tests/syntax_watch.rs) ·
[JSX recovery](../tests/javascript_syntax.rs) · [Identifier boundaries](../tests/search_words.rs)

The ten raw JSON reports in
`target/benchmarks/2026-12-13-search-scope-fixes/` include absolute latency,
per-query results, and configuration. Reproduce with
[`python_code_rank.py`](python_code_rank.py) and
[`python_syntax_watch_once.py`](python_syntax_watch_once.py).
