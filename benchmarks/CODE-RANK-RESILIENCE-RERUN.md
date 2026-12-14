# Code ranking after the resilience fixes

Across Django, ripgrep, and Redux Toolkit, warm `--rank code` put the
intended declaration first in 75.0–79.2% of searches and added
1.07–1.35 ms at the median across two reruns. Cold code ranking added
18.94–49.15 ms. Each rerun timed 9,072 local searches on the existing
declaration corpora.

## Accuracy and latency

| Workload | Mode | Intended definition first | Any labeled definition first | Wall time p50 / p95 | Paired added time p50 / p95 |
|---|---|---:|---:|---:|---:|
| Django | Plain BM25 | 42 / 1,008 (4.2%) | 126 / 1,008 | 4.54 / 8.08 ms | — |
| Django | Cold code rank | 756 / 1,008 (75.0%) | 1,008 / 1,008 | 23.55 / 55.96 ms | +18.94 / +50.87 ms |
| Django | Warm code rank | 756 / 1,008 (75.0%) | 1,008 / 1,008 | 5.68 / 11.34 ms | +1.15 / +3.70 ms |
| ripgrep | Plain BM25 | 126 / 1,008 (12.5%) | 210 / 1,008 | 4.23 / 5.50 ms | — |
| ripgrep | Cold code rank | 755 / 1,008 (74.9%) | 1,007 / 1,008 | 40.23 / 59.69 ms | +35.58 / +55.23 ms |
| ripgrep | Warm code rank | 756 / 1,008 (75.0%) | 1,008 / 1,008 | 5.68 / 8.96 ms | +1.32 / +4.20 ms |
| Redux Toolkit | Plain BM25 | 210 / 1,008 (20.8%) | 336 / 1,008 | 4.30 / 5.50 ms | — |
| Redux Toolkit | Cold code rank | 793 / 1,008 (78.7%) | 1,002 / 1,008 | 53.45 / 64.92 ms | +49.15 / +59.91 ms |
| Redux Toolkit | Warm code rank | 798 / 1,008 (79.2%) | 1,008 / 1,008 | 5.51 / 7.81 ms | +1.08 / +3.00 ms |

The intended definition is the target file and line recorded in the corpus.
The broader count also accepts labeled alternatives such as a same-name
declaration or signature. Warm ranking returned the intended definition
first in all 672 unique-name runs per repository. For ambiguous names, the
warm counts were 84 of 336 on Django, 84 of 336 on ripgrep, and 126 of 336
on Redux Toolkit.

## Cache behavior

| Workload | Lexical index build | Syntax warm-up over existing index | Cold parses | Warm cache hits | Budget flag, cold / warm | Identical cold and warm rows |
|---|---:|---:|---:|---:|---:|---:|
| Django | 20.35 s | 4.70 s for 2,865 records | 7,606 | 7,770 | 261 / 210 | 1,007 / 1,008 |
| ripgrep | 0.87 s | 0.36 s for 98 records | 5,354 | 6,552 | 375 / 168 | 1,002 / 1,008 |
| Redux Toolkit | 2.21 s | 0.64 s for 668 records | 5,624 | 7,980 | 471 / 168 | 883 / 1,008 |

The cold arm recorded zero syntax-cache hits. The warm arm recorded zero
parses. Every pair with different result rows reached a verification
budget in at least one arm. The flag covers limits of 16 files, 512 KiB,
and 50 ms. Warm ranking saved a paired median of 17.70 ms on Django,
34.43 ms on ripgrep, and 47.44 ms on Redux Toolkit compared with cold
ranking.

## Comparison with the prior run

| Workload | Cold intended first, prior to rerun | Warm intended first, prior to rerun | Warm median added time, prior to rerun |
|---|---:|---:|---:|
| Django | 755 → 756 | 756 → 756 | +1.29 → +1.15 ms |
| ripgrep | 755 → 755 | 756 → 756 | +1.51 → +1.32 ms |
| Redux Toolkit | 776 → 793 | 798 → 798 | +1.17 → +1.08 ms |

Each arm contained 1,008 searches. All three warm arms reproduced their
previous first-hit counts. Cold counts are sensitive to the time budget.
These are repeated measurements of fixed queries, so timing differences
also reflect the conditions of each run.

## Method and reproduction

The December 12, 2026 rerun used a Linux x86-64 container on Docker
Desktop. Rust 1.96.0 built the `ig 2.5.1` release binary from the feature
working tree based on `89a8382`. Binary SHA-256 was
`09ecc6605c03ac550c2d35fbc28b40676828f94089dbd1bdf1b190e57e5ba53a`.

| Workload | Pinned commit | Search scope |
|---|---|---|
| Django | `9e7cc2b628fe8fd3895986af9b7fc9525034c1b0` | `django/` |
| ripgrep | `4649aa9700619f94cf9c66876e9549d83420e16c` | `crates/` |
| Redux Toolkit | `ac26766267f663d7d8251008a2e5f8b3166396ff` | `packages/toolkit/src/` |

The same 24 queries per repository ran 42 times in each mode. Every
search used `-F -w --top 5 --json --stats` and the two code-ranking
arms added `--rank code`. The runner shuffled queries with seed 521
and rotated the six mode orders. All searches used a ready lexical
index. The warm arm used a copy of that index after
`ig watch . --once --syntax-cache`. Preflight warmed filesystem pages,
and no watcher ran during timing.

Wall time includes process launch and JSON capture. Paired added time
subtracts the plain run for the same query and round. Index build and
syntax warm-up appear separately in the cache table. The corpora measure
definition lookup, including same-name cases.

Use the [benchmark runner](python_code_rank.py) and the checkout and
reproduction commands in the [Django benchmark](DJANGO-CODE-RANK.md) and
the [ripgrep and Redux Toolkit benchmarks](RUST-TYPESCRIPT-CODE-RANK.md).
The local raw outputs for this rerun are `target/benchmarks/django-code-rank-recheck.json`,
`target/benchmarks/ripgrep-code-rank-recheck.json`, and
`target/benchmarks/redux-toolkit-code-rank-recheck.json`.

## Repeat run and one-shot watcher

A second run used the same release binary, pinned checkouts, corpora, and
42-round schedule. All 9,072 searches used the lexical index. Each plain
and warm ranked response also matched the corresponding original benchmark
response digest, excluding statistics.

| Workload | Plain / cold / warm intended first | Plain / cold / warm p50 wall time | Cold / warm paired p50 added time |
|---|---:|---:|---:|
| Django | 42 / 750 / 756 of 1,008 each | 4.84 / 26.70 / 6.03 ms | +19.71 / +1.07 ms |
| ripgrep | 126 / 756 / 756 of 1,008 each | 4.24 / 40.41 / 5.66 ms | +36.21 / +1.35 ms |
| Redux Toolkit | 210 / 798 / 798 of 1,008 each | 4.15 / 52.95 / 5.26 ms | +48.54 / +1.08 ms |

Django's paired warm p95 overhead was 18.18 ms in the repeat, compared
with 3.70 ms in the first rerun. Plain search p95 also varied, from 8.08 ms
to 28.60 ms. The two runs show stable warm results and variation in tail
latency.

The [one-shot watcher harness](python_syntax_watch_once.py) also ran with
five initial-population pairs and ten unchanged-scan pairs per repository.
Both arms started with the same ready lexical index. The values are the
median paired additions over lexical-only `watch --once`.

| Workload | Syntax records | Initial population | Unchanged scan |
|---|---:|---:|---:|
| Django | 2,865 | 3.41 s | 256.27 ms |
| ripgrep | 98 | 353.34 ms | 16.65 ms |
| Redux Toolkit | 668 | 575.83 ms | 50.44 ms |

The repeat search and watcher JSON files are in `target/benchmarks/2026-12-12/`.

## Regression verification

The full Linux Rust suite passed with 787 passing, zero failing, and
three existing tests ignored. It covered JSON control
characters in ordinary and ranked hits, indexed and live TypeScript alias
parity, skipping an unreadable source as an unprivileged user, and lexical
publication during the foreground syntax retry delay. All four behaviors
also passed spot checks against the release executable used for timing.
[JSON regression](../tests/python_code_rank.rs) · [TypeScript filter regression](../tests/typescript_type_search.rs) · [Watcher regressions](../tests/syntax_watch.rs)

## Review fixes rerun

The December 12, 2026 follow-up used the same pinned commits, 24 queries
per repository, 42 rounds, and Linux Docker setup. Rust 1.96.0 built
`ig 2.5.1` with SHA-256
`82adaf3f71eb0ec2ae0fc5e4a53a17cd49445f6828baeba1df46e17320030953`.
All 9,072 searches used a ready lexical index. Every warm query parsed
zero files and every cold query reported zero syntax cache hits.

### Search accuracy and latency

| Workload | Mode | Intended first | Any labeled definition first | Wall time p50 / p95 | Paired added time p50 / p95 |
|---|---|---:|---:|---:|---:|
| Django | Plain | 42 / 1,008 | 126 / 1,008 | 4.95 / 8.84 ms | — |
| Django | Cold | 753 / 1,008 | 1,003 / 1,008 | 24.89 / 56.53 ms | +19.55 / +51.18 ms |
| Django | Warm | 756 / 1,008 | 1,008 / 1,008 | 6.10 / 10.91 ms | +1.19 / +3.76 ms |
| ripgrep | Plain | 126 / 1,008 | 210 / 1,008 | 4.86 / 6.87 ms | — |
| ripgrep | Cold | 714 / 1,008 | 966 / 1,008 | 45.24 / 61.54 ms | +40.48 / +56.36 ms |
| ripgrep | Warm | 714 / 1,008 | 966 / 1,008 | 6.48 / 10.55 ms | +1.51 / +4.65 ms |
| Redux Toolkit | Plain | 210 / 1,008 | 336 / 1,008 | 4.84 / 6.32 ms | — |
| Redux Toolkit | Cold | 923 / 1,008 | 1,007 / 1,008 | 54.89 / 68.03 ms | +49.82 / +61.61 ms |
| Redux Toolkit | Warm | 924 / 1,008 | 1,008 / 1,008 | 6.09 / 8.38 ms | +1.21 / +3.29 ms |

Redux Toolkit gained 126 intended-first warm hits. The implementations
of `createAction`, `createEntityAdapter`, and `getInitialState` each moved
ahead of their overload signatures in all 42 rounds. For `createAction`,
both cold and warm runs now put line 260 first. The preceding rerun put
the signature at line 236 first.

Ripgrep lost 42 intended-first warm hits on the ambiguous query
`matches`. The newly captured `macro_rules! matches` at
`crates/globset/src/glob.rs:1075` ranks first, with the intended
`GlobSet::matches` method in the second file. The fixed corpus predates
macro capture, so it also counts that macro as outside the labeled
alternatives. All 16 unique-name queries on each repository still put
the intended definition first in all 42 warm rounds.

### One-shot watcher overhead

The watcher harness ran five initial-population pairs and ten
unchanged-scan pairs per repository. Each pair started from the same
ready lexical index. The harness now selects the cache project directory
alongside its lock file. Worktree and cache files used the Linux filesystem.

| Workload | Syntax records | Initial added p50 / p95 | Unchanged added p50 / p95 |
|---|---:|---:|---:|
| Django | 2,865 | 3,672.72 / 3,898.70 ms | 277.03 / 382.65 ms |
| ripgrep | 98 | 399.87 / 654.99 ms | 15.12 / 23.73 ms |
| Redux Toolkit | 668 | 627.46 / 637.91 ms | 47.53 / 53.42 ms |

### Verification

`pwsh -NoProfile -File ./scripts/test-python.ps1 -Full` passed 794 tests
with three existing ignores. The new regressions cover incremental watch
recovery from unreadable files, indexed and live glob and type agreement,
JSON control characters in navigation, cache eviction during publication,
TypeScript overload ranking, and Rust constants, statics, and macros.
The six raw reports are in `target/benchmarks/2026-12-12-review-fixes/`.
