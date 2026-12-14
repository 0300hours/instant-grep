# PHP grouped imports and code ranking on Troy

The December 13, 2026 run uses Troy, a WordPress plugin distribution project,
at commit `d240baed30e88940e5efe1a90c393b5dfa2d8b9d`. The Linux x86-64 Docker
run used the fixed `ig 2.5.1` release built with Rust 1.96.0. Its SHA-256 was
`b1da3d8f66c72ff0faa7b07803f791f050aaa3a1963442e059810dc9b8c25214`.
[Pinned Troy checkout](https://github.com/sybrew/troy/tree/d240baed30e88940e5efe1a90c393b5dfa2d8b9d)

## Grouped import verification

The source inventory covers 158 tracked first-party PHP files under `src/`.
It found 53 grouped imports with trailing commas in 44 files, including 35
class groups and 18 constant groups. Both cold and warm
`ig read FILE -s --syntax --json` returned all 258 original import lines
with their source text and line numbers. Full signature output matched byte
for byte between the two reads for every affected file.
[Client class group](https://github.com/sybrew/troy/blob/d240baed30e88940e5efe1a90c393b5dfa2d8b9d/src/troy-client/bootstrap/hook.php#L15-L23) ·
[Server constant group](https://github.com/sybrew/troy/blob/d240baed30e88940e5efe1a90c393b5dfa2d8b9d/src/troy-server/bootstrap/hook-admin.php#L13-L16)

Both arms started with the same ready lexical index. The cold reads created
no syntax entries. `watch --once --syntax-cache` published 257 records over
the copied lexical index. All 53 import byte ranges matched the original
source in the warm cache entries, and their source digests matched the checkout.
A second watch pass reused all 257 records.

## Ranking workload

The workload covers 24 source-labeled identifiers, including 16 unique and
eight shared names. Every intended declaration is in a file with a verified
trailing-comma import. Each query ran 42 times per mode with
`-F -w --top 5 --type php --json --stats` on `src`. Cold and warm modes
added `--rank code`. Both started with a ready lexical index, and the warm arm
populated the syntax cache before timing. The runner rotated mode order and
included process launch and JSON capture in wall time.
[Query corpus](troy_code_rank_cases.json) · [Benchmark runner](python_code_rank.py)

## Accuracy and latency

Intended first requires the labeled file and line. A verified labeled first
also accepts a same-name alternative when the first hit has definition
metadata. Paired overhead subtracts the plain search from the same query and
round.

| Mode | Intended first | Verified labeled first | Wall time p50 / p95 | Paired overhead p50 / p95 |
|---|---:|---:|---:|---:|
| Plain | 210 / 1,008 | 0 / 1,008 | 7.12 / 12.05 ms | — |
| Cold code rank | 798 / 1,008 | 1,008 / 1,008 | 54.93 / 63.64 ms | +46.03 / +55.65 ms |
| Warm code rank | 798 / 1,008 | 1,008 / 1,008 | 9.17 / 16.01 ms | +1.88 / +8.07 ms |

All 3,024 searches used the lexical index. Both ranked modes led with the
intended declaration for all 672 unique-name searches. On the shared-name
queries, the intended declaration came first 126 of 336 times, and a labeled
alternative came first in the remaining 210.

The cold arm parsed 7,310 files across the queries and recorded zero cache
hits. The warm arm recorded 8,778 cache hits and zero parses. Cold and warm
result rows matched in 1,005 of 1,008 pairs, excluding statistics. All three
differences reached the cold verification budget and kept the same first hit.
The warm arm took 43.34 ms less than the cold arm at the paired median.

The lexical index took 1,284 ms to build over 333 files. Populating the syntax
cache over that index took 395 ms for 257 records.

## Reproduce

Run on Linux with a release build of `ig`, Git, and Python 3.11 or newer.

```sh
git init /tmp/ig-troy
git -C /tmp/ig-troy fetch --depth 1 https://github.com/sybrew/troy.git d240baed30e88940e5efe1a90c393b5dfa2d8b9d
git -C /tmp/ig-troy checkout --detach FETCH_HEAD

python3 benchmarks/python_code_rank.py --ig target/release/ig \
  --repo /tmp/ig-troy --corpus benchmarks/troy_code_rank_cases.json \
  --rounds 42 --output /tmp/troy-code-rank.json
```

To compare a representative import manually, run from the pinned checkout
with `ig` on `PATH` and a fresh external cache.

```sh
export IG_CACHE_DIR="$(mktemp -d)"
ig watch . --once
ig read src/troy-client/bootstrap/hook.php -s --syntax --json > /tmp/troy-cold.ndjson
ig watch . --once --syntax-cache
ig read src/troy-client/bootstrap/hook.php -s --syntax --json > /tmp/troy-warm.ndjson
cmp /tmp/troy-cold.ndjson /tmp/troy-warm.ndjson
```
