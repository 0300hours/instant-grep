# JavaScript, JSX, and Go syntax cache benchmarks

The benchmarks use Preact 10.26.4 at `ccd1e71e59018c09fe9c874376170b7aab52014f`
and Cobra 1.9.1 at `40b5bc1437a564fc795d388b23835e84f54cd1d1`. The Preact
checkout exercises JavaScript and JSX using the same grammar.
[Preact 10.26.4](https://github.com/preactjs/preact/tree/10.26.4) · [Cobra 1.9.1](https://github.com/spf13/cobra/tree/v1.9.1)

The build and timings ran in Docker Desktop Linux on an Intel Core
i9-10900K with eight visible CPUs. Rust 1.96.0 built the release binary,
SHA-256 `f869a24552c6d0397f678866a2caf2324fed64a11315924ae501da9972ff83da`.
The two bundled grammars added 0.61 MiB to the stripped release binary.

The methodology matches the earlier syntax benchmarks. Read timings
include process launch and JSON capture. Each fixture and command has
40 samples in each mode. The order alternates and the runner checks
output parity. Both modes use a ready lexical index and warm filesystem
pages. [Earlier benchmark methodology](RUST-TYPESCRIPT-SYNTAX.md)

The `watch --once` benchmark uses five cold pairs and ten warm pairs.
The foreground benchmark measures 65 idle seconds per mode and then 24
isolated saves for each selected file. The saves append comments to
scratch copies. Save latency runs from file close to receipt of each
publication log.

## Read timings

All 1,920 timed calls matched the preflight JSON byte for byte. Timings
cover `symbols`, `read -s`, and `context` with `--syntax --json`.

### JavaScript and JSX on Preact

| File | Command | On demand median / p95 (ms) | Cached median / p95 (ms) | Median speedup |
|---|---|---:|---:|---:|
| `src/create-element.js` | `symbols` | 15.66 / 23.18 | 2.79 / 3.62 | 5.62× |
| `src/create-element.js` | `read -s` | 15.68 / 17.39 | 2.69 / 3.37 | 5.83× |
| `src/create-element.js` | `context` | 15.60 / 19.76 | 2.64 / 3.39 | 5.90× |
| `src/diff/index.js` | `symbols` | 18.52 / 23.03 | 2.87 / 3.94 | 6.46× |
| `src/diff/index.js` | `read -s` | 18.18 / 22.18 | 2.66 / 3.75 | 6.83× |
| `src/diff/index.js` | `context` | 18.75 / 24.00 | 2.89 / 4.36 | 6.48× |
| `demo/todo.jsx` | `symbols` | 15.86 / 19.03 | 2.72 / 4.39 | 5.82× |
| `demo/todo.jsx` | `read -s` | 15.81 / 17.74 | 2.66 / 3.46 | 5.94× |
| `demo/todo.jsx` | `context` | 15.85 / 19.84 | 2.79 / 3.64 | 5.68× |
| `demo/context.jsx` | `symbols` | 15.53 / 22.10 | 2.76 / 3.84 | 5.62× |
| `demo/context.jsx` | `read -s` | 15.86 / 18.51 | 2.66 / 3.44 | 5.96× |
| `demo/context.jsx` | `context` | 15.39 / 19.04 | 2.73 / 4.31 | 5.64× |

### Go on Cobra

| File | Command | On demand median / p95 (ms) | Cached median / p95 (ms) | Median speedup |
|---|---|---:|---:|---:|
| `args.go` | `symbols` | 4.17 / 6.51 | 2.80 / 4.54 | 1.49× |
| `args.go` | `read -s` | 3.99 / 5.06 | 2.71 / 3.99 | 1.47× |
| `args.go` | `context` | 3.86 / 6.59 | 2.74 / 4.10 | 1.41× |
| `flag_groups.go` | `symbols` | 4.96 / 6.67 | 2.91 / 4.60 | 1.71× |
| `flag_groups.go` | `read -s` | 4.99 / 6.58 | 2.93 / 4.19 | 1.70× |
| `flag_groups.go` | `context` | 4.99 / 7.72 | 2.93 / 4.50 | 1.70× |
| `completions.go` | `symbols` | 8.12 / 13.06 | 3.25 / 4.22 | 2.50× |
| `completions.go` | `read -s` | 8.12 / 11.20 | 3.12 / 4.03 | 2.60× |
| `completions.go` | `context` | 8.11 / 11.10 | 2.93 / 4.05 | 2.77× |
| `command.go` | `symbols` | 14.38 / 17.92 | 3.35 / 4.95 | 4.29× |
| `command.go` | `read -s` | 14.27 / 19.21 | 3.43 / 5.30 | 4.16× |
| `command.go` | `context` | 14.15 / 18.54 | 3.34 / 5.44 | 4.23× |

## One-shot watcher overhead

Added time is the median paired difference between runs with and without
syntax caching. Footprint counts allocated blocks for syntax records.

| Repository | Lexically indexed files | Syntax entries | Initial population added | Unchanged scan added | Cache footprint |
|---|---:|---:|---:|---:|---:|
| Preact | 306 | 244 | 374 ms | 18.0 ms | 1.16 MiB |
| Cobra | 65 | 36 | 93 ms | 3.8 ms | 0.18 MiB |

Preact's entries cover 165 `.js`, 34 `.jsx`, 6 `.mjs`, 20 `.ts`, and
19 `.tsx` files. Cobra's entries are all `.go` files.

## Foreground watcher overhead

One run per mode measured whole-process CPU over 65 idle seconds. The
Linux CPU counter has 10 ms resolution.

| Repository | Warm start, lexical only / with syntax | Idle CPU, lexical only / with syntax | Peak RSS, lexical only / with syntax |
|---|---:|---:|---:|
| Preact | 8.4 / 35.5 ms | 10 / 60 ms | 10.1 / 11.4 MiB |
| Cobra | 4.8 / 12.2 ms | 0 / 20 ms | 11.6 / 11.3 MiB |

| Edited file | Save to lexical, lexical only median / p95 (ms) | Save to lexical, with syntax median / p95 (ms) | Save to syntax median / p95 (ms) | Lexical to syntax median / p95 (ms) |
|---|---:|---:|---:|---:|
| Preact `create-element.js` | 324 / 368 | 324 / 356 | 326 / 357 | 1.72 / 2.61 |
| Preact `todo.jsx` | 321 / 349 | 316 / 348 | 318 / 349 | 1.64 / 2.12 |
| Cobra `args.go` | 385 / 2,107 | 355 / 403 | 357 / 405 | 1.66 / 3.30 |

Cobra's lexical-only run had a 2.1 s p95. With 24 isolated saves per mode,
that tail is too variable to infer an effect on lexical search latency.

## Regression checks

The Linux suite passed with 773 tests and 3 ignored. JavaScript tests
cover JSX, ESM and CommonJS, UTF-8 positions, and elision of function
bodies. Go tests cover grouped imports and types, generics, receiver
methods, interface methods, CRLF, and recovery from incomplete code.
Mixed-language watcher tests cover both refresh modes, including saves
to JavaScript, JSX, and Go. The release binary reused Python, Rust,
TypeScript, and TSX cache records written by the previous build and
returned the same symbols.

## Reproduce

Run these commands sequentially on Linux with Rust, Python 3.11+, and Git.
The scripts create temporary cache directories and edit disposable
copies of the checkouts.

```sh
cargo build --release --locked
ig="$(pwd)/target/release/ig"
git clone --depth 1 --branch 10.26.4 https://github.com/preactjs/preact.git /tmp/preact-10.26.4
git clone --depth 1 --branch v1.9.1 https://github.com/spf13/cobra.git /tmp/cobra-1.9.1

python3 benchmarks/python_syntax_reads.py --ig "$ig" --repo /tmp/preact-10.26.4 \
    --fixture src/create-element.js:createElement \
    --fixture src/diff/index.js:diff \
    --fixture demo/todo.jsx:TodoList \
    --fixture demo/context.jsx:ContextDemo
python3 benchmarks/python_syntax_reads.py --ig "$ig" --repo /tmp/cobra-1.9.1 \
    --fixture args.go:ExactArgs \
    --fixture flag_groups.go:MarkFlagsRequiredTogether \
    --fixture completions.go:RegisterFlagCompletionFunc \
    --fixture command.go:Command

python3 benchmarks/python_syntax_watch_once.py --ig "$ig" /tmp/preact-10.26.4
python3 benchmarks/python_syntax_watch_once.py --ig "$ig" /tmp/cobra-1.9.1
python3 benchmarks/python_syntax_watch_live.py --ig "$ig" /tmp/preact-10.26.4 \
    --file src/create-element.js --file demo/todo.jsx
python3 benchmarks/python_syntax_watch_live.py --ig "$ig" --file args.go /tmp/cobra-1.9.1
```
