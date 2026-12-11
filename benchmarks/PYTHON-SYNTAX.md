# Python syntax cache benchmark on Django 5.2

Run on December 11, 2026 using a release build of ig 2.5.1 from the
Python syntax working tree based on `8c7640e`. Rust 1.96.0 built the binary.
All timings ran sequentially in a Docker Desktop Linux container on an
Intel Core i9-10900K with eight CPUs visible in the container. The checkout
and scratch caches were on the container's Linux filesystem. Django's
checkout indexed 5,428 files and produced 2,818 Python syntax entries.
[Django 5.2 checkout at `9e7cc2b`](https://github.com/django/django/tree/9e7cc2b628fe8fd3895986af9b7fc9525034c1b0)

## One-off syntax commands

Warm syntax hits were **2.27× to 6.78× faster** across all 12 cases.
Median latency ranged from **2.66 to 3.56 ms** with a hit and **6.44 to
22.00 ms** when parsing on demand. All 960 timed invocations returned the
same bytes as their corresponding preflight output.

Both modes had a ready lexical index and warm filesystem caches. The
benchmark used 40 samples per case and mode, alternating the order of each
pair. Times include process launch and JSON output capture. Setup time
is outside the read measurements. Source file sizes were 6,565, 27,524,
105,452, and 118,951 bytes in table order.

| File | Command with `--syntax --json` | On demand median / p95 (ms) | Cached median / p95 (ms) | Median speedup |
|---|---|---:|---:|---:|
| `django/core/exceptions.py` | `symbols` | 6.44 / 7.68 | 2.84 / 3.41 | 2.27× |
| `django/core/exceptions.py` | `read -s` | 6.71 / 8.33 | 2.66 / 3.44 | 2.52× |
| `django/core/exceptions.py` | `context` | 6.45 / 8.09 | 2.71 / 3.35 | 2.38× |
| `django/http/request.py` | `symbols` | 10.10 / 11.35 | 2.96 / 3.62 | 3.41× |
| `django/http/request.py` | `read -s` | 10.03 / 10.97 | 2.92 / 3.61 | 3.44× |
| `django/http/request.py` | `context` | 9.92 / 11.26 | 2.75 / 3.62 | 3.61× |
| `django/db/models/query.py` | `symbols` | 21.13 / 23.84 | 3.55 / 4.12 | 5.95× |
| `django/db/models/query.py` | `read -s` | 21.31 / 25.25 | 3.56 / 4.29 | 5.98× |
| `django/db/models/query.py` | `context` | 21.24 / 24.06 | 3.25 / 3.95 | 6.54× |
| `django/db/models/sql/query.py` | `symbols` | 22.00 / 26.16 | 3.51 / 4.03 | 6.27× |
| `django/db/models/sql/query.py` | `read -s` | 21.46 / 24.86 | 3.45 / 4.04 | 6.21× |
| `django/db/models/sql/query.py` | `context` | 21.56 / 24.57 | 3.18 / 3.91 | 6.78× |

## One-shot watcher cost

Both arms had the same ready lexical index. Five cold pairs populated an
empty syntax cache each time. Ten warm pairs verified an existing cache on
an unchanged checkout. The order alternated within each group. Added time
is the median of the paired differences.

| `ig watch . --once` scenario | Lexical only median | With `--syntax-cache` median | Added time |
|---|---:|---:|---:|
| Populate 2,818 entries | 97 ms | 25.84 s | **25.73 s** |
| Check 2,818 unchanged entries | 100 ms | 353 ms | **253 ms** |

Cold overhead ranged from 24.19 to 54.91 s across the five pairs. Warm
paired overhead ranged from 245 to 272 ms. The initial benchmark setup
with a full lexical build took 18.22 s without syntax and 65.28 s with
syntax population, one observation per mode.

The syntax cache occupied **6.26 MiB** of record contents across 2,818
files, or **14.02 MiB** in filesystem blocks for those files. That excludes
directory metadata and the lexical index.

## Foreground watcher cost

Each mode started with its cache already prepared. Whole-process CPU
time came from Linux `/proc` during a 65-second window starting at the
`Watching` message. Both windows showed two reconciliation bursts. Then
24 isolated saves appended a changing comment to `django/http/request.py`
in a scratch checkout. Latency runs from file close to receipt of the
corresponding refresh log. It includes the watcher's debounce and log
delivery.

| Metric | Lexical only | With `--syntax-cache` |
|---|---:|---:|
| Warm start to ready, one observation | 281 ms | 667 ms |
| Watcher CPU over 65 idle seconds | 470 ms | 1,370 ms |
| Save to lexical publication, median / p95 | 328 / 381 ms | 319 / 382 ms |
| Save to syntax publication, median / p95 | — | 332 / 395 ms |
| Lexical to syntax publication, median / p95 | — | 14 / 22 ms |
| Watcher peak resident memory | 13.7 MiB | 14.5 MiB |

The idle watcher used **900 ms more CPU** over 65 seconds with syntax
enabled, about **1.4% of one logical CPU** averaged across the window.
Lexical publication had similar latency in both arms. These foreground
figures cover one run per mode and one file edited after the preceding
refresh finished. The cache publication times report when the result
became reusable. One-off commands can parse current file bytes while the
watcher processes the save.

## Faster initial cache population

I profiled the same 2,818-file population with the lexical index already
built. An `strace -f -T -y` trace of the original release binary measured
2,818 temporary-file syncs totaling **16.18 s** and 2,818 cache-directory
syncs totaling **14.05 s**. The 2,818 renames took **0.28 s** in total.
These are syscall durations under tracing. The traced command took 53.85 s.

The optimized cache writes each entry to a same-directory temporary file
and atomically renames it into place. An eviction scan lists existing
entries before publication, so an empty cache skips reading back the
entries it just created. A machine crash can discard cache entries. The
watcher rebuilds them, and syntax commands can parse the current source on
a miss.

The optimized trace recorded **zero syntax cache syncs** and the same
2,818 renames. Its traced command took 21.20 s. The optimized run produced
2,818 byte-for-byte identical cache records.

The untraced rerun used the same Django commit and five cold pairs. Median
added population time fell from **25.73 s to 4.61 s**, a **5.6× speedup**
and an **82% reduction**. Added time in the optimized pairs ranged from
4.01 to 4.68 s. Including the lexical check, median `watch --once` with
an empty syntax cache fell from 25.84 s to 4.72 s.

| Optimized rerun | Result |
|---|---:|
| Unchanged `watch --once`, lexical only / with syntax | 114 / 417 ms median |
| Unchanged `watch --once`, paired syntax overhead | 302 ms median |
| On-demand reads across 12 cases | 6.85–24.37 ms median |
| Cached reads across 12 cases | 2.65–3.63 ms median |
| Foreground warm start, lexical only / with syntax | 313 / 800 ms |
| Foreground idle CPU over 65 s, lexical only / with syntax | 560 / 1,610 ms |
| Save to lexical publication, lexical only / with syntax | 322 / 331 ms median |
| Save to syntax publication | 338 ms median, 358 ms p95 |
| Lexical to syntax publication | 6.8 ms median, 8.3 ms p95 |

The read rerun checked output parity on all 960 timed calls. In ten
additional alternating comparisons on the same warm cache, the original
and optimized binaries reported 424 ms and 421 ms median scan times.
The median paired change was 4 ms faster with the optimized binary.

## Reproduce

Run on Linux with Python 3.11 or later and a Rust toolchain that can build
ig. The scripts use the standard library and create their own scratch
directories. The foreground benchmark edits disposable copies of Django.

```sh
cargo build --release --locked
git clone --depth 1 --branch 5.2 https://github.com/django/django.git /tmp/django-5.2
ig="$(pwd)/target/release/ig"
python3 benchmarks/python_syntax_reads.py --ig "$ig" --django /tmp/django-5.2 --rounds 40
python3 benchmarks/python_syntax_watch_once.py --ig "$ig" --runs 10 --cold-runs 5 /tmp/django-5.2
python3 benchmarks/python_syntax_watch_live.py --ig "$ig" --saves 24 --idle-seconds 65 /tmp/django-5.2
```

Run the commands sequentially. The baseline release binary's SHA-256 was
`5c83c270152073f6b7469002467a45b8e55b744166a261031822183f867a75cf`.
The optimized binary's SHA-256 was
`aaab76b05b6dab4ff52ee9760df577cf8e68da83d8c7fd7686d9e89a0032b59d`.

On Linux with `strace` installed, build the lexical index first and trace
the first syntax population in the same cache. Run the trace separately
from the timed comparisons.

```sh
profile_dir=$(mktemp -d)
export IG_CACHE_DIR="$profile_dir/cache"
cd /tmp/django-5.2
"$ig" watch . --once --json
strace -f -qq -T -y -e trace=fsync,fdatasync,rename,renameat,renameat2 \
    -o "$profile_dir/syntax.strace" "$ig" watch . --once --json --syntax-cache
```
