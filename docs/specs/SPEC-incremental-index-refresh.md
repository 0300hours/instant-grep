# Incremental index refresh for coding agents

After an agent finishes an edit batch, its next search should find newly introduced
identifiers and its file context should reflect the saved code. Give the agent a
blocking refresh command that accepts the paths it changed. Use a project watcher
for edits from an editor, another agent, or a command that updates files outside
the agent's edit tool.

## Historical implementation

- The v1.x daemon served queries over a Unix socket and ran watchers for active
  projects. `ActiveProject::start` registered a recursive `notify` watcher.
  `watch_worker` grouped events, and `process_dirty` deduplicated them before
  calling the index writer. A separate `ig watch` command called the general
  index builder after a debounce. v2.0 removed both commands and the `seal` file
  used to reload the daemon's cached reader.
  [Daemon worker](https://github.com/Secure-Code-Pro-Zyloch/instant-grep/blob/5838879db191471ae2e6cdf8c59ac723ca3d8817/src/daemon.rs#L1145) · [Standalone watcher](https://github.com/Secure-Code-Pro-Zyloch/instant-grep/blob/5838879db191471ae2e6cdf8c59ac723ca3d8817/src/watch.rs#L13) · [Removal commit f716f85](https://github.com/Secure-Code-Pro-Zyloch/instant-grep/commit/f716f85c091a368c0115f7b8effe322f27867cbb) · [Legacy seal spec](SPEC-daemon-cache-invalidation.md)
- The path updater, `update_index_for_paths`, was removed separately in `682ac79`.
  It combined the incoming paths with existing overlay entries and tombstones
  before rebuilding the overlay. Its deleted regression test covers two successive
  batches that touch different files. The wrapper predates today's inter-process
  writer lock.
  [Path updater and test](https://github.com/Secure-Code-Pro-Zyloch/instant-grep/commit/682ac79cfa96cea591616fa7ddb65512b3f5233d) · [Current writer lock](../../src/index/lock.rs)
- The historical watcher repeatedly rebuilt a monorepo when generated output
  and index files fed events back into it. The fix filtered these events before
  batching and used content hashes to drop duplicate edits.
  [Watcher incident and fix](https://github.com/Secure-Code-Pro-Zyloch/instant-grep/commit/b12d9dd9337354d0f96ed5832d9aad3456aa6aea)

```sh
git show 'f716f85^:src/daemon.rs'
git show 'f716f85^:src/watch.rs'
git show '682ac79^:src/index/writer.rs'
```

## Behavior before selective refresh

`ig index <root>` holds a per-index lock while it finds changes. It uses
working-tree metadata and an ignore-aware walk, or a Git diff and status when
HEAD differs from the base index. Small change sets of up to 100 paths go through
`incremental_overlay` and `build_overlay`. The overlay stores replacement postings
and tombstones that hide superseded base postings. The ordinary index command
also generates the tree, context pack, and optional semantic table.
[Index writer](../../src/index/writer.rs) · [Overlay format](../../src/index/overlay.rs)

Indexed search checks the format and base artifacts before opening the index.
It verifies candidates against live files. A source edit can introduce a term
whose file is absent from the candidate list. The README describes automatic
refresh on source mtime changes. The current search path starts index work for
missing or incompatible artifacts it detects. Both `ig update --indexes` and
`ig update --all` print a no-op notice for indexes and proceed with the updater.
[Search and update dispatch](../../src/main.rs) · [Current README](../../README.md)

On Linux at `813c239`, indexed search missed a new identifier after a save.
`ig search --no-index` found it immediately, and indexed search found it after
`ig index .` published an overlay. `filedata.bin` stayed byte-for-byte identical
after that refresh. `ig context`, `ig read -s`, and single-file `ig smart` can
therefore reuse old line boundaries or signatures. All eight tests in
`index_binary_refresh` passed on the same revision.
[Existing refresh tests](../../tests/index_binary_refresh.rs) · [Context command dispatch](../../src/main.rs)

## 1. Add a blocking refresh for changed paths

```sh
ig index . --changed src/lib.rs --changed src/new_module.rs --json
ig search -F new_identifier .
```

- **CLI contract.** Add a repeatable `--changed <path>` to `ig index`. Resolve
  relative paths against the project root and accept absolute paths inside it.
  Send both names for a rename. The agent's edit callback passes the saved paths
  and waits for exit `0` before searching. Under `--json`, print one result with
  `mode` (`overlay`, `rebuild`, or `unchanged`) and the numbers of paths updated
  or removed. Put diagnostics on stderr and return a nonzero exit on failure.
- **Share eligibility with the full writer.** Normalize and deduplicate paths.
  Reject paths outside the root and check existing parent components even for
  deleted paths. Apply the build's ignore rules, default directory exclusions,
  regular-file check, size limit, and binary detection before allocating postings.
  Tombstone an indexed file that was removed or became ineligible. Report
  unexpected I/O errors so the caller can retry. Put path handling in
  `src/index/refresh.rs`, share the policy with `src/walk.rs`, and keep CLI
  dispatch in `src/cli.rs` and `src/main.rs` thin.
- **Reuse the overlay.** Acquire `IndexLock` before loading and validating base
  and overlay state. Merge changed paths with prior overlay additions and base
  tombstones, then use the existing n-gram extraction and overlay writer. Read
  the reported files even when their size and mtime match a prior snapshot.
  Reuse the base's n-gram weighting inputs. Apply the 100-path threshold and
  memory budget to the combined overlay, including tombstones.
  The fast path reads the reported source files and carries forward the cached
  postings for prior overlay entries. A batch with zero applicable changes can
  return without publishing.
- **Reconcile when the list is incomplete.** Use `ig index <root>` for commands
  that touch unknown paths. Compare the ignore-aware working tree with the
  effective base-plus-overlay file list. Cover untracked files, deletions, and
  reversions even when Git HEAD changes. Use the full rebuild when the base is
  missing, invalid, or built with different eligibility settings, when ignore
  rules change, or when the overlay exceeds its budget. Share the internal
  rebuild path so a refresh can fall back while holding the lock once.
- **Publish a consistent index.** The build lock serializes writers, while each
  artifact is currently published by its own rename. Add a generation marker
  with publishing and ready states. Set it to publishing before replacing
  artifacts or clearing an overlay. Use durable renames for the whole artifact
  set, including the weighting file, before committing a new ready generation.
  Readers verify that the generation stayed ready and stable while opening the
  index and its weighting inputs. They use live search during an interrupted or
  overlapping publish. The next writer rebuilds an interrupted generation.
  Accept existing indexes without a marker for search. Rebuild them once to
  establish their publication state and eligibility settings.
  [Current publish order](../../src/index/overlay.rs) · [Durable rename helper](../../src/util.rs) · [Index reader](../../src/index/reader.rs)
- **Keep file context fresh.** Have `context`, `read -s`, and single-file `smart`
  use their live-file paths for files replaced or tombstoned in the overlay.
  Mark the tree, context pack, and semantic table stale when their inputs change.
  Regenerate the tree and pack when requested via `ig pack`. Use literal search
  when a requested semantic table is stale until a corpus-wide build refreshes it.
  [Filedata cache](../../src/index/filedata.rs) · [Pack generation](../../src/pack.rs)

## 2. Add an opt-in background watcher

Expose `ig watch <directory>` as a foreground command that an agent runner can
supervise in the background. From the project root, `ig watch ./src` registers
the recursive watcher on `src/`. `ig watch .` watches the whole project.
Resolve the project root separately to locate the shared index. Convert events
to project-relative paths and send batches through the same locked index writer
as the CLI. Put the watcher in `src/watch.rs`.

`ig watch --once <directory>` runs the same directory reconciliation as a
blocking command. An agent can run `ig watch --once .` from the project root
after a batch of edits and wait for the published index before searching.

- Register the watch before the startup reconciliation so edits during startup
  stay queued. Filter `.ig`, the resolved index cache, and ignored/generated paths
  before queuing, and route known ignore-policy changes to reconciliation. Scope
  the full builder's `.gitignore` write to manual indexing so automatic refresh
  writes only to the index cache.
  [Full rebuild](../../src/index/writer.rs)
- Deduplicate paths in a bounded queue, debounce bursts with a maximum wait, and
  process one batch per root at a time. Filter read access and metadata-only
  notifications. Keep edits that arrive during a write for the next batch and
  retry failed batches with backoff.
- Reconcile the watched directory at startup, periodically, and after overflow or
  ambiguous events. Compare its eligible files with the live index entries under
  that directory to find additions, edits, and removals, including moves across
  the watch boundary. Apply the project's ignore rules to that walk. Building a
  missing project index and compacting its overlay can still scan the whole
  project. Coalesce rebuild requests and back off under repeated churn.
- Document the commands and their freshness guarantees in the README. Test the
  watcher on the project's Linux and macOS targets, including native filesystem
  event delivery. [Release targets](../../.github/workflows/release.yml)

## Acceptance checks

| Area | Success check |
| --- | --- |
| Agent handoff | A save followed by a successful `--changed` call makes the next indexed query find the new term. Require `used_index: true` with `--stats` so fallback cannot mask a regression. Two batches preserve both edits. `read -s` and `context` return the new signature and block. |
| File eligibility | Add, delete, rename, and revert files, including filenames with spaces. Cover nested ignore rules, untracked files, symlinks, and text moving across binary or size limits. Indexed results and live document membership match a clean rebuild. |
| Recovery | Race a watcher batch against an explicit refresh, interrupt a writer mid-publish, and inject an invalid overlay. Queries use a consistent index or fall back to the working tree. A retry restores indexed results without losing another batch's edits. |
| Background refresh | A burst of editor saves converges, changes during a build reach the next batch, and simulated event loss triggers reconciliation. Check that changes to generated files and index artifacts leave the watcher idle. |
| Directory watch | Run `ig watch ./src` and edit files in `src/` and a sibling directory. Only the `src/` edit triggers a watcher update. Move a file into or out of `src/` and verify the subtree entries after reconciliation. |
| Performance | Compare regular `ig index` with selective refresh for 1, 10, and 100 edited files on the same large checkout. Measure median and p95 refresh time, files read, peak RSS, and compaction frequency. The small-batch path avoids a project walk, keeps base postings intact, and leaves the indexed search path free of source-tree scans for selective queries. |

Run `cargo test`, `cargo clippy -- -D warnings`, and `cargo fmt -- --check` in
the implementation changes. Use the existing binary-refresh fixture as the
starting point for cases covering consecutive batches, publication failures, and
the watcher. [CI checks](../../.github/workflows/ci.yml)
