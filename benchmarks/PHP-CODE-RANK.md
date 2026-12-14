# PHP code ranking on Symfony Console

The December 13, 2026 benchmark uses Symfony Console 7.4.0 at
`0bc0f45254b99c58d45a8fbf9fb955d46cbd1bb8`. Rust 1.96.0 built the Linux x86-64
release of `ig 2.5.1` in Docker Desktop. The binary SHA-256 was
`52d4943438750d4c1935ec2b2aa925f6c6258a279b4ff2c37130dfa93f894d91`.
[Pinned source checkout](https://github.com/symfony/console/tree/0bc0f45254b99c58d45a8fbf9fb955d46cbd1bb8)

The workload has 24 source-labeled queries, including 16 unique names and
eight shared by multiple declarations. It includes classes, an interface, a
trait, an enum, methods, and a standalone function. Each query ran 42 times
per mode with `-F -w --top 5 --type php --json --stats` from the repository
root. The two ranked modes added `--rank code`.

All modes started from the same ready lexical index. The warm arm populated a
separate syntax cache with `ig watch . --once --syntax-cache`. Preflight warmed
filesystem pages, and the runner rotated mode order. Latency includes process
launch and JSON capture. Cache setup time is measured separately.
[Query corpus](symfony_console_code_rank_cases.json) · [Runner](python_code_rank.py)

## Accuracy and search latency

Intended first means the first result matches the labeled file and line.
The verified declaration column also accepts a labeled same-name alternative
when the first result carries definition metadata. Paired overhead subtracts
plain search for the same query and round.

| Mode | Intended first | Verified declaration first, including alternatives | Wall time p50 / p95 | Paired overhead p50 / p95 |
|---|---:|---:|---:|---:|
| Plain | 0 / 1,008 | 0 / 1,008 | 4.81 / 7.28 ms | — |
| Cold code rank | 714 / 1,008 | 1,008 / 1,008 | 45.92 / 62.20 ms | +40.34 / +56.48 ms |
| Warm code rank | 714 / 1,008 | 1,008 / 1,008 | 6.28 / 9.98 ms | +1.34 / +4.36 ms |

Both ranked modes put the intended declaration first for every unique-name
query (672 / 672). For shared names, they put the intended declaration first
42 of 336 times and a labeled alternative first in the other 294. For example,
`getDefinition` selected `LazyCommand::getDefinition` ahead of the labeled
target `Command::getDefinition`. These figures describe the selected queries
on this checkout.

For `doRunCommand`, plain search led with the call at `Application.php:356`.
Ranked search led with the definition on lines 1008–1129 and kept the call at
line 356 in the results. [Call site](https://github.com/symfony/console/blob/0bc0f45254b99c58d45a8fbf9fb955d46cbd1bb8/Application.php#L356) ·
[Definition](https://github.com/symfony/console/blob/0bc0f45254b99c58d45a8fbf9fb955d46cbd1bb8/Application.php#L1008-L1129)

## Cache setup and result stability

All 3,024 timed searches used the lexical index. The cold arm parsed 7,126
files across its searches and reported zero cache hits. The warm arm recorded
8,400 cache hits and parsed zero files. Cold and warm result rows matched in
all 1,008 pairs, excluding statistics, even though the verification budget
flag appeared in 552 cold and 294 warm searches. Warm search took 38.00 ms
less than cold search at the paired median.

The lexical index took 775 ms to build over 471 files. One-shot syntax cache
population added 282 entries over that ready index in 342 ms.

## Regression checks

The Linux suite passed 816 tests with three existing ignores. Clippy and
formatting passed. The fixtures cover PHP and HTML in the same file, complete
headers and exact byte ranges, grouped properties and constants, malformed
files, one-shot cache opt-in, foreground updates, and cold and warm code
ranking. The ranking tests check that calls stay visible and that one
definition outranks 17 denser call-site files.
[Navigation](../tests/php_syntax.rs) · [Ranking](../tests/php_code_rank.rs) ·
[Cold and warm matrix](../tests/code_rank_languages.rs) · [Watcher](../tests/syntax_watch.rs)

## Reproduce

Run the commands on Linux with Rust, Python 3.11+, and Git. The runner checks
the pinned commit and requires a clean checkout without its own `.ig` index.

```sh
cargo build --release --locked
git clone --depth 1 --branch v7.4.0 https://github.com/symfony/console.git /tmp/ig-symfony-console
python3 benchmarks/python_code_rank.py --ig target/release/ig \
  --repo /tmp/ig-symfony-console --corpus benchmarks/symfony_console_code_rank_cases.json \
  --rounds 42 --output target/symfony-console-code-rank.json
```

The raw report is in
`target/benchmarks/2026-12-13-php-rank/symfony-console-code-rank.json`.

## Rerun after the grouped `use` fix

Tree-sitter PHP 0.25.2 flags some valid grouped imports with trailing commas.
The extractor now reparses a same-length copy of the source with the offending
comma replaced by a space. Signature output uses the original bytes, and the
PHP cache revision changes so the watcher refreshes old entries.
[PHP trailing-comma specification](https://wiki.php.net/rfc/list-syntax-trailing-commas) ·
[CLI regression](../tests/php_syntax.rs)

The reruns use the same Symfony commit, 24 queries, and 42 rounds per mode.
The pinned Symfony checkout contains no grouped imports. The CLI regression
checks the recovered imports, original line numbers, malformed neighbors,
and upgrade behavior for a stale PHP cache entry.

### Docker Desktop rerun

After Docker resumed, a fresh Linux suite passed 817 tests with three existing
ignores. Clippy and formatting passed. The optimized Rust 1.96.0 binary has
SHA-256 `b1da3d8f66c72ff0faa7b07803f791f050aaa3a1963442e059810dc9b8c25214`.
A separate check created a PHP syntax entry with the previous release. The
fixed binary recovered the import immediately, and `watch --once --syntax-cache`
replaced the entry while reporting the lexical index as unchanged.

| Mode | Intended first | Verified declaration first, including alternatives | Wall time p50 / p95 | Paired overhead p50 / p95 |
|---|---:|---:|---:|---:|
| Plain | 0 / 1,008 | 0 / 1,008 | 4.93 / 7.38 ms | — |
| Cold code rank | 714 / 1,008 | 1,008 / 1,008 | 48.51 / 62.79 ms | +42.25 / +57.55 ms |
| Warm code rank | 714 / 1,008 | 1,008 / 1,008 | 6.59 / 10.19 ms | +1.42 / +4.49 ms |

All 3,024 searches used the lexical index and matched their corresponding
result rows from the initial Docker run, excluding statistics. Cold searches
reported 7,126 parses and zero syntax cache hits. Warm searches reported 8,400
cache hits and zero parses. The warm cache took 397 ms to populate for 282 PHP
files. The raw report is in
`target/benchmarks/2026-12-13-php-import-fix/symfony-console-code-rank.json`.

### Ubuntu WSL run

The initial Docker run paused during its watcher tests. A separate Ubuntu
24.04 WSL2 run used Rust 1.96.0 and Zig 0.15.2 for C compilation. Its release
SHA-256 was `7a10a5a0775ec22daf736964a3cec2c0492a6455e2f5bfbedc13b4e135d7ea96`.
The full suite passed 817 tests with three existing ignores. Clippy passed.

| Mode | Intended first | Verified declaration first, including alternatives | Wall time p50 / p95 | Paired overhead p50 / p95 |
|---|---:|---:|---:|---:|
| Plain | 0 / 1,008 | 0 / 1,008 | 4.51 / 6.86 ms | — |
| Cold code rank | 713 / 1,008 | 1,007 / 1,008 | 44.33 / 60.58 ms | +38.68 / +55.47 ms |
| Warm code rank | 714 / 1,008 | 1,008 / 1,008 | 6.14 / 9.24 ms | +1.36 / +3.89 ms |

Plain and warm output matched the initial Docker run in every observation,
excluding statistics. The one differing cold observation reached the
verification budget while searching for `findNamespace`. The raw report is in
`target/benchmarks/2026-12-13-php-import-fix/symfony-console-code-rank-wsl.json`.
