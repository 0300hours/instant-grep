# Rust and TypeScript syntax cache benchmarks

The benchmarks use ripgrep 14.1.1 at `4649aa9700619f94cf9c66876e9549d83420e16c`
and Redux Toolkit 2.6.1 at `ac26766267f663d7d8251008a2e5f8b3166396ff`.
The Redux Toolkit checkout exercises both the TypeScript and TSX grammars.
[ripgrep 14.1.1](https://github.com/BurntSushi/ripgrep/tree/14.1.1) · [Redux Toolkit 2.6.1](https://github.com/reduxjs/redux-toolkit/tree/v2.6.1)

The release build and checkouts ran on Linux in Docker Desktop on an
Intel Core i9-10900K with eight visible CPUs. Rust 1.96.0 built the
release binary with SHA-256
`3c08ed6ca400988650867d9eecf7a0d7aaecc67326efb361245bbb0ce62a8877`. The
bundled grammars increased the release binary from 9.87 to 13.70 MiB.
The methodology matches the Python benchmark. Read timings include process
launch and JSON output capture, with 40 samples per fixture, command, and
mode. Each cached/on-demand pair alternates execution order and checks
output parity. Both arms start with a ready lexical index and warm
filesystem pages. [Python benchmark](PYTHON-SYNTAX.md)

For `watch --once`, five cold pairs measure population of the syntax
cache and ten warm pairs measure an unchanged scan. Both arms use the
same ready lexical index. Each foreground watcher runs idle for 65
seconds and then receives 24 isolated saves per file. The saves append
comments to scratch copies. Times run from file close to the watcher
publishing its result, as observed through its log.

## Read timings

All 1,920 timed reads matched the preflight JSON byte for byte. Cache
hits avoid parsing the file and compiling a Tree-sitter query for the
short-lived CLI process.

### Rust on ripgrep

| File | Command | On demand median / p95 (ms) | Cached median / p95 (ms) | Median speedup |
|---|---|---:|---:|---:|
| `crates/globset/src/pathutil.rs` | `symbols` | 7.71 / 8.98 | 2.52 / 3.00 | 3.06× |
| `crates/globset/src/pathutil.rs` | `read -s` | 7.76 / 8.92 | 2.33 / 2.89 | 3.34× |
| `crates/globset/src/pathutil.rs` | `context` | 7.85 / 9.21 | 2.33 / 2.83 | 3.37× |
| `crates/core/main.rs` | `symbols` | 9.56 / 10.77 | 2.41 / 2.86 | 3.97× |
| `crates/core/main.rs` | `read -s` | 9.82 / 11.03 | 2.51 / 2.82 | 3.91× |
| `crates/core/main.rs` | `context` | 9.63 / 10.84 | 2.40 / 2.84 | 4.02× |
| `crates/ignore/src/walk.rs` | `symbols` | 19.51 / 21.80 | 3.07 / 3.68 | 6.35× |
| `crates/ignore/src/walk.rs` | `read -s` | 19.35 / 22.83 | 3.17 / 3.80 | 6.11× |
| `crates/ignore/src/walk.rs` | `context` | 19.04 / 22.51 | 2.80 / 3.16 | 6.81× |
| `crates/printer/src/standard.rs` | `symbols` | 27.08 / 31.26 | 3.43 / 3.97 | 7.90× |
| `crates/printer/src/standard.rs` | `read -s` | 26.86 / 31.02 | 3.57 / 3.98 | 7.51× |
| `crates/printer/src/standard.rs` | `context` | 26.37 / 31.42 | 3.12 / 3.56 | 8.45× |

### TypeScript and TSX on Redux Toolkit

Paths are relative to `packages/toolkit/src/`.

| File | Command | On demand median / p95 (ms) | Cached median / p95 (ms) | Median speedup |
|---|---|---:|---:|---:|
| `query/react/ApiProvider.tsx` | `symbols` | 22.96 / 30.17 | 2.64 / 3.19 | 8.70× |
| `query/react/ApiProvider.tsx` | `read -s` | 22.95 / 28.15 | 2.45 / 2.95 | 9.37× |
| `query/react/ApiProvider.tsx` | `context` | 22.76 / 25.14 | 2.45 / 2.86 | 9.29× |
| `createReducer.ts` | `symbols` | 23.92 / 26.27 | 2.54 / 2.86 | 9.44× |
| `createReducer.ts` | `read -s` | 23.60 / 41.20 | 2.51 / 2.73 | 9.40× |
| `createReducer.ts` | `context` | 23.82 / 30.70 | 2.43 / 3.19 | 9.81× |
| `query/react/buildHooks.ts` | `symbols` | 30.39 / 35.65 | 3.09 / 3.89 | 9.83× |
| `query/react/buildHooks.ts` | `read -s` | 31.46 / 34.87 | 4.04 / 4.70 | 7.79× |
| `query/react/buildHooks.ts` | `context` | 30.53 / 41.29 | 3.06 / 3.55 | 9.98× |
| `query/tests/buildHooks.test.tsx` | `symbols` | 45.04 / 53.49 | 3.21 / 3.99 | 14.04× |
| `query/tests/buildHooks.test.tsx` | `read -s` | 45.34 / 52.82 | 3.16 / 3.59 | 14.33× |
| `query/tests/buildHooks.test.tsx` | `context` | 45.06 / 50.97 | 3.07 / 3.55 | 14.69× |

## One-shot watcher overhead

Added time is the median paired difference between runs with and without
syntax caching. The cache footprint counts allocated blocks for the
syntax records.

| Repository | Lexically indexed files | Syntax entries | Initial population added | Unchanged scan added | Cache footprint |
|---|---:|---:|---:|---:|---:|
| ripgrep | 204 | 98 | 393 ms | 14 ms | 0.67 MiB |
| Redux Toolkit | 1,050 | 624 | 896 ms | 44 ms | 2.54 MiB |

Redux Toolkit contributed 426 `.ts`, 6 `.mts`, and 192 `.tsx` entries.

## Foreground watcher overhead

The foreground benchmark ran once per mode on each repo. Idle CPU is
whole-process CPU time over 65 wall seconds. The counter has 10 ms
resolution.

| Repository | Warm start, lexical only / with syntax | Idle CPU, lexical only / with syntax | Peak RSS, lexical only / with syntax |
|---|---:|---:|---:|
| ripgrep | 8.8 / 24.5 ms | 10 / 40 ms | 11.6 / 14.4 MiB |
| Redux Toolkit | 45.1 / 117.6 ms | 50 / 210 ms | 11.3 / 17.2 MiB |

| Edited file | Save to lexical, lexical only median / p95 (ms) | Save to lexical, with syntax median / p95 (ms) | Save to syntax median / p95 (ms) | Lexical to syntax median / p95 (ms) |
|---|---:|---:|---:|---:|
| ripgrep `main.rs` | 399 / 524 | 392 / 589 | 396 / 653 | 4.17 / 5.90 |
| Redux Toolkit `createReducer.ts` | 353 / 386 | 342 / 388 | 345 / 392 | 2.80 / 3.19 |
| Redux Toolkit `ApiProvider.tsx` | 344 / 388 | 336 / 427 | 339 / 430 | 2.45 / 3.04 |

The median save-to-lexical timings were similar across modes in these
isolated saves. Syntax publication followed lexical publication by
2.45 to 4.17 ms at the median.

## Regression checks

The Linux suite passed with 768 tests and 3 ignored. The syntax tests cover
Rust attributes and imports, nested definitions in partially edited files,
TypeScript overloads and decorators, precise UTF-8 byte ranges, and JSX
component bodies. Watcher tests cover a mixed-language cache, a TypeScript
file renamed to TSX, atomic saves, offline edits, restarts, and eviction.
The new build also reused a Python record written by the prior release.

## Reproduce

Run these sequentially with a Linux release build, Python 3.11+, and Git.
The benchmark scripts create temporary cache directories and edit only
disposable copies of the checkouts.

```sh
cargo build --release --locked
ig="$(pwd)/target/release/ig"
git clone --depth 1 --branch 14.1.1 https://github.com/BurntSushi/ripgrep.git /tmp/ripgrep-14.1.1
git clone --depth 1 --branch v2.6.1 https://github.com/reduxjs/redux-toolkit.git /tmp/redux-toolkit-2.6.1

python3 benchmarks/python_syntax_reads.py --ig "$ig" --repo /tmp/ripgrep-14.1.1 \
    --fixture crates/globset/src/pathutil.rs:file_name_ext \
    --fixture crates/core/main.rs:main \
    --fixture crates/ignore/src/walk.rs:WalkParallel \
    --fixture crates/printer/src/standard.rs:Standard
python3 benchmarks/python_syntax_reads.py --ig "$ig" --repo /tmp/redux-toolkit-2.6.1 \
    --fixture packages/toolkit/src/query/react/ApiProvider.tsx:ApiProvider \
    --fixture packages/toolkit/src/createReducer.ts:createReducer \
    --fixture packages/toolkit/src/query/react/buildHooks.ts:buildHooks \
    --fixture packages/toolkit/src/query/tests/buildHooks.test.tsx:PokemonList

python3 benchmarks/python_syntax_watch_once.py --ig "$ig" /tmp/ripgrep-14.1.1
python3 benchmarks/python_syntax_watch_once.py --ig "$ig" /tmp/redux-toolkit-2.6.1
python3 benchmarks/python_syntax_watch_live.py --ig "$ig" --file crates/core/main.rs /tmp/ripgrep-14.1.1
python3 benchmarks/python_syntax_watch_live.py --ig "$ig" /tmp/redux-toolkit-2.6.1 \
    --file packages/toolkit/src/createReducer.ts \
    --file packages/toolkit/src/query/react/ApiProvider.tsx
```
