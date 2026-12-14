# Python code ranking on Django 5.2

On this 24-query workload, warm `--rank code` put the intended definition
first in **75.0%** of runs, up from **4.2%** with plain BM25. The warm cache
added **1.29 ms** at the median. On-demand code ranking reached **74.9%**
and added **23.57 ms** at the median.

## Accuracy and latency

| Search mode | Intended definition first | Any labeled definition first | Latency p50 / p95 | Added vs. plain p50 / p95 |
|---|---:|---:|---:|---:|
| Plain BM25 | 42 / 1,008 (4.2%) | 126 / 1,008 (12.5%) | 5.28 / 10.67 ms | — |
| `--rank code`, cold syntax cache | 755 / 1,008 (74.9%) | 1,007 / 1,008 (99.9%) | 29.44 / 59.42 ms | +23.57 / +51.76 ms |
| `--rank code`, warm syntax cache | 756 / 1,008 (75.0%) | 1,008 / 1,008 (100%) | 6.72 / 13.87 ms | +1.29 / +4.83 ms |

Latency includes process launch and capturing JSON output. Added time is
calculated from the difference between each ranking run and its plain run
for the same query and round. A warm ranking run saved a median **21.70 ms**
against its cold counterpart.

| Intended definition first | Plain BM25 | Cold code ranking | Warm code ranking |
|---|---:|---:|---:|
| 16 names with a single declaration | 42 / 672 (6.3%) | 671 / 672 (99.9%) | 672 / 672 (100%) |
| 8 names with multiple declarations | 0 / 336 (0%) | 84 / 336 (25.0%) | 84 / 336 (25.0%) |

Both code-ranking modes put a genuine declaration first in every run of
the eight ambiguous queries. Two names consistently returned the intended
declaration. For example, `resolve` promoted the function in
`django/urls/base.py:22` and included the intended `URLResolver.resolve`
at `django/urls/resolvers.py:660` on result row 19. Plain search placed the
target outside the results for that query. Across the entire workload, the
target appeared somewhere in the returned rows on 714 of 1,008 plain runs
and 966 of 1,008 runs for each code-ranking mode.

The cold arm recorded 7,387 parses and zero cache hits. The warm arm
recorded 7,770 cache hits and zero parses. Cold and warm returned identical
rows in **999 of 1,008** pairs. The only top-hit difference was a cold
`QuerySet` run that reached the verification budget and returned a mention
first. The budget flag appeared in 301 cold runs and 210 warm runs. It
covers the limits on files, bytes, and elapsed verification time together.

## Per-query results

The first three numbers give intended first hits out of 42 rounds in
plain, cold, and warm order. The timing columns use the same order.

| Query | Intended declaration | Exact first hits | Median ms | Median added ms, cold / warm |
|---|---|---:|---:|---:|
| `HttpRequest` | `HttpRequest` | 0 / 42 / 42 | 5.34 / 56.83 / 8.22 | +50.91 / +3.25 |
| `StreamingHttpResponse` | `StreamingHttpResponse` | 0 / 42 / 42 | 4.79 / 13.00 / 5.06 | +8.25 / +0.50 |
| `QuerySet` | `QuerySet` | 0 / 41 / 42 | 5.64 / 56.40 / 9.74 | +50.92 / +4.14 |
| `BaseForm` | `BaseForm` | 0 / 42 / 42 | 4.90 / 21.69 / 5.81 | +16.91 / +0.72 |
| `ModelBase` | `ModelBase` | 0 / 42 / 42 | 5.28 / 56.32 / 8.43 | +50.98 / +3.17 |
| `MigrationExecutor` | `MigrationExecutor` | 0 / 42 / 42 | 4.94 / 17.66 / 5.54 | +12.81 / +0.62 |
| `WSGIHandler` | `WSGIHandler` | 0 / 42 / 42 | 5.00 / 21.30 / 5.65 | +16.20 / +0.62 |
| `TemplateDoesNotExist` | `TemplateDoesNotExist` | 0 / 42 / 42 | 5.32 / 18.88 / 6.71 | +13.38 / +1.42 |
| `cached_property` | `cached_property` | 0 / 42 / 42 | 6.56 / 34.06 / 8.71 | +27.17 / +1.92 |
| `get_object_or_404` | `get_object_or_404` | 0 / 42 / 42 | 4.74 / 9.76 / 4.69 | +4.92 / +0.13 |
| `get_valid_filename` | `get_valid_filename` | 0 / 42 / 42 | 4.66 / 12.25 / 5.11 | +7.50 / +0.35 |
| `get_resolver` | `get_resolver` | 0 / 42 / 42 | 5.18 / 27.81 / 6.46 | +22.77 / +1.20 |
| `make_password` | `make_password` | 0 / 42 / 42 | 4.88 / 16.85 / 5.78 | +11.79 / +0.84 |
| `parse_duration` | `parse_duration` | 42 / 42 / 42 | 5.01 / 37.37 / 5.97 | +32.19 / +1.30 |
| `as_view` | `View.as_view` | 0 / 42 / 42 | 5.30 / 40.99 / 7.17 | +35.92 / +1.77 |
| `bulk_create` | `QuerySet.bulk_create` | 0 / 42 / 42 | 5.45 / 41.05 / 6.78 | +35.70 / +1.30 |
| `get_form_class` | `ModelFormMixin.get_form_class` | 0 / 0 / 0 | 5.00 / 12.52 / 5.32 | +7.41 / +0.46 |
| `validate_unique` | `Model.validate_unique` | 0 / 0 / 0 | 4.89 / 34.26 / 5.88 | +29.36 / +1.25 |
| `process_request` | `LocaleMiddleware.process_request` | 0 / 0 / 0 | 5.29 / 23.76 / 6.93 | +18.53 / +1.57 |
| `check_password` | `AbstractBaseUser.check_password` | 0 / 42 / 42 | 5.00 / 24.13 / 6.42 | +19.24 / +1.28 |
| `resolve` | `URLResolver.resolve` | 0 / 0 / 0 | 6.11 / 49.89 / 8.96 | +43.93 / +2.48 |
| `default` | `DjangoJSONEncoder.default` | 0 / 42 / 42 | 10.83 / 42.27 / 13.23 | +31.62 / +2.15 |
| `get_connection_params` | PostgreSQL `DatabaseWrapper.get_connection_params` | 0 / 0 / 0 | 5.05 / 24.75 / 6.00 | +19.71 / +0.99 |
| `render_to_response` | `JSONCatalog.render_to_response` | 0 / 0 / 0 | 5.17 / 25.63 / 6.38 | +20.41 / +1.34 |

## Method and reproduction

- The [fixed query corpus](django_code_rank_cases.json) records exact target
  files and name lines, plus alternatives for same-name queries. Labels were
  chosen before running `ig` and checked against the Python AST. The primary
  metric compares the first returned file and line against the intended
  declaration, including for plain search. The benchmark samples declaration
  lookups within `django/` on one checkout.
- All three modes used `ig search -F -w --top 5 --json --stats QUERY django/`.
  The two ranking modes added `--rank code`. Each mode ran 42 times per
  query, for 3,024 timed searches. Query order was shuffled with seed 521,
  and all six mode orders were used equally for each query. The p95 uses
  the nearest rank over the pooled observations.
- The same lexical index was copied for the warm arm. All 3,024 searches
  used the index. Cold and warm refer to the presence of syntax records.
  The filesystem cache was warmed by preflight, and no watcher ran during
  timing. Building the lexical index took 10.98 s for 5,428 files. A single
  `watch --once --syntax-cache` run against the ready index took 4.81 s and
  wrote 2,865 syntax records. Setup time is outside the search timings.
- Measured December 11, 2026 on Docker Desktop Linux x86-64 with eight CPUs
  visible on an Intel Core i9-10900K. The checkout and caches were on the
  Linux filesystem. The `ig 2.5.1` release build used Rust 1.96.0 and the
  feature working tree based on `89a8382`. Binary SHA-256
  `4d9c0de4e6d678c070d7e37e14072437398db183b6d8f4f1e24fa44c13dd486b`.
  [Pinned Django 5.2 checkout](https://github.com/django/django/tree/9e7cc2b628fe8fd3895986af9b7fc9525034c1b0)

Use Linux and Python 3.11 or later to run the [benchmark script](python_code_rank.py).
Its JSON output includes per-run timings, the first hit, definition rank,
cache statistics, and a digest of each search response.

```sh
cargo build --release --locked
git init -q /tmp/django-code-rank
git -C /tmp/django-code-rank fetch --depth 1 https://github.com/django/django.git 9e7cc2b628fe8fd3895986af9b7fc9525034c1b0
git -C /tmp/django-code-rank checkout --detach FETCH_HEAD
mkdir -p target/benchmarks
python3 benchmarks/python_code_rank.py --ig target/release/ig \
  --django /tmp/django-code-rank --rounds 42 --output target/benchmarks/django-code-rank.json
```
