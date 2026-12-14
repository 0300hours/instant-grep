# instant-grep

**A trigram-indexed `ripgrep` alternative for AI agents — sub-millisecond regex code search in Rust, with 93.5% token savings on `grep` / `cat` / `git` output.**

Drop-in replacement for `grep`, `cat`, `ls`, `find`, `git status/log/diff` — built for Claude Code, Codex, Cursor, OpenCode, Windsurf, Cline, and Gemini CLI.

<p align="center">
  <a href="#why-instant-grep">Why ig?</a> &middot;
  <a href="#benchmarks">Benchmarks</a> &middot;
  <a href="#installation">Installation</a> &middot;
  <a href="#token-savings">Token Savings</a> &middot;
  <a href="#agent-integration">Agent Integration</a> &middot;
  <a href="#how-it-works">How it works</a> &middot;
  <a href="#faq">FAQ</a>
</p>

<p align="center">
  <a href="https://github.com/0300hours/instant-grep/actions/workflows/ci.yml"><img src="https://github.com/0300hours/instant-grep/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/0300hours/instant-grep/releases/latest"><img src="https://img.shields.io/github/v/release/0300hours/instant-grep" alt="Release"></a>
  <a href="https://github.com/0300hours/instant-grep/blob/main/LICENSE"><img src="https://img.shields.io/github/license/0300hours/instant-grep" alt="License"></a>
  <img src="https://img.shields.io/badge/platform-macOS%20%7C%20Linux-blue" alt="Platform: macOS and Linux">
  <img src="https://img.shields.io/badge/rust-2024-orange" alt="Rust 2024 edition">
</p>

---

## TL;DR

- **Trigram-indexed regex** that beats `ripgrep` 2–8× on warm caches with byte-identical match parity.
- **Token-compressed CLI** (`ig git status/log/diff`, `ig read -s`, `ig ls`, …) shipped as drop-ins for AI agents.
- **One-shot search** — each query opens the on-disk index. Use `ig watch --once .` for a blocking refresh after edits or run `ig watch` for background updates.
- **One-line install**: `curl … install.sh | bash`. Indexes live in `~/.cache/ig/` (XDG-compliant, no `.ig/` folder to gitignore).

## Why instant-grep?

### vs `ripgrep`

`ripgrep` walks the gitignore tree and opens candidate files on each query. `ig` uses a sparse trigram index to narrow the candidates before checking for matches. The [v1.11.0 benchmark](#the-numbers-measured-not-estimated) measured a **2.6× median speedup** with a warm daemon across five patterns on an 18 GB monorepo. File and match counts agreed for all five patterns.

### vs `rtk` and other agent compressors

`rtk` shells to `ripgrep` on every invocation and post-processes the output. `ig` is the only token compressor that ships its own **persistent on-disk index**, which unlocks two things `rtk` cannot replicate without re-implementing one: **`--top N` BM25 ranking** and **`--semantic` PMI expansion** (synonyms learned from your own codebase, no ML model). On the archived 21-case benchmark (ig v2.3.0 vs rtk 0.42.2), ig emitted **15.5% fewer total bytes** at similar speed, with **84% fewer bytes** on signature reads and ranked queries.

### RTK compatibility

As of v2.4.0 `ig` ships **broader coverage than rtk**: 40 dedicated structured
parsers, 141 TOML filter rules across 40 files, covering 90+ unique tools —
test runners, linters, build/package managers, git platforms, cloud CLIs, IaC,
containers, and system tools. Plus the RTK 0/1/2/3 hook exit-code protocol and
a permission engine. Migrating from RTK:

- `ig import-rtk` — translate your RTK `filters.toml` (user + project) into
  ig's filter format in one shot (also via `ig setup --import-rtk`).
- `ig setup` (alias `ig init`) re-installs hooks for 11 agents.
- See [`docs/MIGRATING_FROM_RTK.md`](docs/MIGRATING_FROM_RTK.md) for the full
  command map and FAQ.

`ig telemetry` exists but is **opt-in and off by default** — the public build
compiles in no endpoint, so it is a hard no-op. `IG_TELEMETRY_DISABLED=1` is a
permanent kill switch.

Dedicated subcommands (40 structured parsers), grouped:

- **Test runners**: `vitest` `jest` `playwright` `pytest` `cargo-test`
  `go-test` `rspec` `rake`
- **Linters**: `eslint` `biome` `tsc` `prettier` `ruff` `mypy` `rubocop`
  `golangci-lint`
- **Build / pkg**: `next` `prisma` `pnpm` `npm` `pip`
- **Git platforms**: `gh` `glab` `gt`
- **Cloud / data**: `aws` `kubectl` `psql` `curl` `wget`
- **System**: `log` `summary` `tree` `wc` `docker` `env` `diff`
- **Meta**: `hook-audit` `telemetry` `import-rtk` `err` `test` `json` `deps`

TOML filter pipeline (141 rules across 40 files) adds coverage for:
Terraform, Ansible, Helm, OpenTofu, .NET, NX, Turbo, PHPUnit, Pest, Cypress,
Composer, Brew, Poetry, UV, shellcheck, yamllint, markdownlint, hadolint,
pre-commit, trunk, Make, Maven, Swift, Elixir/Mix, PlatformIO, and more.

Every wrapper honors `-u/--ultra-compact`, propagates the wrapped tool's exit
code, and falls back to raw passthrough when its output can't be parsed.

### For AI agents

Every byte of CLI output is a token consumed. On a $200/month Claude Code Max plan, wasted tokens hit your rate limit sooner. `ig` cuts `git status` by 94 %, `cat large-file.ts` by 96 % (signatures mode), `rg dense-pattern src/` by 60–95 % — measured, not estimated. A PreToolUse hook auto-rewrites `grep` / `rg` / `find` / `cat` / `git` calls so the agent never knows the difference. **Zero-config** via `ig setup`: 8 agents configured in one command.

```
ig ───── ~/.cache/ig/  (process-per-invocation, mmap'd on every search)
 │             │
 │             ├── projects/
 │             │     ├── <hash-of-rootA>/    ← lexicon.bin, postings.bin, metadata, …
 │             │     ├── <hash-of-rootB>/
 │             │     └── ...
 │             │
 │             ├── by-name/                  ← human-friendly symlinks
 │             │     ├── tilvest-app -> ../projects/2e0c…
 │             │     └── ...
 │             │
 │             ├── tee/                      ← centralized tee output
 │             └── manifest.json             ← global registry (cheap cache-ls)
 ├── search / git proxy / ls / read / pack
 └── gc / migrate / cache-ls / update
```

## Release highlights

- **v2.5.1 — incremental index refresh**. Use `ig index --changed <path>` for known edits, `ig watch --once .` to detect changes and wait for the refresh before searching, or `ig watch ./src` for continuous updates in a source directory. See [Index management](#index-management) for examples.
- **v2.0.0 — daemon removed**. This release removed the global Unix-socket daemon, its per-project `notify` watchers, the seal-based cache-invalidation protocol, and the agent edit-session lock (`ig hold begin/end`). Searches returned to one-shot processes that open the on-disk index. `ig update` cleans up legacy daemon artifacts from v1.x installs.
- **Indexes live in the XDG cache** (`~/.cache/ig/`) since v1.15.0 — your projects stay clean (no `.ig/` folder to gitignore). `find_root` also recognises `package.json`, `Cargo.toml`, `go.mod`, etc., so non-versioned projects no longer scatter stray indexes.
- **Precision search (v1.17.0+)** — vbyte posting codec + masked n-grams (bloom / loc / zone). Sub-byte filtering before any `read(2)`.
- **Navigable cache layout (v1.19.0)** — the cache root is organized into `projects/<hash>/`, `by-name/<slug>` symlinks for human inspection, `tee/`, and `manifest.json`. Migration from the pre-v1.19 flat layout is automatic and idempotent on first launch.
- **Self-healing setup (v1.19.1+)** — `ig setup` writes a managed block (`<!-- IG-MANAGED-BLOCK -->`) into agent rule files (`CLAUDE.md`, `AGENTS.md`, `~/.claude/rules/tools/ig.md`). On binary upgrades, `ig update` re-runs `ig setup --quiet` so the block always reflects the current contract; only drifted entries surface, no wall of "already up-to-date".

---

**One binary. ~9 MB. Zero runtime dependencies.** `ig` replaces `grep`, `cat`, `ls`, `tree`, `find`, and `git status/log/diff` with token-optimized alternatives — built for AI coding agents (Claude Code, Codex, OpenCode, Cursor).

```
$ ig "async fn.*Result" src/ --stats

src/index/reader.rs
23:    pub async fn open_for(root: &Path) -> Result<IndexReader> {

--- stats ---
Candidates: 4/1284 files (0.3%)
Search: 1.5ms
Index: yes
```

### The numbers (measured, not estimated)

| What | Result |
|------|--------|
| **ig vs ripgrep 14.1.1 — wall time** (v1.11.0, 5 patterns on iautos/apps 18 GB) | **2.2× to 7.8× faster** (median 2.6× faster) |
| **ig vs ripgrep — match parity** | **5/5 patterns** with identical file and match counts |
| **Single-query latency** (v1.11.0, warm daemon, iautos/apps) | **2.4–8.1 ms** depending on pattern |
| **ig vs rtk total bytes** (v2.3.0, 21 cases) | **144 KB vs 171 KB** (ig −15.5%) |
| **ig vs rtk signature reads** | **2.3 KB vs 14.8 KB** (ig −84%) |
| **ig vs rtk `--top 5`** | **2.5 KB vs 16 KB** (ig −84%, rtk cannot rank) |
| **ig vs rtk `--semantic`** | **2.3 KB vs 16.4 KB** (ig −86%, rtk has no index) |
| **Filter coverage** | **141 rules / 40 files + 40 parsers** (rtk: "100+" claimed, 63 documented) |
| **Token savings** | **93.5% average** across 100 benchmarked commands |
| **ig files --compact** | 176K → 149B (**-99.9%**) on a 3K-file project |
| **git status** | 422 bytes → 25 bytes (**-94%**) |
| **git log** | 2,499 bytes → 484 bytes (**-81%**) |
| **Index build** | **226ms** for 1,609 files, **483ms** for 3,084 files |
| **Symbols extracted** | **4,834** from a Laravel project, **7,702** from a monorepo |
| **Context reduction** | 12,841 bytes → 3,828 bytes per turn (**-70%**) |
| **Agent setup** | 8 agents configured in **one command** |
| **Rust tests** | **557 unit + 49 golden** tests, 0 failures |
| **Integration tests** | **63/65 pass** (2 voluntary skips, 0 failures) |
| **Filter coverage** | **141 rules** across 40 TOML files + 40 dedicated parsers (v2.4.0) |

The table combines recorded results from several releases and workloads. The
[v1.10.0 archive](https://github.com/0300hours/instant-grep/tree/24869b71c07caaaff63286bd510157ef6d8b4bcc/documentation/public/bench/v1.10.0)
and [v2.3.0 RTK archive](https://github.com/0300hours/instant-grep/tree/24869b71c07caaaff63286bd510157ef6d8b4bcc/documentation/public/bench/v2.3.0)
include measured CSVs and summaries. To repeat a byte-count comparison, pipe
each command's output to `wc -c` on the same checkout with the same tool versions.
A full replay of the older byte-count suites requires their original command
lists and inputs.

[benchmarks/benchmark.sh](benchmarks/benchmark.sh) times six built-in search
patterns. Run it from this repository on Linux or macOS with Bash 4+, Python 3,
Git, and ripgrep. Pass the Git checkout you want to benchmark.

```bash
cargo build --release --locked
PATH="$PWD/target/release:$PATH" bash benchmarks/benchmark.sh --quick --no-grep /path/to/checkout
```

The script indexes the checkout and writes median timings and output line counts
to `benchmarks/RESULTS.md`. `--quick` uses 3 runs per case. Omit it for 10.
Run `cargo test --locked` separately for the current Rust unit and integration tests.

### ig vs ripgrep 14.1.1 (v1.11.0, iautos/apps 18 GB, warm cache, hyperfine -N)

| pattern             | ig          | rg 14.1.1 | ig faster |
| ------------------- | ----------: | --------: | --------: |
| `useEffect`         | 5.9 ms      | 18.3 ms   | **3.1×**  |
| `createServer`      | 2.4 ms      | 18.8 ms   | **7.8×**  |
| `fn\s+\w+_test`     | 3.5 ms      | 27.4 ms   | **7.8×**  |
| `async function`    | 8.1 ms      | 18.2 ms   | **2.2×**  |
| `export default`    | 6.9 ms      | 18.0 ms   | **2.6×**  |

These are historical timings from the `iautos/apps` snapshot with a warm
v1.11.0 daemon. The [changelog](CHANGELOG.md#benchmarks--ig-vs-ripgrep-1411-same-workload)
records the results and warm-cache method. An exact rerun requires the original
`iautos/apps` snapshot, which was an external checkout, plus comparable hardware,
[ig v1.11.0](https://github.com/0300hours/instant-grep/commit/db92cd6e59080d0fbcd2a512f442bdbcab6e799d),
and ripgrep 14.1.1. With the legacy binary, run `ig daemon start .` before
warming up the queries and `ig daemon stop .` when finished.

For a fresh comparison, put the `ig` and `rg` versions you want to measure on
`PATH` and install `hyperfine`. From the root of the same checkout for both
tools, build the index, compare per-file counts, then time the searches.

```bash
ig index .
export IG_COMPACT=0 NO_COLOR=1
pattern='useEffect'
diff -u \
  <(ig -c "$pattern" . | LC_ALL=C sort) \
  <(rg --no-config -c "$pattern" . | sed 's|^\./||' | LC_ALL=C sort) &&
  hyperfine --warmup 3 --runs 12 -N \
    "ig '$pattern' ." "rg --no-config --no-heading -n '$pattern' ."
```

Repeat for each pattern in the table, or choose patterns with matches on your
checkout. Check that the tools search the same files before comparing timings.
For v1.11.0 parity checks, use `rg --count-matches` in place of `rg -c` to count
individual matches. Current `ig -c` and `rg -c` count matching lines.

## Two-level optimisation

`ig` attacks token waste at two layers simultaneously:

1. **Search** — trigram-indexed regex search (same algorithm class as [GitHub Code Search](https://github.blog/engineering/architecture-optimization/the-technology-behind-githubs-new-code-search/)). First search auto-builds the index. Subsequent searches: near-instant.

2. **Token compression** — `ig git status` outputs 25 bytes instead of 422. `ig read --plain` is byte-exact with `cat`, or `-s` gives signatures-only (−95% on large code files). `ig ls` produces compact listings. Compact search mode (`IG_COMPACT=1`) caps matches + truncates long lines for −60 to −95% on `grep`/`rg`. A PreToolUse hook rewrites commands transparently — the AI agent never knows the difference.

|              | ripgrep 14.1.1 | ig v1.11.0 (warm daemon) |
| ------------ | -------------- | ----------------- |
| iautos/apps (3K files, 18 GB) | ~18–27 ms | **~2.4–8 ms** |
| Approach     | Full scan      | Trigram filter + regex verify on candidates |

## Installation

### One-liner (recommended)

```bash
curl -fsSL https://raw.githubusercontent.com/0300hours/instant-grep/main/install.sh | bash
```

> Installs the binary and runs `ig setup` to configure all detected AI agents.

### Download binaries

Since **v1.20.0**, `ig` ships as a single self-contained Rust binary per platform (the pre-v1.20 C shim + backend split has been collapsed — `install.sh` and `ig update` both remove any stale `ig-rust` left over from older installs). Grab the one for your arch from [Releases](https://github.com/0300hours/instant-grep/releases/latest):

| Platform                | Binary (→ `~/.local/bin/ig`) |
| ----------------------- | ----------------------------- |
| Linux x86_64            | `ig-linux-x86_64`             |
| Linux ARM64             | `ig-linux-aarch64`            |
| macOS x86_64            | `ig-macos-x86_64`             |
| macOS ARM (M1/M2/M3/M4) | `ig-macos-aarch64`            |

Use `install.sh` to download, codesign (stable identifier `dev.makfly.ig` on macOS), and install the binary (recommended).

### Build from source

```bash
git clone https://github.com/0300hours/instant-grep.git
cd instant-grep
cargo build --release
cp target/release/ig ~/.local/bin/
```

## Token Savings

### v1.8.2 benchmarks — measured on real projects

Numbers below come from a monorepo (Next.js frontend ~12 MB + Symfony/PHP backend ~5.5 MB). Every row is a single `wc -c` comparison between the raw command and its ig-rewritten equivalent.

| Category | Command | Raw | ig | Savings |
|---|---|---:|---:|---:|
| **ls** | `ls -la` | 3,086 B | 577 B | **−81%** |
| **ls** | `ls -laR app/` | 81,866 B | 232 B | **−99.7%** *(ig ls is a flat tree — not 1:1 with `ls -laR`)* |
| **cat** small | `cat package.json` | 5,187 B | 5,187 B | 0% *(parity — no regression)* |
| **cat** large code | `cat ApiExceptionSubscriber.php` → `-s` | 10,929 B | 2,138 B | **−80%** |
| **cat** large code | `cat market-insights-actions.ts` → `-s` | 8,773 B | 339 B | **−96%** |
| **grep/rg** dense | `rg 'public function' src/` (PHP) | 243,740 B | 14,360 B | **−94%** |
| **grep/rg** dense | `rg 'useState' features/ app/` | 95,021 B | 15,934 B | **−83%** |
| **grep/rg** dense | `rg 'Entity' src/` (PHP) | 122,345 B | 11,758 B | **−90%** |
| **grep/rg** medium | `rg 'export function' app/` | 57,812 B | 21,809 B | **−62%** |
| **grep/rg** sparse | `rg 'fn build' src/` (10 matches) | 674 B | 642 B | −5% *(physical floor)* |
| **git** | `git status` | 732 B | 127 B | **−83%** |
| **git** | `git log -10` | 8,861 B | 997 B | **−89%** |
| **git** | `git diff` (large) | 26,288 B | 6,906 B | **−74%** |
| **docker** | `docker ps` | 1,792 B | 593 B | **−67%** |
| **docker** | `docker compose ps` | 1,792 B | 593 B | **−67%** |
| **docker** | `docker logs` | 1,909 B | 886 B | **−54%** |
| **JS/TS** | `jest --verbose` | 6,125 B | 910 B | **−85%** |
| **JS/TS** | `bun test` | 3,467 B | 301 B | **−91%** |
| **JS/TS** | `playwright test` | 3,984 B | 688 B | **−83%** |
| **PHP** | `phpunit` | 1,340 B | 698 B | **−48%** |
| **PHP** | `pest` | 1,220 B | 651 B | **−47%** |

> **How grep/rg compaction works** (`IG_COMPACT=1`, auto-set by rewrites): line truncation at 100 chars (UTF-8 safe), per-file cap of 10 matches, global cap of 200 matches with an explicit `… global cap reached` marker. Inter-file blank lines and `--` separators are dropped. Matches rtk's `--context-only` gains on dense patterns, beats rtk on sparse ones (no header overhead).

### Cumulative savings (real session, 800+ commands)

```
Total input:     7.2 MB (native command output)
Total output:    1.7 MB (ig compressed output)
Bytes saved:     5.5 MB (76%)
Tokens saved:    ~1,377,000 tokens
```

### Impact on Claude Code Opus 4.6 session

| | Without ig | With ig | Savings |
|---|---:|---:|---:|
| Context per turn | 3,210 tokens | 1,104 tokens | **-66%** |
| 50 turns context | 160,500 tokens | 55,200 tokens | **-66%** |
| 30 tool calls | ~80,000 tokens | ~17,000 tokens | **-79%** |
| **Total per session** | **~240,500 tokens** | **~72,200 tokens** | **-70%** |

> On a Max 20x plan ($200/month), this means **40-60% more messages** before hitting rate limits.

### Token analytics

```bash
ig gain                       # savings dashboard
ig gain --history             # individual command history
ig gain --json                # machine-readable output
ig discover                   # find missed optimization opportunities
```

### Command rewriting — full RTK parity (v1.9.0)

`ig rewrite` now matches [`rtk rewrite`](https://github.com/rtk-ai/rtk) on every depth feature and exceeds it on breadth. The hook (`~/.claude/hooks/ig-guard.sh`) is a thin shell delegator — all intelligence lives in the Rust binary. Measured in a 4-round × 30-session `claude -p` benchmark, 28 / 28 piped `rg`/`grep -r`/`find -name` commands are now silently rewritten (0 `BLOCK` errors visible to the model).

| Feature | `ig rewrite` | `rtk rewrite` |
|---|:---:|:---:|
| Thin shell hook (stdin JSON delegator) | ✅ | ✅ |
| Pipelines (`rg pat src \| head -20`) | ✅ | ✅ |
| Compounds (`cargo test && ls -la`) | ✅ | ✅ |
| ENV prefix (`RUST_LOG=debug rg …`) | ✅ | ✅ |
| `sudo` / `env` wrappers | ✅ | ✅ |
| Absolute binary paths (`/usr/bin/grep`) | ✅ | ✅ |
| Git global options (`git -C path log`) | ✅ | ✅ |
| Deny rules (`rm -rf /`, `git reset --hard`) | ✅ | ✅ |
| Ask rules (`git push --force`) | ✅ | ✅ |
| Dedup consecutive identical output lines | ✅ | ✅ |
| Rewritten command categories | **141+** | 72 |

All features are quote-aware: `|`/`;`/`&&` inside `"…"` or `'…'` are preserved literally.

**Example rewrites** (what the agent typed → what actually runs):

```
grep -r "fn main" src --include="*.rs" | wc -l
  → IG_COMPACT=1 ig "fn main" src | wc -l

RUST_LOG=debug rg useState features/
  → RUST_LOG=debug IG_COMPACT=1 ig "useState" features/

/usr/bin/grep -rn pattern .
  → IG_COMPACT=1 ig "pattern"

git -C /tmp/repo log --oneline
  → ig git log --oneline

find src -type f -name "*.rs"
  → ig files --glob "*.rs"

cargo test && ls -la src
  → ig run cargo test && ig ls src
```

### Deny/Ask safety rules

`ig rewrite` protects against destructive commands:

| Command | Exit code | Behavior |
|---------|-----------|----------|
| `git status/log/diff/show` | 0 (rewrite) | Transparently compressed |
| `git reset --hard` | 2 (deny) | Blocked by hook |
| `git push --force` | 3 (ask) | Rewritten but user must confirm |
| `cat file` | 0 (rewrite) | `ig read --plain file` (byte-exact) or `-s` on large code files |
| `python3 script.py` | 1 (passthrough) | No rewrite |

## Usage

### Search

```bash
ig "pattern" .                    # auto-indexes on first run
ig -i "todo|fixme" .              # case-insensitive
ig "useRouter" . --type ts        # filter by file type
ig -C 3 "async fn" src/           # context lines
ig "fetchData" . --json           # JSON output for agents
ig "Result<T>" . --stats          # show performance stats
ig --top 10 "pattern" .           # BM25 ranking, keep top 10 by relevance (v1.10.0)
ig --semantic "error" .           # expand query with PMI-learned synonyms (v1.10.0)
```

Multiple search paths are combined within the current project. Missing paths
and paths outside that project produce an error. Explicit files are read live,
including ignored files named directly. A search that extends beyond a ready
index's coverage also runs live and reports `used_index: false` with `--stats`.

### Compact search mode (v1.8.2+)

Set `IG_COMPACT=1` (or let the PreToolUse hook do it when rewriting `grep`/`rg`) to enable aggressive output compaction:

```bash
IG_COMPACT=1 ig "pattern" src/    # capped, truncated, no separators
```

What changes:
- Line truncation at **100 chars** (UTF-8 safe, `…` marker, match stays visible)
- Per-file cap: **10 matches** with `… +N more` footer
- Global cap: **200 matches** with `… global cap reached` marker
- Inter-file blank line + `--` separators between non-contiguous matches are dropped

Override individual caps:
```bash
IG_LINE_MAX=80 IG_MAX_MATCHES_PER_FILE=5 IG_MAX_MATCHES_TOTAL=100 ig "pattern" src/
```

Typical gains on real projects: **−60 to −94%** on dense patterns (`rg 'public function' src/` on a Symfony codebase: 244 KB → 14 KB).

### BM25 ranking — `--top N` (v1.10.0)

Search normally lists matching files in path order. With `--top N`, Okapi BM25 scores the matched files and keeps the N highest-ranked.

```bash
$ ig --top 5 useState
apps/.../create-conversational/vehicle-edit-step-dialog.tsx
  3: import { useState, useMemo } from "react";
 73:   const [value, setValue] = useState(formData.saleMode);
107:   const [brandId, setBrandId] = useState(formData.brand);
…
```

Score = `idf · (tf · (k1 + 1)) / (tf + k1 · (1 − b + b · dl / avdl))` with `k1 = 1.5`, `b = 0.75`. `tf` is the match count per file, `dl` is the file byte-size, and `avdl` is the mean across matching files. Dense hits in short files score higher.

On iautos: `ig --top 10 "export default"` returns **743 bytes** of curated hits; `rtk grep "export default"` returns a flat-compressed 19 KB dump. Not better compression — *better content*, because rtk has no index and cannot rank.

### Definitions in search — `--rank code`

Search for a name and return its verified declaration alongside ordinary
text matches. Ordinary search uses lexical matching, and plain `--top` uses
BM25. Add `--rank code` to verify declarations with Tree-sitter and promote
their files before applying the `--top N` file limit. Within each selected
file, definition lines appear first, with matching calls and other mentions
still visible.

Save this example as `app.py` in a small project.

```python
from pathlib import Path

class Catalog:
    @staticmethod
    def load(
        path: Path,
    ) -> str:
        return path.read_text(encoding="utf-8")

Catalog.load(Path("settings.toml"))
```

```bash
ig search -F -w --top 5 load app.py
ig search -F -w --top 5 --rank code load app.py
ig search -F -w --top 5 --rank code --json --stats load app.py
```

```text
app.py
5:    def load( [method definition, lines 4-8]
--
10:Catalog.load(Path("settings.toml"))
```

The annotation identifies the method's full range, starting at its decorator.
In newline-delimited JSON, the declaration's matching line gains a
`definitions` array with the name, kind, signature,
one-based UTF-8 name columns (exclusive end), and inclusive definition lines.
TypeScript function and method hits and PHP method hits can also include a
`role` of `signature` or `implementation`. Within a file, implementation hits
appear before signature hits, and both stay in the results.
Only exact matches of a declaration's name get this metadata. Use it to locate
declarations by name. Calls are lexical matches and may refer to a different
declaration with the same name. See the [supported file types](#syntax-aware-navigation).

Use a case-sensitive literal (`-F`) and a positive `--top`. With `-w`, code
ranking recognizes Unicode identifiers and JavaScript `$` and `#` names.
This mode supports full line output and JSON, with no context expansion or
compact, count-only, file-list, or semantic mode. Search checks a bounded set
of candidates and reuses fresh entries from `ig watch --syntax-cache` when
available. It parses on demand otherwise. `--stats` shows cache hits, files
parsed, and whether the verification budget ran out.

On Django 5.2, warm code ranking put the intended definition first in 75.0%
of 1,008 runs, compared with 4.2% for plain search, and added 1.19 ms median.
The [resilience rerun](benchmarks/CODE-RANK-RESILIENCE-RERUN.md) compares
plain, cold, and warm search across Django, ripgrep, and Redux Toolkit.
The original [Django benchmark](benchmarks/DJANGO-CODE-RANK.md) and
[Rust and TypeScript benchmark](benchmarks/RUST-TYPESCRIPT-CODE-RANK.md)
include per-query results and reproduction steps.
The [Preact and Cobra benchmarks](benchmarks/JAVASCRIPT-GO-CODE-RANK.md)
cover JavaScript, JSX, and Go with the same plain, cold, and warm comparison.
The PHP reports cover [Symfony Console](benchmarks/PHP-CODE-RANK.md),
[Troy](benchmarks/TROY-PHP-CODE-RANK.md), and the
[cold-ranking profile](benchmarks/PHP-COLD-RANK-PROFILE.md).
The [search scope and watcher rerun](benchmarks/SEARCH-SCOPE-BENCHMARK.md)
compares the updated build across all five repositories.

### Semantic query expansion — `--semantic` (v1.10.0)

Statistical synonym expansion, **no ML model, no download**. During `ig index`, a second pass tokenises every line, counts co-occurrences in a 5-line sliding window, and persists a PMI-ranked top-10 neighbour table to `.ig/cooccurrence.bin`. At query time, `ig --semantic error` rewrites the regex to `\b(error|catch|throw|exception|…)\b` and lets the trigram pre-filter do the heavy lifting:

```bash
$ ig --semantic --top 5 throw
(semantic: expanded 'throw' → got, inattendu, denied, autorisé, trouvée, manquant)
apps/packages/reader-api-vo/scripts/test-rest-e2e.ts
 44:   throw new Error("HTTP server did not become ready in time");
…
```

The synonyms are **learned from your own codebase** — if you have `VehicleWantedError` or `iautosPaymentException`, they'll show up in the neighbour tables alongside the common vocabulary. Levy & Goldberg ([NeurIPS 2014](https://papers.nips.cc/paper_files/paper/2014/file/feab05aa91085b7a8012516bc3533958-Paper.pdf)) proved skip-gram word2vec with negative sampling implicitly factorises the shifted-PMI matrix, so direct PMI recovers most of the neighbourhood quality of a learned embedding at a fraction of the cost.

Controls:
- Disable build entirely: `IG_SEMANTIC=0 ig index`
- Skip semantic indexing for one build: `IG_SEMANTIC=0 ig index`.
- Opt-out per query: just don't pass `--semantic`
- Inspect: the stderr line `(semantic: expanded 'x' → …)` shows exactly what was added — no magic

Expansion quality depends on how often a term co-occurs with others in your corpus: `throw`, `payment`, `auth`, `config` work well on iautos; rare terms may get a weak expansion or none at all.

### File intelligence

```bash
ig read src/main.rs               # numbered lines
ig read src/main.rs --plain       # no line numbers, byte-exact with `cat` (v1.8.2+)
ig read src/main.rs -s            # signatures only (imports + function names, -95% on large code)
ig read src/main.rs -a            # aggressive mode (strip comments, elide bodies)
ig read src/main.rs -b 500        # budget mode (500 tokens max, entropy-scored)
ig read src/main.rs -r "payment"  # relevance boost (keep payment-related code)
ig read src/main.rs -d            # delta mode (git-changed lines only)
ig smart .                        # 2-line summary per file
ig symbols .                      # all function/class definitions
ig context src/main.rs 42         # enclosing code block at line 42
ig ls                             # compact directory listing (-65%)
ig pack                           # generate .ig/context.md (full project map)
ig files .                        # list all files (respects .gitignore)
ig files --compact                # tree-compressed listing (÷300 vs raw)
```

#### Syntax-aware navigation

In a build with Tree-sitter support, use `--syntax` on a single file with
`ig symbols`, `ig read -s`, or `ig context`. These commands work on demand
before you build an index or start a watcher. The binary bundles grammars
and selects one by file extension, ignoring case. The same languages support
`--rank code` and the opt-in watcher cache.

| Language | File suffixes |
| --- | --- |
| Python | `.py`, `.pyi` |
| Rust | `.rs` |
| JavaScript and JSX | `.js`, `.jsx`, `.mjs`, `.cjs` |
| TypeScript and TSX | `.ts`, `.tsx`, `.mts`, `.cts`, including `.d.ts`, `.d.mts`, `.d.cts` |
| Go | `.go` |
| PHP | `.php` |

Use the reported line from the [search example](#definitions-in-search----rank-code)
to inspect the declaration in `app.py`.

```bash
ig symbols app.py --syntax --json  # list declarations with their exact locations
ig read app.py -s --syntax         # skim imports, decorators, and complete headers
ig context app.py 5 --syntax       # open the method, including its body
```

In this example, the signature view shows lines 1 and 3–7. Context opens
lines 4–8, the smallest declaration enclosing the requested line. Without
`--syntax`, these commands use their ordinary heuristics. They also fall back
when syntax extraction is unavailable.

Python syntax covers functions, methods, classes, and `type` aliases. Rust
syntax covers functions, methods, traits, named types, modules, named
constants and statics, and `macro_rules!` declarations.
JavaScript and JSX syntax cover functions, classes, methods, and directly
assigned class and function expressions. TypeScript and TSX also cover interfaces,
type aliases, enums, and namespaces. Go syntax covers functions, receiver
methods, named types, and interface methods. PHP syntax covers functions,
methods, classes, interfaces, traits, enums and enum cases, namespaces,
properties (including constructor-promoted properties), and constants.
`read -s --syntax` also includes namespace imports and declaration attributes.
PHP grouped `use` imports keep their trailing commas and original line numbers.

From a Symfony Console checkout, search for `doRunCommand` and follow the
declaration in `Application.php`. The syntax commands work before the
cache is populated. Run the last command to warm it for later searches.

```bash
ig search -F -w --top 5 --rank code --type php doRunCommand .
ig symbols Application.php --syntax --json
ig read Application.php -s --syntax
ig watch . --once --syntax-cache
```

##### Test syntax navigation

Run the focused suite natively on Linux or macOS. The tests create temporary
projects and use the compiled `ig` binary.

```sh
cargo test --locked --bin ig syntax::
cargo test --locked --bin ig search::code_rank
cargo test --locked --test '*syntax*' --test '*code_rank*' \
  --test typescript_type_search --test search_scope --test search_words
```

On Windows, start Docker with Linux containers and run this in PowerShell 7.
The runner mounts the checkout read-only and caches Rust dependencies and
build output in Docker volumes. Use `-Full` to run the whole Rust suite.

```powershell
pwsh -NoProfile -File ./scripts/test-python.ps1
pwsh -NoProfile -File ./scripts/test-python.ps1 -Full
```

### Git proxy

```bash
ig git status                     # compact porcelain output (-94%)
ig git log                        # oneline + stats, 10 max (-89%)
ig git diff                       # stat first, then truncated diff (-74%)
ig git show HEAD                  # stat + compact diff (-51%)
ig git branch -a                  # passthrough (already compact)
```

### Process-per-invocation (v2.0.0+)

Each search is a one-shot Rust process that opens the index on disk. On each
query the binary:

1. Resolves the project root (`find_root`) and the corresponding cache dir
   under `~/.cache/ig/projects/<hash>/`.
2. mmap's `metadata.bin`, `lexicon.bin`, `postings.bin`.
3. Verifies candidate matches against the working tree. If the index is missing
   or unreadable, it searches live files and schedules a build.

There is no "warm" step, no "hold/begin/end" lock, no `ig daemon status` and
no `ig query` subcommand. If you upgraded from v1.x, run `ig update` once and
the leftover daemon socket / pid / log / systemd-user / launchd artifacts are
pruned automatically.

Tunables that still apply at index build time:

```toml
# ~/.config/ig/config.toml
[limits]
index_memory_mb = 64
index_batch_size = 250
semantic_index = true
```

Equivalent env overrides: `IG_INDEX_MEMORY_MB`, `IG_INDEX_BATCH_SIZE`,
`IG_SEMANTIC`.

> **Looking for the v1.x daemon design?** The historical specs are kept under
> [`docs/specs/`](docs/specs/) and marked `LEGACY (v1.x)` at the top —
> useful for archaeology but no longer reflective of the shipping binary.

### Cache management (since v1.15.0)

Indexes live in `~/.cache/ig/projects/<hash-of-root>/` (XDG-compliant).
Set `IG_LOCAL_INDEX=1` to fall back to `<root>/.ig/` for a project, or
`IG_CACHE_DIR=/path` to relocate the whole cache. A cache directory nested
inside a project is excluded from searches, index walks, and watch events.

```bash
ig cache-ls                       # list every cached project (size, last_used)
ig migrate [--dry-run]            # move <root>/.ig/ to the XDG cache
ig gc [--days N] [--dry-run]      # drop entries whose root is gone, or unused for N days
ig gc --max-size 5GB --dry-run    # preview LRU pruning when the cache exceeds a cap
```

Cache GC also runs automatically on `ig` startup, at most once per hour by
default. It removes orphaned projects, drops entries unused for 30 days, and
keeps total cache size under 5 GB by pruning least-recently-used entries. Tune
with `[cache]` in `~/.config/ig/config.toml` or env vars:
`IG_AUTO_GC`, `IG_CACHE_GC_INTERVAL_SECS`, `IG_CACHE_GC_DAYS`,
`IG_CACHE_MAX_SIZE_MB`.

**Layout (v1.19.0+)** — the cache root is grouped by purpose. `ensure_layout()`
runs at the entry of every command and migrates pre-v1.19 installs (hash dirs at
the root, `daemon.{sock,pid,log}` mixed in) to the new structure. Idempotent and
safe under concurrent invocations via a create-only `.layout.lock` file. v2.0.0
additionally drops the now-orphaned `daemon/` subdirectory on first `ig update`
run after upgrade. Browsing the cache is now meaningful:

```bash
ls ~/.cache/ig/by-name/           # symlinks: <project-name> → ../projects/<hash>
cat ~/.cache/ig/manifest.json     # registry: hash, root, size, last_used per entry
ls ~/.cache/ig/projects/          # per-project artifacts (lexicon, postings, …)
```

**Project root detection** (`find_root`) recognises both `.git/` and project
markers (`package.json`, `Cargo.toml`, `pyproject.toml`, `go.mod`,
`deno.json`, `composer.json`, `bun.lock`, …). Searches from any subdirectory
of a Next.js / Cargo / Go monorepo resolve to the same root → one shared
index, no duplicates.

### Index management

```bash
ig watch --once .  # refresh detected changes and exit
ig index .         # reconcile the project and regenerate context files
ig status .        # show index statistics
```

#### Refresh specific files with `--changed`

After an agent saves a batch of edits, pass the paths it changed in a single
invocation. Wait for exit code `0` before running the next indexed search.

```bash
ig index --changed src/lib.rs --changed 'src/file with spaces.rs' --json &&
  ig search -F new_identifier .
```

Repeat `--changed` for each file. Relative paths are resolved from the project
root, including when you invoke `ig` from a subdirectory. Absolute paths inside
the project work too. To refresh a different project, pass its root explicitly.

```bash
# Refresh an edited file in another project
ig index /path/to/project --changed src/lib.rs

# Report both paths after renaming a file
ig index --changed src/old.rs --changed src/new.rs

# Report the former path after deleting a file
ig index --changed src/removed.rs
```

The refresh rereads eligible reported files even if their sizes and modification
times are unchanged. The project's ignore rules, directory exclusions, file size
limit, and binary filter still apply. When a command changes an unknown set of
files, run `ig watch --once .` from the project root.

With `--json`, the command prints one result to stdout and sends diagnostics to
stderr. A two-file refresh can return the following result.

```json
{"mode":"overlay","updated":2,"removed":0}
```

- `overlay` means the update was applied to the incremental index. The counts
  report the file entries updated or removed by this invocation.
- `rebuild` means the command built a new project-wide index. `updated` counts
  every file indexed by the rebuild. Initial builds, cache recovery, and large
  accumulated changes can take this path.
- `unchanged` means the index needed no eligible updates or removals.

#### Watch a directory

```bash
ig watch ./src
```

The watcher runs in the foreground. The operating system sends file events when
a file in the watched directory or its subdirectories is created, edited,
renamed, or deleted. Saving `src/main.rs` can produce several notifications.
`ig` groups nearby events into one index refresh, waiting for **250 ms** of
quiet and capping the batching window at **1 second**.

Every **30 seconds**, a catch-up scan compares file sizes and modification times
in the watched directory to recover missed changes. Use the same `ig` build
for the watcher and CLI when they share an index.

#### Refresh detected changes once

Run `ig watch --once .` from the project root after saving edits. It checks the
working tree, publishes detected changes to the shared index, and exits. Wait
for exit code `0` before searching. You can run the command on its own or
alongside a watcher.

```bash
ig watch --once . && ig search -F new_identifier .
```

Use `ig watch --once ./src` to check just `src/` and its subdirectories. The
check detects added and removed files and compares file size and modification
time for existing files. Use `ig index --changed` for known edits that preserve
both values. Small batches update the overlay. An initial build, recovery, or
compaction can scan the full project. Add `--json` for the same refresh report
as `ig index --changed`.

#### Cache syntax for a directory

```bash
ig watch ./src --once --syntax-cache --json   # warm ./src and exit
ig read src/index/refresh.rs -s --syntax      # reuse its cached ranges
ig search -F -w --top 5 --rank code --stats refresh_paths src/
ig watch ./src --syntax-cache                 # keep the cache current while editing
```

With `--syntax-cache`, the watcher maintains the lexical index and stores
extracted ranges for supported files in the project cache. It updates those
ranges as files change and removes entries for files deleted or excluded from
the watched scope. One-off `--syntax` commands and code ranking reuse cached
ranges after verifying the current file bytes and the extractor revision.
A missing or stale entry triggers an on-demand parse. Code ranking does this
within its verification budget, including with `--no-index`.

With `--once --syntax-cache --json`, the refresh report includes a `syntax`
object with `updated`, `removed`, and `skipped` counts.

In the optimized Django 5.2 rerun, median command latency across 12 cases
was **2.65–3.63 ms cached** and **6.85–24.37 ms on demand**, with matching
output. With a ready lexical index, populating 2,818 entries added **4.61 s**
median to `watch --once`. An unchanged pass added **302 ms** median. For
isolated saves to `django/http/request.py`, syntax publication followed
lexical publication by **6.8 ms** median.
[Optimized Python benchmark](benchmarks/PYTHON-SYNTAX.md#faster-initial-cache-population)

The other pinned-checkout reports measure the same read and watcher costs.
[Rust, TypeScript, and TSX on ripgrep and Redux Toolkit](benchmarks/RUST-TYPESCRIPT-SYNTAX.md) ·
[JavaScript, JSX, and Go on Preact and Cobra](benchmarks/JAVASCRIPT-GO-SYNTAX.md)

### Update management

`ig update` installs a newer binary when one is available and synchronizes agent
configuration during the upgrade. Use `ig index /path/to/project` to refresh a
project's index and the cache commands to inspect or clean up cached indexes.

```bash
ig update                         # update the binary and sync agent config
ig index /path/to/project         # reconcile a project index
ig cache-ls                       # inspect cached indexes
ig gc --dry-run                   # preview orphan/stale cache cleanup
ig gc --max-size 5GB --dry-run    # preview size-cap LRU cleanup
ig gc                             # remove orphan cache entries
```

## Agent Integration

### One-shot setup

```bash
ig setup                          # configure all detected agents
ig setup --dry-run                # preview without writing
```

`ig setup` detects and configures **every installed agent** automatically:

| Agent | What it configures |
|-------|--------------------|
| **Claude Code** | 3 hook scripts + 8 hook registrations + permissions + CLAUDE.md |
| **Codex CLI** | AGENTS.md with search instructions |
| **OpenCode** | AGENTS.md + opencode.json instructions array |
| **Cursor** | `~/.cursor/rules/ig-search.mdc` (alwaysApply) |
| **Windsurf** | `.windsurfrules` with search instructions |
| **Cline** | `.clinerules` with search instructions |
| **Gemini CLI** | Manual instructions (print-only) |

**Claude Code hooks installed:**
- `ig-guard.sh` — command rewriting + blocks `rg`/`grep -r`/`find` in favor of ig
- `format.sh` — auto-format on file writes
- Grep tool blocker, npm/npx blocker, destructive git blocker, secret detection, .env warning

100% idempotent. Safe to run multiple times. `--dry-run` to preview.

### For AI agent developers

`ig` follows the [CLI > MCP consensus](https://ejholmes.github.io/2026/02/28/mcp-is-dead-long-live-the-cli.html):

- **35x fewer tokens** than MCP (4K vs 145K for equivalent tool schemas)
- **Zero config** — just `ig --json` via Bash
- **LLMs already know CLIs** — trained on millions of man pages
- **Composable** — pipe to `jq`, `head`, `wc`

Since v1.7.0, ig is a **complete standalone solution** for AI agent token optimization. No additional tools needed.

## Benchmarks

### Real projects (measured on Apple M4 Max, macOS 15.5)

| Project | Files | Index build | Search | git status | Symbols |
|---------|------:|------------|--------|------------|---------|
| **Laravel app** | 1,609 | 226ms | 23ms | **-95%** | 4,834 |
| **Monorepo** | 3,084 | 483ms | 50ms | **-51%** | 7,702 |
| **Rust CLI** | 87 | 95ms | 9ms | **-84%** | 541 |
| **TypeScript CLI** | 35 | 30ms | 6ms | **-83%** | 150 |

### ig v1.6.23 Benchmark (100 commands)

| Category | Raw | ig | Savings |
|----------|-----|-----|---------|
| Search --compact (19 patterns) | 2.3 MB | 108K | **-95%** |
| Files --compact (14 listings) | 597K | 2.2K | **-99.6%** |
| Read -s (10 files) | 259K | 28K | **-89%** |
| Read -a (10 files) | 259K | 39K | **-85%** |
| Read -b500 (10 files) | 259K | 32K | **-88%** |
| Git (13 commands) | 60K | 32K | **-47%** |
| ls (5 listings) | 4.3K | 758B | **-83%** |
| **Total (100 commands)** | **3.7 MB** | **241K** | **-93.5%** |

### ig vs rtk — benchmark (v2.3.0)

**21 cases across 6 categories**, run on the instant-grep codebase (~90 Rust source files). ig v2.3.0 vs rtk 0.42.2, Linux x86_64, ripgrep 15.1.0. Full raw data in the [v2.3.0 benchmark artefacts](https://github.com/0300hours/instant-grep/tree/24869b71c07caaaff63286bd510157ef6d8b4bcc/documentation/public/bench/v2.3.0).

| Headline | ig 2.3.0 | rtk 0.42.2 |
|---|---:|---:|
| **Total bytes emitted** | **144 KB** | 171 KB |
| **Total wall time** | **2.3 s** | 2.3 s |
| **Signature reads** | **2.3 KB** | 14.8 KB (**ig −84%**) |
| **`--top 5` ranking** | **2.5 KB** | 16.1 KB (**ig −84%**) |
| **`--semantic` expansion** | **2.3 KB** | 16.4 KB (**ig −86%**) |

#### Filter coverage comparison (audited 2026-06-05)

| Category | ig | rtk |
|---|---:|---:|
| Test runners | **12** | 8 |
| Lint / format | **16** | 7 |
| Build | **7** | 2 |
| Containers / K8s | **23** | 7 |
| Cloud / IaC | **18** | 8 |
| Package managers | **8** | 4 |
| Git platforms | **3** | 1 |
| System / network | **13** | 4 |
| Monorepo (NX, Turbo) | **2** | 0 |
| .NET / Elixir / Swift / Java | **4** | 0 |
| **Total** | **106** | **41** |

ig: 141 TOML rules + 40 dedicated structured parsers. RTK: "100+" claimed, 63 documented.

#### RTK functional gaps (confirmed on v0.42.2)

- `rtk grep -c` (count per file) — returns "0" regardless of matches
- `rtk grep -l` (files-with-matches) — returns empty output
- `rtk smart` on directories — fails with "Is a directory"
- No equivalents for `ig symbols`, `ig context`, `ig pack`

#### Where rtk still wins — and why it's a trade-off

- **Read full (~15% smaller)** — ig keeps the `   42: content` line-number prefix because it's what lets the Edit tool round-trip precisely. Deliberate.
- **Platform integrations (14 vs 3)** — rtk supports Cursor, Copilot, Windsurf, Cline, Aider, and more. ig targets Claude Code, Codex, and Gemini CLI.

#### Where ig is categorically ahead — rtk cannot match without a persistent index

- **`--top N` BM25 ranking** — `ig --top 5 "filter"` = 2 553 B; `rtk grep "filter"` = 16 088 B. **−84 %**. rtk has no `tf` / `df` / `avdl` so it cannot rank.
- **`--semantic` PMI expansion** — `ig --semantic --top 5 "error"` = 2 291 B; `rtk grep "error"` = 16 384 B. **−86 %**.
- **Signature reads** — `ig read -s main.rs` = 2 354 B; `rtk read -l aggressive main.rs` = 14 833 B. **−84 %**. ig extracts imports + fn signatures; rtk strips bodies less aggressively.
- **Sub-ms mmap'd index** — `ig` answers queries at p50 ≈ 0.7 ms by mmap'ing `lexicon.bin` + `postings.bin`; rtk shells to ripgrep on every invocation.

<details>
<summary>Historical benchmark: v1.10.0 (115 cases on iautos monorepo)</summary>

| Headline | ig 1.10.0 | rtk 0.37.2 |
|---|---:|---:|
| Total bytes emitted | **896 KB** | 1.04 MB |
| Total wall time | **1.74 s** | 2.88 s |
| Bytes wins | **57 / 115** | 54 / 115 |
| Time wins | **80 / 115** | 27 / 115 |

See the [v1.10.0 benchmark artefacts](https://github.com/0300hours/instant-grep/tree/24869b71c07caaaff63286bd510157ef6d8b4bcc/documentation/public/bench/v1.10.0) for the full raw data.
</details>

### ig v1.4.0 vs ripgrep

| Pattern | ig | ripgrep | Winner |
|---------|---|---------|--------|
| `function` (11K files) | **33ms** | 39ms | ig 1.2x |
| `class\s+\w+` (11K files) | **29ms** | 34ms | ig 1.2x |
| `deprecated` (11K files) | **21ms** | 31ms | ig 1.5x |
| `import` (11K files) | **24ms** | 32ms | ig 1.3x |

### Scaling — ig gets faster on larger projects

| Project | Files | ig | rg | Speedup |
|---------|------:|---|---|---------|
| Small (49) | 49 | 19ms | 21ms | 1.1x |
| Medium (1,552) | 1,552 | 70ms | 33ms | 0.5x |
| **Large (24,760)** | 24,760 | **627ms** | 1,490ms | **2.4x** |
| **Linux kernel (92,585)** | 92,585 | **1,290ms** | 5,119ms | **4.0x** |

> On the Linux kernel (92K files), a zero-result search: **28ms with ig vs 5,279ms with rg — 189x speedup**.

### Optimal codebase exploration strategy

Tested on a 1,609-file Laravel project — searching "how authentication works":

| Approach | Files found | Symbols | Requests | Time |
|----------|----------:|--------:|--------:|-----:|
| Manual `ig "auth"` | 6 | 0 | 4 | ~5s |
| Agent explorer (sequential reads) | ~35 | ~35 | 69 | ~120s |
| **ig symbols + ig -l (optimized)** | **121** | **194** | **10** | **170ms** |
| **Agent + ig optimized (v3)** | **121 found, 10 read** | **194** | **14** | **~60s** |

The optimal strategy: `ig symbols | grep KEYWORD` for definitions, `ig -l "KEYWORD"` for file discovery, then `ig read -s` (signatures only) for the key files. **700x faster** than sequential exploration.

### Test suite results

65 integration tests across 9 categories:

| Category | Tests | Result |
|----------|------:|--------|
| Smoke tests | 8/8 | **100%** |
| Performance | 8/8 | **100%** |
| Integration | 8/8 | **100%** |
| Stress tests | 6/6 | **100%** |
| Token consumption | 10/10 | **100%** |
| Agent Teams | 10/10 | **100%** |
| Claude -p sessions | 5/5 | **100%** |
| Agentik Team | 5/5 | **100%** |
| Real project (Laravel) | 5/5 | **100%** |
| **Total** | **63/65** | **100% executed** (2 voluntary skips) |

## How it works

### Distribution: single-binary Rust (v1.20.0+)

```
┌────────────────────────┐
│ ~/.local/bin/ig        │   ~5.6 MB self-contained Rust binary, in $PATH
│ (one binary, the only  │   ~9 MB, codesigned with stable identifier
│  thing the user sees)  │   dev.makfly.ig on macOS.
└───────────┬────────────┘
            │ argv → in-process subcommand dispatch
            ▼
       mmap the on-disk index, serve, exit
```

Pre-v1.20 ig shipped a tiny C shim that `execve`'d a hidden Rust backend at `~/.local/share/ig/bin/ig-rust`. v1.20 collapsed that into a single Rust binary. v2.0 then removed the daemon entirely: a one-shot process mmap's `lexicon.bin` + `postings.bin`, runs the query, and exits — the page cache absorbs almost all of what the daemon was caching in user-space.

`install.sh` and `ig update` both detect and clean up any leftover `ig-rust` from a pre-v1.20 install (see `clean_legacy_backend()` in `src/update.rs`).

### The pipeline

```
regex pattern
    │
    ▼
regex-syntax::Extractor → extract literal sequences
    │
    ▼
build_covering_ngrams() → minimal set of sparse n-grams
    │
    ▼
FNV-1a hash → NgramKey (u64) → lookup in mmap'd hash table
    │
    ▼
intersect posting lists → candidate file IDs
    │
    ▼
parallel regex verification (rayon) → only on candidates
    │
    ▼
results (colored / JSON)
```

### Sparse n-grams

Traditional trigram indexes use fixed 3-character windows. `ig` uses **variable-length sparse n-grams** based on [danlark1/sparse_ngrams](https://github.com/danlark1/sparse_ngrams) (the algorithm behind GitHub Code Search):

```
Trigrams:     23 keys → 47 candidate files
Sparse grams:  3 keys →  4 candidate files (12x better)
```

### On-disk format (v13)

| File | Format | Size (1,552 files) |
|------|--------|-------------------|
| `metadata.bin` | bincode — file paths, mtimes, git SHA | 111 KB |
| `lexicon.bin` | Hash table: `[NgramKey:u64, offset:u32, byte_len:u32, bloom:u8, loc_mask:u8]` | 31 MB |
| `postings.bin` | Tagged VByte `PostingEntry { doc_id, next_mask, loc_mask, zone_mask }` streams; dense lists include skip blocks | 7.1 MB |

Memory-mapped. Streaming SPIMI pipeline (64 MB default budget, configurable via `index_memory_mb` / `IG_INDEX_MEMORY_MB`). Overlay index for incremental updates. Query execution uses per-document bloom, loc and exact small-position masks as Cursor-style prefilters; v13 skip blocks carry aggregate masks so selective intersections can jump through dense posting lists before final regex verification.

### BM25 ranking (v1.10.0)

When `--top N` is set, the candidate file list from the trigram intersection is scored with Okapi BM25:

```
score(file) = idf · (tf · (k1 + 1)) / (tf + k1 · (1 − b + b · dl / avdl))
            k1 = 1.5, b = 0.75
            tf = match count in the file
            dl = file byte size
            avdl = mean dl across the result set
```

Scoring happens *after* the regex verification pass (so only real matches are considered) and adds one `stat(2)` per candidate. On the 115-case bench, `--top N` never takes more than 50 ms end-to-end, even for patterns that match in 300+ files.

### Semantic layer — PMI, no ML model (v1.10.0)

`--semantic` piggy-backs on a second index built alongside the trigram one:

```
ig index  ─┬─▶ trigram + filedata + symbols       (existing)
            └─▶ cooccurrence.bin                    (new)

ig --semantic <word> ─▶ lookup top-6 PMI neighbours
                     ─▶ build regex \b(word|n1|…|n6)\b
                     ─▶ normal trigram+regex search
                     ─▶ optional BM25 rerank via --top
```

During index build, every line is tokenised (camelCase / snake_case / acronym-aware), and co-occurrences in a 5-line sliding window are counted. At finalisation we compute count-weighted PPMI per pair:

```
PMI(a, b)     = log( p(a, b) / (p(a) · p(b)) )
score(a, b)   = PMI · log(count + 1)     (rejects rare-word coincidences)
```

…and persist the top-10 neighbours per token to `.ig/cooccurrence.bin` (bincode, ~1.5 MB on a 3K-file repo). Thresholds `MIN_PAIR_COUNT = 15` and `MIN_TOKEN_COUNT = 10` kill PMI's well-known low-frequency bias.

Theoretical basis: Levy & Goldberg, [*Neural Word Embedding as Implicit Matrix Factorization*](https://papers.nips.cc/paper_files/paper/2014/file/feab05aa91085b7a8012516bc3533958-Paper.pdf) (NeurIPS 2014) — direct PMI is *the* objective that skip-gram word2vec with negative sampling implicitly optimises.

### OpenAI embeddings — opt-in POC (v1.14.0)

PMI gives you semantic *expansion* (synonyms learned from your repo) on top of literal matching. For natural-language queries that don't share any token with the target code (`"function that cancels a Stripe subscription"` → `unsubscribe()`), you need **dense embeddings**. v1.14.0 ships a pedagogical POC, **disabled by default at two layers**:

| Layer | Mechanism | Controls |
|---|---|---|
| **Compile-time** | `cargo build --features embed-poc` | Whether the `embed-poc` subcommand exists in the binary at all (default: absent). |
| **Runtime** (v1.14.2) | `ig emb on / ig emb off` | Whether it executes when present (default: off). |

```bash
# 1. Compile-time opt-in
cargo build --release --features embed-poc      # subcommand now compiled in
ig embed-poc --help                              # visible

# 2. Runtime toggle (lives in ~/.config/ig/embed.toml)
ig emb status                                    # disabled (default)
ig emb on                                        # enabled
ig emb off                                       # back to disabled

# 3. Try to use embed-poc while runtime is OFF → friendly refusal
$ ig embed-poc hello "test"
Error: embeddings are disabled.
Enable with:  ig emb on
```

The POC is intentionally tiny — JSON store, brute-force cosine, 40-line chunker — so the math is readable. **The shipped binary contains zero OpenAI client code** unless you opt in at compile-time. Even after that, the runtime toggle defaults to off so no network call ever fires by accident. Users without an API key fall back to the regular trigram path (`ig search "pattern"`) which is sub-ms, no network, no cost.

```
ig embed-poc index ./src
   │
   ├─▶ chunk files (40 lines, 5 overlap)             ──▶ 768 chunks
   ├─▶ batch-embed via OpenAI text-embedding-3-small  ──▶ 1536 floats / chunk
   └─▶ persist to .ig/poc-embeddings.json             ──▶ ~30 MB on a 3 k-file repo

ig embed-poc search "function that cancels a Stripe subscription"
   │
   ├─▶ embed the query (1 OpenAI call, ~$0.0000002)
   ├─▶ rayon par_iter cosine over the store
   └─▶ top-N ranked (file:lines + score + preview)
```

Five subcommands, all gated behind the feature flag **and** the runtime toggle:
- `embed-poc hello <text>` — single-vector smoke test (Phase 1)
- `embed-poc index <dir>` — chunk + embed + JSON store (Phase 2)
- `embed-poc inspect [--limit N]` — human-readable store dump
- `embed-poc search <query> [--top N]` — cosine top-N
- `embed-poc serve [--port 7877] [--ui ui/dist]` — `tiny_http` JSON server + optional React SPA

Plus one always-available toggle (no feature flag required):
- `ig emb [on|off|status]` — flip the runtime switch persisted in `~/.config/ig/embed.toml`. Fail-closed: if the config file is unreadable, embeddings stay off.

Why this is **not the default**:
- **Cost guard.** An indexing run on a 3 k-file repo costs ~$0.05; a runaway re-index in a CI loop could rack up real money. PMI/trigram are free.
- **Network dependency.** Each search is one round-trip to OpenAI (~200–800 ms). The trigram path mmap's the local index and answers in < 1 ms warm.
- **API-key handling.** The key lives in `~/.config/ig/config.toml` or `.env` (always gitignored, pre-commit hook blocks `sk-*` strings) — but most users don't have one and shouldn't have to.
- **Recall is similar at this scale.** On a 3 k-file repo, well-tuned PMI + BM25 (`ig --semantic --top 10`) catches most queries that dense embeddings catch. Embeddings start to dominate at 50 k+ files / multi-language polyglot repos.

The POC stays in-tree (gated) so users curious about embedding-based search can see exactly what an embedding *is* (1 536 floats, L2-normalised, 32×48 heatmap visualisable in the SPA), measure the latency/cost themselves, and decide whether to industrialise.

Read the full design + Phase 0–4 walkthrough at [`/docs/embeddings`](https://instant-grep.pulseview.app/docs/embeddings).

## Architecture

```
ig
├── index/          — Sparse n-gram index (build + query + overlay)
├── search/         — Indexed + brute-force search
│   └── rank.rs     — BM25 ranking (--top N, v1.10.0)
├── semantic/       — PMI cooccurrence tokenizer + builder (v1.10.0)
├── query/          — Regex → NgramQuery conversion
├── git.rs          — Token-compressed git proxy
├── rewrite.rs      — Command rewriting engine (exit codes 0/1/2/3)
├── gain.rs         — Token savings dashboard
├── tracking.rs     — JSONL history
├── discover.rs     — Session scanner for missed savings
├── setup.rs        — Universal AI agent configuration
│                     + managed-block markers in CLAUDE.md / AGENTS.md (v1.19.1)
│                     + --quiet flag for post-update re-sync (v1.19.2)
├── scoring.rs      — Layered Semantic Compression (entropy × weight × relevance)
├── delta.rs        — Git-aware delta reads (changed lines + enclosing context)
├── read.rs         — Smart file reading (full + signatures)
├── smart.rs        — 2-line file summaries + dir-aggregate mode (v1.10.0)
├── symbols.rs      — Symbol definition extraction
├── pack.rs         — Project context generator
├── ls.rs           — Compact directory listing
├── cache.rs        — XDG cache + gc/migrate (v1.15.0)
│                     + ensure_layout / projects/ / by-name/ / manifest (v1.19.0)
│                     + legacy daemon/ pruning on first v2.0 run
├── index/vbyte.rs  — Varbyte posting codec + masked PostingEntry (v1.17.1)
└── walk.rs         — Gitignore-aware walking
```

## FAQ

### Is `ig` a drop-in `ripgrep` replacement?

For search, yes. Regex syntax is 100 % `regex-syntax` (same crate `ripgrep` uses), and on the v1.11.0 benchmark `ig` and `rg 14.1.1` produce **byte-identical** match output on 5/5 patterns (file count + total matches). Flags differ in surface area — `ig` covers the common ones (`-i`, `-l`, `-c`, `-C N`, `-t TYPE`, `--json`) and adds index-only ones (`--top N`, `--semantic`, `--stats`).

### Does `ig` work without an index?

Yes. A search with a missing or incompatible index reads the live files and
starts an index build. To pick up edits when a usable index already exists, run
`ig index`, pass the changed paths to `ig index --changed`, or run `ig watch`.

### How big is the index?

Roughly **5–10 % of your codebase**. On a 1,609-file Laravel project: 38 MB. On a 3,084-file monorepo: 76 MB. Stored under `~/.cache/ig/projects/<hash>/`, never inside the repo.

### Does `ig` send any data over the network?

No. The default binary contains zero network code on the search path. The optional `embed-poc` subcommand (OpenAI embeddings) is **disabled at compile-time** unless you build with `--features embed-poc`, **and** disabled at runtime unless you flip `ig emb on`. Two opt-ins. Without them, every search is local, sub-ms, free.

### Which AI agents are supported?

`ig setup` configures **7 agents** out of the box: Claude Code, Codex CLI, OpenCode, Cursor, Windsurf, Cline, and Gemini CLI. 40 dedicated structured parsers + 141 TOML filter rules cover 90+ unique tools. Each gets its rule file written + (when applicable) a PreToolUse hook installed to auto-rewrite `grep` / `cat` / `find` / `git` calls. 100 % idempotent.

### Linux, macOS, Windows?

Linux (x86_64 + ARM64) and macOS (x86_64 + Apple Silicon) are first-class — each ships a single self-contained Rust binary, codesigned ad-hoc with a stable identifier on macOS. `install.sh` downloads, codesigns and installs the binary automatically. **Windows is not yet supported** (some Unix-only path/permission handling on the index-write path); WSL2 works fine.

### How does this compare to `the_silver_searcher` (`ag`) or `ack`?

`ag` and `ack` predate `ripgrep` and are slower than both `rg` and `ig`. The trigram index in `ig` is the same algorithm class as **GitHub Code Search** (sparse n-grams from [danlark1/sparse_ngrams](https://github.com/danlark1/sparse_ngrams)) and Cursor's fast regex engine — it's a fundamentally different cost curve from grep-style scanners.

### Do I need to learn a new query syntax?

No. `ig "pattern" path` is identical to `rg "pattern" path`. The only thing you opt into is the index — and you do that just by running a search.

## Credits

- [danlark1/sparse_ngrams](https://github.com/danlark1/sparse_ngrams) — sparse n-gram algorithm
- [Cursor — Fast regex search](https://cursor.com/blog/fast-regex-search) — the inspiration
- [GitHub — The technology behind code search](https://github.blog/engineering/architecture-optimization/the-technology-behind-githubs-new-code-search/)
- [BurntSushi](https://github.com/BurntSushi) — `regex-syntax`, `ignore`, `memchr`
- Syntax-aware navigation and code ranking use Tree-sitter and its language grammars. [Tree-sitter project](https://tree-sitter.github.io/tree-sitter/)

## License

[MIT](LICENSE). Run `ig licenses` to print the bundled Tree-sitter notices,
also available in [THIRD_PARTY_NOTICES](THIRD_PARTY_NOTICES).
