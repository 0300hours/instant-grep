# Rust and TypeScript code ranking on ripgrep and Redux Toolkit

With a warm syntax cache, `--rank code` put the intended definition first
in **75.0%** of ripgrep searches and **79.2%** of Redux Toolkit searches.
Compared with plain search, the median added time was **1.51 ms** on
ripgrep and **1.17 ms** on Redux Toolkit. Cold ranking added **37.53 ms**
and **49.39 ms**, respectively.

## Accuracy and latency

| Workload | Search mode | Intended definition first | Any labeled definition first | Latency p50 / p95 | Added vs. plain p50 / p95 |
|---|---|---:|---:|---:|---:|
| ripgrep | Plain BM25 | 126 / 1,008 (12.5%) | 210 / 1,008 (20.8%) | 4.54 / 6.62 ms | — |
| ripgrep | Cold `--rank code` | 755 / 1,008 (74.9%) | 1,007 / 1,008 (99.9%) | 42.42 / 60.55 ms | +37.53 / +55.47 ms |
| ripgrep | Warm `--rank code` | 756 / 1,008 (75.0%) | 1,008 / 1,008 (100%) | 6.15 / 10.15 ms | +1.51 / +4.85 ms |
| Redux Toolkit | Plain BM25 | 210 / 1,008 (20.8%) | 336 / 1,008 (33.3%) | 4.31 / 9.03 ms | — |
| Redux Toolkit | Cold `--rank code` | 776 / 1,008 (77.0%) | 984 / 1,008 (97.6%) | 54.27 / 73.09 ms | +49.39 / +66.10 ms |
| Redux Toolkit | Warm `--rank code` | 798 / 1,008 (79.2%) | 1,008 / 1,008 (100%) | 5.80 / 12.20 ms | +1.17 / +3.76 ms |

Added time is the difference between paired runs of the same query in the
same round. Warming the cache saved a median **35.89 ms** per ripgrep
query and **47.29 ms** per Redux Toolkit query against cold code ranking.

| Intended definition first | Plain BM25 | Cold code ranking | Warm code ranking |
|---|---:|---:|---:|
| ripgrep, 16 unique names | 126 / 672 | 671 / 672 | 672 / 672 |
| ripgrep, 8 ambiguous names | 0 / 336 | 84 / 336 | 84 / 336 |
| Redux Toolkit, 16 unique names | 126 / 672 | 650 / 672 | 672 / 672 |
| Redux Toolkit, 8 ambiguous names | 84 / 336 | 126 / 336 | 126 / 336 |

### TypeScript and TSX targets

The two subsets use the same search scope. The target file extension determines
the row in this table. The eight TSX targets include `ApiProvider` and
components or helpers from tracked tests.

| Target extension | Intended first, plain / cold / warm | Median wall time, plain / cold / warm | Paired median added, cold / warm |
|---|---:|---:|---:|
| `.ts` (16 queries) | 84 / 530 / 546 of 672 each | 4.42 / 54.46 / 6.17 ms | +49.44 / +1.51 ms |
| `.tsx` (8 queries) | 126 / 246 / 252 of 336 each | 4.04 / 53.32 / 4.70 ms | +48.81 / +0.66 ms |

For example, warm ranking found the `ApiProvider` declaration at
`packages/toolkit/src/query/react/ApiProvider.tsx:35` first on all 42 runs.
Plain search led with a test-file import. For the ambiguous `createAction`
query, both ranking modes led with the first signature at line 236. The
corpus targets the implementation at line 260, so that first hit counts as
a miss for the intended declaration and a hit for any labeled declaration.

### Cache and budget checks

| Workload | Cache population outside timing | Cold parses | Warm hits | Budget flag, cold / warm | Identical cold/warm rows |
|---|---:|---:|---:|---:|---:|
| ripgrep | 0.41 s for 98 records | 5,147 | 6,552 | 407 / 168 | 998 / 1,008 |
| Redux Toolkit | 0.69 s for 668 records | 5,294 | 7,980 | 509 / 168 | 861 / 1,008 |

Cold runs recorded zero syntax-cache hits. Warm runs recorded zero parses.
The budget flag covers the 16-file, 512 KiB, and 50 ms verification limits.
Budget-limited runs are included in all results.

## Per-query results

Each row shows intended first hits out of 42 runs for each mode. Numbers
in the timing column follow the same plain, cold, and warm order.

### ripgrep

| Query | Intended declaration | First hits | Median time (ms) | Added median, cold / warm (ms) |
|---|---|---:|---:|---:|
| `LowArgs` | `LowArgs` | 0 / 42 / 42 | 4.51 / 60.54 / 7.25 | +55.59 / +2.77 |
| `Searcher` | `Searcher` | 0 / 42 / 42 | 4.90 / 56.83 / 8.98 | +51.84 / +3.95 |
| `SearcherBuilder` | `SearcherBuilder` | 0 / 42 / 42 | 4.74 / 55.56 / 7.86 | +50.70 / +2.86 |
| `StandardBuilder` | `StandardBuilder` | 0 / 41 / 42 | 4.77 / 46.95 / 6.43 | +42.38 / +1.58 |
| `WalkBuilder` | `WalkBuilder` | 0 / 42 / 42 | 4.64 / 36.52 / 5.92 | +32.14 / +1.27 |
| `GlobSetBuilder` | `GlobSetBuilder` | 0 / 42 / 42 | 4.43 / 42.73 / 6.20 | +38.32 / +1.56 |
| `LineBuffer` | `LineBuffer` | 0 / 42 / 42 | 4.35 / 21.86 / 5.11 | +17.44 / +0.75 |
| `GitignoreBuilder` | `GitignoreBuilder` | 0 / 42 / 42 | 4.58 / 44.96 / 5.77 | +40.08 / +1.35 |
| `OverrideBuilder` | `OverrideBuilder` | 42 / 42 / 42 | 4.15 / 20.12 / 4.63 | +15.79 / +0.47 |
| `DecompressionReaderBuilder` | `DecompressionReaderBuilder` | 42 / 42 / 42 | 4.27 / 16.17 / 4.77 | +11.51 / +0.40 |
| `ByteSet` | `ByteSet` | 0 / 42 / 42 | 4.35 / 22.77 / 5.36 | +18.48 / +0.84 |
| `parse_low` | `parse_low` | 0 / 42 / 42 | 4.15 / 12.24 / 4.23 | +8.05 / +0.10 |
| `parse_human_readable_size` | `parse_human_readable_size` | 42 / 42 / 42 | 4.38 / 60.23 / 6.62 | +55.76 / +2.09 |
| `search_parallel` | `search_parallel` | 0 / 42 / 42 | 4.32 / 13.45 / 4.53 | +9.05 / +0.08 |
| `add_line` | `GitignoreBuilder::add_line` | 0 / 42 / 42 | 4.01 / 17.72 / 4.33 | +13.54 / +0.34 |
| `default_decompression_commands` | `default_decompression_commands` | 0 / 42 / 42 | 4.08 / 12.33 / 4.13 | +8.24 / +0.17 |
| `Config` | `Config` | 0 / 0 / 0 | 4.83 / 56.88 / 8.63 | +52.04 / +3.93 |
| `RegexMatcher` | `RegexMatcher` | 0 / 0 / 0 | 4.90 / 55.48 / 7.89 | +50.50 / +3.05 |
| `find_at` | `RegexMatcher::find_at` | 0 / 0 / 0 | 4.39 / 28.25 / 5.49 | +23.52 / +1.15 |
| `sink` | `Standard::sink` | 0 / 42 / 42 | 4.84 / 55.44 / 8.15 | +50.56 / +3.24 |
| `search_path` | `Searcher::search_path` | 0 / 0 / 0 | 4.37 / 18.38 / 4.85 | +13.64 / +0.46 |
| `parse` | `Parser::parse` | 0 / 0 / 0 | 4.92 / 45.37 / 6.98 | +40.50 / +2.10 |
| `case_insensitive` | `GitignoreBuilder::case_insensitive` | 0 / 0 / 0 | 4.57 / 53.57 / 6.33 | +48.62 / +1.77 |
| `matches` | `GlobSet::matches` | 0 / 42 / 42 | 5.70 / 57.48 / 9.54 | +51.52 / +3.78 |

### Redux Toolkit

| Query | Intended declaration | First hits | Median time (ms) | Added median, cold / warm (ms) |
|---|---|---:|---:|---:|
| `configureStore` | `configureStore` | 0 / 41 / 42 | 5.26 / 57.81 / 7.29 | +52.23 / +2.10 |
| `createReducer` | `createReducer` | 0 / 41 / 42 | 4.50 / 54.90 / 7.03 | +50.26 / +2.43 |
| `combineSlices` | `combineSlices` | 0 / 39 / 42 | 4.44 / 41.24 / 5.58 | +36.88 / +1.05 |
| `AsyncThunk` | `AsyncThunk` | 0 / 38 / 42 | 4.28 / 53.00 / 5.75 | +48.69 / +1.52 |
| `autoBatchEnhancer` | `autoBatchEnhancer` | 0 / 39 / 42 | 4.14 / 28.11 / 4.56 | +24.11 / +0.38 |
| `createListenerMiddleware` | `createListenerMiddleware` | 0 / 41 / 42 | 4.28 / 62.35 / 6.56 | +57.94 / +2.23 |
| `TaskAbortError` | `TaskAbortError` | 0 / 41 / 42 | 4.51 / 46.75 / 5.77 | +42.24 / +1.33 |
| `fetchBaseQuery` | `fetchBaseQuery` | 0 / 42 / 42 | 4.75 / 55.38 / 6.81 | +50.53 / +2.10 |
| `defaultSerializeQueryArgs` | `defaultSerializeQueryArgs` | 0 / 40 / 42 | 4.43 / 54.73 / 6.67 | +49.41 / +2.22 |
| `findInsertIndex` | `findInsertIndex` | 42 / 42 / 42 | 3.82 / 26.64 / 3.93 | +22.70 / +0.19 |
| `EntityState` | `EntityState` | 0 / 42 / 42 | 4.22 / 40.09 / 5.20 | +36.18 / +1.13 |
| `ApiProvider` | `ApiProvider` | 0 / 41 / 42 | 4.06 / 48.04 / 4.33 | +43.92 / +0.25 |
| `setupApiStore` | `setupApiStore` | 0 / 40 / 42 | 4.55 / 55.16 / 6.63 | +50.61 / +2.20 |
| `ParentComponent` | `ParentComponent` | 42 / 42 / 42 | 3.73 / 26.01 / 3.90 | +22.25 / +0.03 |
| `LimitOffsetExample` | `LimitOffsetExample` | 42 / 42 / 42 | 3.76 / 47.23 / 4.59 | +43.16 / +0.82 |
| `Folder` | `Folder` | 0 / 39 / 42 | 3.80 / 29.04 / 4.01 | +25.29 / +0.22 |
| `createDynamicMiddleware` | `createDynamicMiddleware` | 0 / 42 / 42 | 4.37 / 50.57 / 5.23 | +46.29 / +0.77 |
| `createAction` | `createAction` | 0 / 0 / 0 | 4.82 / 55.34 / 6.54 | +50.51 / +1.65 |
| `createEntityAdapter` | `createEntityAdapter` | 0 / 0 / 0 | 4.38 / 41.72 / 5.64 | +37.47 / +1.34 |
| `getInitialState` | `createInitialStateFactory.getInitialState` | 0 / 0 / 0 | 4.53 / 54.92 / 6.55 | +50.20 / +1.92 |
| `handleOnline` | `setupListeners.defaultHandler.handleOnline` | 42 / 42 / 42 | 3.96 / 50.18 / 4.31 | +45.71 / +0.37 |
| `PokemonList` | `PokemonList` | 0 / 0 / 0 | 4.03 / 55.07 / 4.69 | +51.16 / +0.85 |
| `Component` | `Component` | 0 / 0 / 0 | 4.22 / 52.52 / 5.31 | +47.41 / +1.11 |
| `getNewApi` | `getNewApi` | 42 / 42 / 42 | 3.95 / 54.85 / 4.60 | +50.57 / +0.63 |

## Method

- Each repository has 24 queries fixed before ranked search ran. Sixteen have
  one labeled declaration and eight have an intended declaration plus
  alternatives. The [ripgrep corpus](ripgrep_code_rank_cases.json) covers
  `crates/`. The [Redux Toolkit corpus](redux_toolkit_code_rank_cases.json)
  covers `packages/toolkit/src/`. The labels include exact name lines and
  definition ranges and were cross-checked against the pinned source and
  Tree-sitter symbols. The first returned file and line determine accuracy.
- Each search used `-F -w --top 5 --json --stats`. The two ranking modes
  added `--rank code`. There were 42 rounds per query and mode and 6,048
  timed searches in total. Query order was shuffled with seed 521 and
  each of the six mode orders ran equally often per query. Wall time
  includes process launch and JSON capture. The p95 is the nearest rank
  over pooled observations. The two repositories were measured sequentially.
- All timed searches used a ready lexical index. The warm arm used a copy of
  that index plus syntax records populated by `ig watch . --once --syntax-cache`.
  Filesystem pages were warmed by preflight. Index and cache setup were
  excluded from search latency, and no watcher ran during the timings.
- Run on December 11, 2026 on Docker Desktop Linux x86-64 with eight visible
  CPUs on an Intel Core i9-10900K. Rust 1.96.0 built the `ig 2.5.1` release
  executable from the feature working tree based on `89a8382`, with SHA-256
  `c458e8e81230a5ffc04bb17b7909412d3cf369174d5d3ebc234612120c8b37e1`.
  [Pinned ripgrep 14.1.1](https://github.com/BurntSushi/ripgrep/tree/4649aa9700619f94cf9c66876e9549d83420e16c) · [Pinned Redux Toolkit 2.6.1](https://github.com/reduxjs/redux-toolkit/tree/ac26766267f663d7d8251008a2e5f8b3166396ff)

## Reproduce

Use Linux and Python 3.11 or later. The [runner](python_code_rank.py)
also accepts the original Django command and corpus.

```sh
cargo build --release --locked
git init -q /tmp/ripgrep-code-rank
git -C /tmp/ripgrep-code-rank fetch --depth 1 https://github.com/BurntSushi/ripgrep.git 4649aa9700619f94cf9c66876e9549d83420e16c
git -C /tmp/ripgrep-code-rank checkout --detach FETCH_HEAD
git init -q /tmp/redux-code-rank
git -C /tmp/redux-code-rank fetch --depth 1 https://github.com/reduxjs/redux-toolkit.git ac26766267f663d7d8251008a2e5f8b3166396ff
git -C /tmp/redux-code-rank checkout --detach FETCH_HEAD
mkdir -p target/benchmarks
python3 benchmarks/python_code_rank.py --ig target/release/ig --repo /tmp/ripgrep-code-rank \
  --corpus benchmarks/ripgrep_code_rank_cases.json --rounds 42 --output target/benchmarks/ripgrep-code-rank.json
python3 benchmarks/python_code_rank.py --ig target/release/ig --repo /tmp/redux-code-rank \
  --corpus benchmarks/redux_toolkit_code_rank_cases.json --rounds 42 --output target/benchmarks/redux-toolkit-code-rank.json
```
