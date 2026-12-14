# JavaScript, JSX, and Go code ranking on Preact and Cobra

[Preact rerun after the JSX `class` fix](#preact-rerun-after-the-jsx-class-fix)

The December 12, 2026 benchmarks use Preact 10.26.4 at
`ccd1e71e59018c09fe9c874376170b7aab52014f` and Cobra 1.9.1 at
`40b5bc1437a564fc795d388b23835e84f54cd1d1`. Rust 1.96.0 built the optimized
`ig 2.5.1` binary on Linux x86-64 in Docker Desktop. Its SHA-256 was
`d557f1b1916202535e8af8c892ce9adeb5708296d581db58d6b9ba9871a6f39e`.

Each repository has 24 source-labeled queries, with 16 unique names and
eight names shared by multiple declarations. Preact includes 14 JavaScript,
nine JSX, and one MJS target. Each query ran 42 times in each mode with
`-F -w --top 5 --json --stats`. All three modes searched the repository
root with `--type js` for Preact and `--type go` for Cobra. The two ranked
modes added `--rank code`.

The cold and warm arms started with the same ready lexical index. The warm
arm populated the syntax cache with `ig watch . --once --syntax-cache`.
Preflight warmed filesystem pages, and the runner rotated mode order.
All 6,048 timed searches used the lexical index. Cold searches reported
zero syntax cache hits, and warm searches parsed zero files. Wall time
includes process launch and JSON capture.
[Preact corpus](preact_code_rank_cases.json) ·
[Cobra corpus](cobra_code_rank_cases.json) ·
[Benchmark runner](python_code_rank.py)

## Accuracy and search latency

Intended first means the first result's file and line match the target.
Verified intended first also requires a definition annotation. Any labeled
first includes the target and explicitly labeled same-name alternatives.
Paired added time subtracts the plain run for the same query and round.

| Workload | Mode | Intended first | Verified intended first | Any labeled first | Wall time p50 / p95 | Paired added p50 / p95 |
|---|---|---:|---:|---:|---:|---:|
| Preact | Plain | 336 / 1,008 | 0 / 1,008 | 462 / 1,008 | 4.06 / 5.47 ms | — |
| Preact | Cold code rank | 840 / 1,008 | 798 / 1,008 | 1,008 / 1,008 | 23.85 / 48.14 ms | +19.58 / +43.71 ms |
| Preact | Warm code rank | 840 / 1,008 | 798 / 1,008 | 1,008 / 1,008 | 4.63 / 6.71 ms | +0.60 / +2.17 ms |
| Cobra | Plain | 84 / 1,008 | 0 / 1,008 | 126 / 1,008 | 4.49 / 6.85 ms | — |
| Cobra | Cold code rank | 839 / 1,008 | 839 / 1,008 | 1,007 / 1,008 | 34.53 / 59.07 ms | +29.91 / +53.74 ms |
| Cobra | Warm code rank | 839 / 1,008 | 839 / 1,008 | 1,007 / 1,008 | 5.45 / 9.03 ms | +0.89 / +3.31 ms |

| Target extension | Plain intended first | Warm intended first | Warm verified intended first |
|---|---:|---:|---:|
| Preact `.js` | 42 / 588 | 546 / 588 | 546 / 588 |
| Preact `.jsx` | 294 / 378 | 294 / 378 | 252 / 378 |
| Preact `.mjs` | 0 / 42 | 0 / 42 | 0 / 42 |
| Cobra `.go` | 84 / 1,008 | 839 / 1,008 | 839 / 1,008 |

Preact's `.mjs` sample is `createRoot`. All 42 rounds in each mode
returned the labeled `compat/client.js` alternative first. Preact's
`ProfilerDemo` was first as a lexical hit in every round. The pinned
JavaScript grammar encounters a parse error on the JSX `class="foo"`
attribute within that declaration, so the ranker could only return the
lexical hit.

Warm rank returned the intended first result for 672 of 672 Preact
unique-name searches and 671 of 672 Cobra unique-name searches. For
ambiguous names it returned 168 of 336 intended targets on each
repository. All 336 ambiguous-name searches on each repository returned a
labeled declaration or alternative first in the warm arm.

## Cache setup and result stability

| Workload | Lexical index build | Syntax population over ready index | Cold parses | Warm cache hits | Budget flag, cold / warm | Equal cold and warm rows |
|---|---:|---:|---:|---:|---:|---:|
| Preact | 842 ms for 306 files | 384 ms for 244 records | 7,180 | 7,182 | 211 / 210 | 1,008 / 1,008 |
| Cobra | 481 ms for 65 files | 98 ms for 36 records | 2,967 | 3,777 | 215 / 43 | 1,005 / 1,008 |

The three Cobra result differences all reached a verification budget in
at least one arm. Two involved a change to the first result for `Find`
or `GetSlice`. The third kept the same first result and changed the
returned rows. Result parity excludes statistics.

## Regression checks

`pwsh -NoProfile -File ./scripts/test-python.ps1 -Full` passed 795 tests
with three existing ignores. CLI fixtures cover named JavaScript exports,
JSX component bindings, CommonJS exports, and a Go generic receiver
method. They check exact declaration ranges, plain lexical search, cold
and warm ranking, indexed and live output, and call-site retention in
the selected files. [Regression tests](../tests/code_rank_languages.rs)

## Reproduce

Run sequentially on Linux with Rust, Python 3.11+, and Git. The corpus
loader checks the exact commit and requires a clean checkout.

```sh
cargo build --release --locked
git clone --depth 1 --branch 10.26.4 https://github.com/preactjs/preact.git /tmp/ig-preact-rank
git clone --depth 1 --branch v1.9.1 https://github.com/spf13/cobra.git /tmp/ig-cobra-rank

python3 benchmarks/python_code_rank.py --ig target/release/ig \
  --repo /tmp/ig-preact-rank --corpus benchmarks/preact_code_rank_cases.json \
  --rounds 42 --output target/preact-code-rank.json
python3 benchmarks/python_code_rank.py --ig target/release/ig \
  --repo /tmp/ig-cobra-rank --corpus benchmarks/cobra_code_rank_cases.json \
  --rounds 42 --output target/cobra-code-rank.json
```

The raw reports for this run are in
`target/benchmarks/2026-12-12-javascript-go-rank/`.

## Preact rerun after the JSX `class` fix

When the JavaScript parser reports an error, the JSX recovery path looks
for `class` attributes in a complete TSX parse of the original bytes.
It walks the enclosing syntax nodes to recover missing declarations,
preserving existing JavaScript captures. The JavaScript cache revision
changes so a watcher refresh can replace entries built before the fix.
[Upstream JSX grammar issue](https://github.com/tree-sitter/tree-sitter-javascript/issues/387)

The rerun used the same Preact commit, `--type js` scope, 24 queries, and
42 rounds per mode. The optimized release SHA-256 was
`5134920a9026d798eb345c5cc8c6a2b8f4113bb4dda78e622b62507214aceb44`.
All 3,024 timed searches used the ready lexical index. Cold searches
reported zero cache hits, warm searches parsed zero files, and every
plain result matched the original run.

| Mode | Intended first | Verified intended first | Wall time p50 / p95 | Paired added p50 / p95 |
|---|---:|---:|---:|---:|
| Plain | 336 / 1,008 | 0 / 1,008 | 4.07 / 7.03 ms | — |
| Cold code rank | 840 / 1,008 | 840 / 1,008 | 25.07 / 56.35 ms | +20.56 / +50.44 ms |
| Warm code rank | 840 / 1,008 | 840 / 1,008 | 4.63 / 8.53 ms | +0.55 / +2.55 ms |

The optimized binary verified `ProfilerDemo` in all 42 cold and all 42
warm searches, up from zero in the original run. The first row names
`demo/profiler.jsx:46`, with its name at one-based byte columns 22–34
(exclusive end) and its complete definition on lines 46–88. Across the
JSX subset, verified intended first results rose from 252 to 294 of 378
in each ranked arm. [Pinned Preact declaration](https://github.com/preactjs/preact/blob/ccd1e71e59018c09fe9c874376170b7aab52014f/demo/profiler.jsx#L46-L88)

The first recovery build compiled a second query and verified
`ProfilerDemo` in 35 of 42 cold searches and all 42 warm searches. The
optimized build recovered the seven cold misses and brought the median
cold overhead down from 35.66 ms to 20.56 ms. The original median cold
overhead was 19.58 ms. Cold and warm rows matched in 1,002 of 1,008 pairs
after optimization. All six differences reached the cold verification
budget and kept the same first result location.

The full Linux suite passed 796 tests with three existing ignores.
The regressions check exact ranges and retained matches in `.js` and
`.jsx`, plus recovery of methods, class expressions, and arrow-function
bindings. An upgrade check on Preact refreshed 205 JavaScript syntax
entries, reused 39 TypeScript entries, and returned the exact
`ProfilerDemo` metadata from the refreshed cache.
[Ranking tests](../tests/code_rank_languages.rs) ·
[Navigation tests](../tests/javascript_syntax.rs)

The final raw report is
`target/benchmarks/2026-12-12-jsx-class-fix-optimized/preact-code-rank.json`.
The first recovery run is preserved in
`target/benchmarks/2026-12-12-jsx-class-fix/preact-code-rank.json`.
