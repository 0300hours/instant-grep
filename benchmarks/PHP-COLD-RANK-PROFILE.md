# Cold PHP code ranking on Troy and Symfony Console

The December 13, 2026 comparison uses the same pinned checkouts and query
sets as the preceding Troy and Symfony Console runs. Both release binaries
ran in the same Linux x86-64 Docker session with identical lexical index and
syntax cache setup for their respective modes.
[Troy baseline](TROY-PHP-CODE-RANK.md) · [Symfony Console baseline](PHP-CODE-RANK.md)

## Profile

The previous implementation compiled the PHP Tree-sitter query once per
cold CLI process, parsed each candidate file, and scanned the tree for
declarations. A candidate containing a grouped import with a trailing comma
could require a second parse for recovery. The warm cache supplied declaration
and import ranges directly.

Compiling the PHP query took 7.05 ms p50 and 8.58 ms p95 across 45 isolated
fresh processes using the existing release libraries. A separate replay used
24 queries and eight rounds per repository with the existing BM25 and
declaration hint ordering and verification limits. Its stage medians help
attribute cost. The replay overlapped compilation, and the CLI benchmark
below measures wall time for the full command.

| Candidate phase | Troy p50 | Symfony Console p50 |
|---|---:|---:|
| File reads and metadata | 0.44 ms | 0.26 ms |
| PHP query compilation | 6.82 ms | 6.67 ms |
| First parses | 7.40 ms | 13.44 ms |
| Finding commas to repair | 0.08 ms | <0.01 ms |
| Full reparses | 5.05 ms | 0 ms |
| Query capture scan | 3.89 ms | 5.56 ms |

The optimized PHP extractor walks Tree-sitter nodes directly and shares that
extraction path across navigation, caching, and code ranking. For grouped
imports, it applies same-length edits to the original parse tree and reuses
that tree for repair. Across 880 paired reparses of 44 affected Troy files,
the median repair parse fell from 0.708 ms to 0.066 ms. Full and incremental
reparses produced identical tree shapes and source ranges in every pair.

The PHP cache revision changed with the extractor. A subsequent
`watch --once --syntax-cache` refreshes the previous PHP entries.
[Cold and warm ranking regression](../tests/php_code_rank.rs)

## Output checks

Before and after syntax caches recorded identical source hashes, declaration
metadata, and import ranges across 165 PHP files on Troy and 282 on Symfony
Console. One-shot watch refreshed those PHP entries over the existing lexical
indexes. The optimized release also reproduced all 53 grouped imports on
Troy with byte-identical cold and warm signature output.

All 48 parity queries kept the same verified warm results before and after
the change. For each query and each optimized ranked mode, the verifier
compared every returned file's lexical rows with a plain search without
`--top`. This checked that ranking retained each matching line in the files
it selected, including call sites.

The full Linux suite passed 818 tests with three existing ignores. Clippy,
formatting, and whitespace checks passed.

## Benchmark rerun

Each repository used 24 queries, 42 rounds per mode, and a ready lexical
index. The two binaries ran sequentially in the same Docker session, making
12,096 timed searches. The runner rotated mode order within each workload.
The previous binary SHA-256 was
`b1da3d8f66c72ff0faa7b07803f791f050aaa3a1963442e059810dc9b8c25214`, and the
optimized binary SHA-256 was
`275c6c7cb5e322e9f1b02f154c4f53b8e920c997e682b4ffcaed36530d9dcd7b`.

| Repository | Mode | Before p50 / p95 | Optimized p50 / p95 | Optimized intended first |
|---|---|---:|---:|---:|
| Troy | Plain | 4.35 / 5.74 ms | 4.29 / 5.56 ms | 210 / 1,008 |
| Troy | Cold code rank | 33.67 / 56.24 ms | 16.74 / 35.33 ms | 798 / 1,008 |
| Troy | Warm code rank | 5.76 / 8.03 ms | 5.65 / 7.81 ms | 798 / 1,008 |
| Symfony Console | Plain | 4.29 / 9.63 ms | 4.22 / 5.57 ms | 0 / 1,008 |
| Symfony Console | Cold code rank | 41.43 / 60.42 ms | 28.81 / 57.35 ms | 714 / 1,008 |
| Symfony Console | Warm code rank | 5.68 / 11.25 ms | 5.48 / 7.61 ms | 714 / 1,008 |

Paired overhead subtracts the plain run for the same query and round. Troy's
median cold overhead fell from **29.07 ms to 12.38 ms** (57%). Symfony Console's
fell from **35.43 ms to 24.21 ms** (32%). The optimized median warm overhead
was 1.29 ms on Troy and 1.23 ms on Symfony Console. Troy's earlier 46.03 ms
cold overhead came from a separate benchmark session.

Plain and warm result rows matched between binaries in every round. Optimized
cold and warm rows also matched in every round, excluding statistics. Both
optimized ranked modes put a verified labeled declaration first in all 2,016
searches per mode across the two repositories, including same-name alternatives.
The only before/after row difference across all modes was one cold Symfony
`getDefinition` search. The previous run reached its budget after four files.
The optimized run checked 16, matched warm output, and kept the same first hit.

## Follow-up profile of cold candidates

The next replay starts from release `275c6c7c`, which already uses direct PHP
tree traversal and incremental grouped-import repair. It ran 192 fresh
processes per repository using the existing matcher, BM25 scores,
declaration hints, and verification limits. Symfony Console parsed 6.5
candidate files per request at the median.

| Symfony candidate phase | Median time |
|---|---:|
| First parses | 14.49 ms |
| Full-tree declaration traversal | 3.83 ms |
| File reads and metadata | 0.20 ms |
| Exact name verification | 0.50 ms |
| All measured candidate phases | 19.22 ms |

The replay overlapped a release build and measures the candidate phases.
The end-to-end comparison below measures the full CLI command with
compilation finished.

On a PHP cache miss, ranking now skips parsing a file if every lexical hit
has a same-line member-access operator immediately before or after it, with
intervening whitespace allowed. It keeps the original candidate order and
charges the same file slot and bytes. Remaining files still receive a full
PHP parse and grouped-import repair. A Tree-sitter cursor follows the path
to each possible name, and the existing capture logic checks its exact
position and length. The final verifier still compares the matching source
line and byte range. All lexical rows in the selected files remain eligible
for output.

Two regressions cover retained static and nullsafe call sites, a `::class`
reference, a comment-split method declaration, and a same-name property.
[PHP ranking regressions](../tests/php_code_rank.rs)

### Follow-up benchmark rerun

The same pinned corpora ran with both binaries in one Docker session using
24 queries and 42 rounds per mode. All 12,096 searches used the lexical
index. The rebuilt baseline matched the previous release SHA-256 exactly.
The new release SHA-256 was
`dab4f347946b5fb0af6e6bef3e125d28afdaac3824bec018d44e7085a07cb3d0`.

| Repository | Mode | Before p50 / p95 | Optimized p50 / p95 | Optimized intended first |
|---|---|---:|---:|---:|
| Symfony Console | Plain | 4.20 / 5.31 ms | 3.92 / 4.92 ms | 0 / 1,008 |
| Symfony Console | Cold code rank | 27.69 / 55.91 ms | 10.46 / 37.02 ms | 714 / 1,008 |
| Symfony Console | Warm code rank | 5.37 / 7.45 ms | 5.07 / 6.95 ms | 714 / 1,008 |
| Troy | Plain | 4.00 / 4.86 ms | 4.22 / 5.13 ms | 210 / 1,008 |
| Troy | Cold code rank | 15.04 / 30.77 ms | 9.76 / 26.98 ms | 798 / 1,008 |
| Troy | Warm code rank | 5.19 / 6.91 ms | 5.50 / 7.22 ms | 798 / 1,008 |

Compared with the plain search for the same query and round, median cold
overhead fell from **23.18 ms to 6.67 ms** on Symfony Console (71%) and from
**11.13 ms to 5.76 ms** on Troy (48%). Cold parse attempts fell from 8,263
to 6,174 on Symfony Console and from 8,778 to 6,300 on Troy. Median warm
overhead was 1.09 ms on Symfony Console and 1.25 ms on Troy.

All 6,048 before/after result pairs matched, excluding statistics. Each
optimized cold result also matched the corresponding warm result. Both
ranked modes put a verified labeled declaration first in all 2,016 trials
per mode across the two repositories. The parity check confirmed that the
selected files retained every matching line, including call sites, across
all 48 queries.

All 447 PHP cache entries had identical syntax metadata between releases.
The optimized watcher reused the previously published cache, and cold and
warm `read -s --syntax` still reproduced all 53 grouped imports on Troy.
The Linux suite passed 820 tests with three existing ignores. Clippy,
formatting, and whitespace checks passed.
