# Tree-sitter code navigation for Python and other major languages

The implementation covers Python, Rust, TypeScript/TSX, JavaScript/JSX,
Go, and PHP for single-file navigation, opt-in search ranking, and the
watcher cache. The rollout plan targets 31 language families. Tree-sitter
locates named declarations and their exact source ranges so an agent can open
a function, read a complete signature, and distinguish a declaration from a
mention in a search result.

## Existing behavior and evidence

- `ig symbols` recognizes declarations with line-based patterns. Those patterns
  also inform `ig read -s` and the metadata created by `ig index`. The metadata
  records a signature line and block end, which `ig context` can reuse.
  [Symbol extraction](../../src/symbols.rs) · [Signature reading](../../src/read.rs) · [Cached file metadata](../../src/index/filedata.rs)
- In the v2.5.1 probe, `read -s` dropped the parameters from the multiline
  `refresh_paths` signature. A brace inside a string made `ig context` include
  the next function, including on the cached path. Tree-sitter returned the
  exact ranges in both cases. This makes single-file navigation the first
  deliverable. [Context extraction](../../src/context.rs)
- In the 27-query ranking probe, BM25 put an exact-name declaration file first
  16 times. A simulated boost using the existing symbol output reached 27/27
  on the same shortlist, as did the syntax-based rerank. A separate stress
  fixture placed the only declaration at BM25 rank 71. These results support
  cheap declaration hints before bounded parsing. The ranking probe counted
  any exact-name declaration when several files defined the same name.
  [BM25 ranking](../../src/search/rank.rs)
- The Python grammar probe used Tree-sitter 0.27.0 and Python grammar 0.25.0
  through the Python bindings. It parsed a fixture with a multiline import, a
  decorated asynchronous function with type parameters, a class method, an
  inline overload stub, and a generic type alias. Native Rust integration and
  release builds are implementation checks. [Python grammar crate](https://docs.rs/tree-sitter-python/0.25.0/tree_sitter_python/)

## Command contracts

The first milestone adds one opt-in `--syntax` flag to the three single-file
commands. Each command reads the current file from disk. It parses those bytes
when a verified cache entry is unavailable, so a saved edit is visible
immediately. For this milestone, `symbols --syntax` takes a file path and
`read --syntax` requires `-s`. Document both in command help.

```sh
ig symbols app/loader.py --syntax --json
ig read app/loader.py -s --syntax
ig context app/loader.py 11 --syntax
```

| Command | Syntax behavior |
|---|---|
| `ig symbols FILE --syntax` | Emit named declarations in source order. JSON adds the name, name range, and declaration line range. |
| `ig read FILE -s --syntax` | Emit import statements and declaration headers using their original line numbers. Include complete multiline headers and Python decorators. |
| `ig context FILE LINE --syntax` | Return the smallest complete named declaration containing the requested line. For a line shared by distinct declarations, use source order as the final tie-breaker. |
| `ig search -F -w --top N --rank code NAME PATH` | Promote files with a verified exact-name declaration in any supported language. Attach declaration metadata to the hit that matched the name token. Keep all matching lines in the selected files. `--top N` counts files. |

Reuse the existing output fields for each command. A syntax-backed symbol adds
`name`, `name_range`, and `definition_range` to the JSON record. Use a compact
header preview for the `symbol` field. Definition line ranges are one-based and
inclusive. Name byte columns are one-based, with an exclusive end column.
Internally keep zero-based, half-open byte spans against the source buffer.
This gives the parser, search matcher, and output formatter one coordinate system.

```json
{
  "file": "app/loader.py",
  "line": 7,
  "kind": "function",
  "symbol": "async def fetch[T](key: str, rows: Iterable[T]) -> list[T]:",
  "name": "fetch",
  "name_range": {"line": 7, "start_byte_column": 11, "end_byte_column": 16},
  "definition_range": {"start_line": 6, "end_line": 11}
}
```

Use the existing heuristic behavior for unsupported files and for the requested
region when a parse cannot establish useful boundaries. Legacy symbol records
use their current fields. Use syntax independently for later valid sections of
an incomplete file. A successful parse with zero declarations yields an empty
symbol list. Full reads, ordinary regex search, and plain `--top` keep their
established paths. [CLI arguments](../../src/cli.rs) · [CLI dispatch](../../src/main.rs) · [JSON output](../../src/output/printer.rs)

## Python implementation

1. **Add the parser and query module.** Use the Tree-sitter Rust bindings and
   `tree-sitter-python` for `.py` and `.pyi`. Put source-span extraction in
   `src/syntax/mod.rs` and the Python query in `src/syntax/python.scm`. Share
   compiled queries inside the process. Keep mutable parsers and cursors local
   to their worker.
   [Tree-sitter Rust API](https://docs.rs/tree-sitter/latest/tree_sitter/) · [Query API](https://tree-sitter.github.io/tree-sitter/using-parsers/queries/4-api.html)

2. **Capture each named declaration and its body.** Start with functions,
   asynchronous functions, classes, methods, and modern `type` aliases. Use the
   name field for the identifier. End function and class headers at the colon.
   Expand a declaration span to include its enclosing `decorated_definition`
   when present. For a generic type alias, capture the identifier inside the
   type wrapper. A function declared directly in a class body is a method.
   A function nested inside that method has its own scope. Deduplicate repeated
   captures by source span and keep distinct overloads in source order.
   [Python grammar node types](https://github.com/tree-sitter/tree-sitter-python/blob/master/src/node-types.json)

   ```scheme
   (function_definition
     name: (identifier) @name
     ":" @header_end
     body: (block) @body) @definition.function

   (class_definition
     name: (identifier) @name
     ":" @header_end
     body: (block) @body) @definition.class

   (import_statement) @import
   (import_from_statement) @import
   ```

3. **Connect the extractor to the current entry points.** Pass the same file
   buffer to extraction and rendering. For `context`, select the smallest
   complete declaration covering the requested line. For `read -s`, merge
   import and header slices in source order with their original line numbers.
   Slice before rendering so a one-line declaration can end at its header.
   Deduplicate overlapping slices. For `symbols`, use the name span for
   navigation and the declaration span for context. Route explicit syntax
   reads ahead of cached heuristic spans in the command dispatch.
   [Context selection](../../src/context.rs) · [Signature selection](../../src/read.rs) · [Current cache lookup](../../src/index/filedata.rs)

4. **Verify Python through the binary.** Use temporary project fixtures with
   these checks.

   | Fixture | Expected result |
   |---|---|
   | Decorated `async def` with parameters split across lines | `symbols` reports the identifier line and column. `context` includes the decorator through the final body line. `read -s` keeps the full header. |
   | Parenthesized import, nested class method, inner function | The import stays complete. Context picks the innermost applicable declaration. |
   | `.pyi` file with `@overload`, inline `...` bodies, and a generic type alias | Each overload has its own span. The alias reports the base identifier and the entire declaration. |
   | Function-looking text in comments and triple-quoted strings | Only actual declarations produce symbol records. A string with a brace leaves neighboring context boundaries intact. |
   | UTF-8 names, CRLF, and a file with an incomplete declaration | Columns refer to bytes. Verified declarations retain valid ranges and the incomplete region uses the heuristic when needed. |
   | Saved edit after `ig index`, including a same-size edit | Each explicit syntax command uses the saved version immediately. |

## Language rollout

Python is the initial release. The next wave covers the languages with
dedicated patterns in `symbols::Lang`. Later waves cover compiled languages,
scripting languages, and developer-facing formats with named declarations. The
candidate packages below were present in the Rust registry on December 11,
2026. Inclusion in a release requires passing the grammar intake checks.
[Existing language dispatch](../../src/symbols.rs) · [Tree-sitter parser catalog](https://github.com/tree-sitter/tree-sitter/wiki/List-of-parsers) · [GitHub Octoverse 2026 language usage](https://blog.github.com/news-insights/octoverse/octoverse-commits-pushes-reach-new-highs-in-2026-as-developers-build-with-agents/)

| Wave | Language | Initial extensions | Candidate Rust grammar | Required named constructs |
|---|---|---|---|---|
| 1 | Python | `.py`, `.pyi` | `tree-sitter-python` | Functions, classes, methods, type aliases |
| 2 | Rust | `.rs` | `tree-sitter-rust` | Functions, methods, structs, enums, traits, type aliases |
| 2 | JavaScript and JSX | `.js`, `.jsx`, `.mjs`, `.cjs` | `tree-sitter-javascript` | Functions, classes, methods, function-valued bindings |
| 2 | TypeScript and TSX | `.ts`, `.tsx`, `.mts`, `.cts` | `tree-sitter-typescript` | JavaScript constructs, interfaces, type aliases, enums |
| 2 | Go | `.go` | `tree-sitter-go` | Functions, receiver methods, named types |
| 2 | PHP | `.php` | `tree-sitter-php` | Functions, methods, classes, interfaces, traits, enums |
| 3 | Java | `.java` | `tree-sitter-java` | Classes, interfaces, enums, records, methods, constructors |
| 3 | C | `.c`, `.h` | `tree-sitter-c` | Function definitions, prototypes, named types, typedefs |
| 3 | C++ | `.cc`, `.cpp`, `.cxx`, `.hh`, `.hpp`, `.hxx` | `tree-sitter-cpp` | Functions, methods, constructors, named types, templates |
| 3 | C# | `.cs` | `tree-sitter-c-sharp` | Types, records, constructors, methods, named properties |
| 3 | Ruby | `.rb` | `tree-sitter-ruby` | Classes, modules, instance and singleton methods |
| 3 | Kotlin | `.kt`, `.kts` | `tree-sitter-kotlin-ng` | Classes, objects, interfaces, functions, type aliases |
| 3 | Swift | `.swift` | `tree-sitter-swift` | Functions, initializers, types, protocols, extension methods |
| 4 | Bash | `.sh`, `.bash` | `tree-sitter-bash` | Functions in Bash-compatible scripts |
| 4 | PowerShell | `.ps1`, `.psm1` | `tree-sitter-powershell` | Functions, filters, classes, methods |
| 4 | Lua | `.lua` | `tree-sitter-lua` | Named functions, methods, function-valued bindings |
| 4 | Scala | `.scala`, `.sc` | `tree-sitter-scala` | Classes, traits, objects, methods, type aliases |
| 4 | Dart | `.dart` | `tree-sitter-dart` | Functions, classes, mixins, extensions, methods |
| 4 | R | `.r`, `.R` | `tree-sitter-r` | Named function assignments |
| 4 | Julia | `.jl` | `tree-sitter-julia` | Long and short function definitions, modules, types |
| 4 | SQL | `.sql` | `tree-sitter-sequel` | Named tables, views, and routines supported by the documented dialect fixtures |
| 4 | HCL and Terraform | `.hcl`, `.tf`, `.tfvars` | `tree-sitter-hcl` | Labeled resources, modules, variables, and outputs |
| 5 | Zig | `.zig` | `tree-sitter-zig` | Functions and named container declarations |
| 5 | Elixir | `.ex`, `.exs` | `tree-sitter-elixir` | Modules, public and private functions, macros |
| 5 | Haskell | `.hs` | `tree-sitter-haskell` | Bindings, type signatures, data types, classes |
| 5 | Perl | `.pl`, `.pm` | `tree-sitter-perl` | Named subroutines and packages |
| 5 | Clojure | `.clj`, `.cljs`, `.cljc` | `tree-sitter-clojure` | Namespaces, named functions, macros, protocols |
| 5 | OCaml | `.ml`, `.mli` | `tree-sitter-ocaml` | Bindings, modules, types, interface signatures |
| 5 | Objective-C | `.m` with explicit language selection | `tree-sitter-objc` | Interfaces, implementations, named methods, functions |
| 5 | F# | `.fs`, `.fsi`, `.fsx` | `tree-sitter-fsharp` | Modules, types, named bindings, members, signatures |
| 5 | MATLAB | `.m` with explicit language selection | `tree-sitter-matlab` | Functions, classes, methods |

Use the TS or TSX parser according to the extension. Use the existing
heuristics for ambiguous extensions until the syntax commands can select a
grammar explicitly. Add that selector when shipping Objective-C and MATLAB.
Document the C grammar as the initial `.h` default and verify the C++ override
when it becomes available. Treat mixed-language templates such as Vue and
Svelte as separate grammar work because their embedded scripts need their own
regions. [TypeScript grammar bindings](https://docs.rs/tree-sitter-typescript/latest/tree_sitter_typescript/)

### Grammar intake and packaging

- Record the package, version, license, ABI, extensions, and supported
  declaration kinds for each grammar in the language registry and fixtures.
  Pin the versions resolved by Cargo. Verify that the grammar loads against
  the chosen Tree-sitter core and that each bundled query compiles. For
  packages with older bindings, check compatibility or select a maintained
  package before adding the grammar. [Tree-sitter ABI compatibility](https://docs.rs/tree-sitter/latest/tree_sitter/constant.LANGUAGE_VERSION.html)
- Add a positive and a false-positive fixture for each promised declaration
  kind. Include an incomplete source fixture per grammar, plus language-specific
  cases such as C declarators, TSX expressions, and PHP tags. Check exact spans
  through the common extraction API and at least one CLI smoke test per
  grammar. Borrow upstream tagging conventions and keep queries focused on the
  ranges `ig` consumes. [Tree-sitter tagging conventions](https://tree-sitter.github.io/tree-sitter/4-code-navigation.html)
- Build accepted grammars into the normal release binary so the documented
  commands work immediately after installation. Record compressed artifact
  size, build time, linker requirements, and startup time as each wave lands.
  Revisit packaging if the measured costs justify separate distributions.
  Build the declared Linux and macOS targets, including the Linux ARM64
  cross-build. Run smoke tests on those architectures with native runners
  or emulation. [Release targets](../../.github/workflows/release.yml)

## Code-aware ranking

1. Use the current search engine to get literal matches across the same file
   scope. Separate BM25 scoring from `--top` truncation and use one ranking
   finalization path for the index and live search. Restrict the first syntax
   ranking mode to case-sensitive fixed strings with `--top N` and full match
   positions. Give an actionable usage error for `-c` and `-l`, whose fast
   paths discard positions. [Current match representation](../../src/search/matcher.rs)
2. Use declaration hints on matching lines across the full candidate list to
   prioritize files before parsing. Fill remaining slots from BM25 order.
   Profile an initial ceiling of 16 files or 512 KiB of source, whichever comes
   first, and set a separate elapsed-time limit using parser and query progress
   callbacks. A candidate outside those limits keeps its lexical score.
   Expose files parsed and budget exhaustion under `--stats`. [Rust parser options](https://docs.rs/tree-sitter/latest/tree_sitter/struct.Parser.html#method.parse_with_options) · [Rust query cursor options](https://docs.rs/tree-sitter/latest/tree_sitter/struct.QueryCursor.html#method.matches_with_options)
3. Promote a file only when a verified name span equals a true match range.
   Revalidate that match against the bytes given to the parser if ranking has
   to reopen the file. Break ties with BM25 and path. Truncate the ranked
   files after promotion. Keep all normal match lines for selected files and
   add metadata to the exact declaration hit. TypeScript function and method
   hits can carry a `role` of `signature` or `implementation`. Prefer the
   implementation over overload signatures within the same file.
4. Test one declaration surrounded by common uses and by comment-only matches.
   Include a case with the true definition below the normal BM25 cutoff, a
   case where the parsing budget runs out, and a same-name case with multiple
   valid definitions. Evaluate exact file and range against a labeled corpus.
   Use a language server for cross-file reference resolution, where syntax
   alone cannot distinguish imported or overloaded symbols.
   [LSP references request](https://github.com/microsoft/language-server-protocol/blob/gh-pages/_specifications/lsp/3.17/language/references.md)

## Opt-in project syntax cache

Pass `--syntax-cache` to the existing watcher to warm syntax entries for
Python, Rust, JavaScript/JSX, TypeScript/TSX, Go, and PHP.
Run it from the project root to warm the cache for the project, or pass a
subdirectory to limit the work. The flag opts in for that invocation. Use it
again when restarting the watcher. `--once` warms or reconciles the cache and
exits after both refreshes finish.

```sh
ig watch . --syntax-cache
ig watch ./src --once --syntax-cache
ig context src/app.py 42 --syntax
```

1. **Reuse the watch loop.** Use its canonical root, directory scope, ignore
   rules, batches, and reconciliation triggers. On startup or `--once`, fill
   missing syntax entries even if the lexical index reports `unchanged`.
   On later batches, reparse changed eligible files and evict entries for
   deleted paths, old names, and files that become ignored or ineligible.
   Reconcile the syntax cache's own paths and content fingerprints after
   missed events, restarts, and ignore-file changes. Use content checks to
   catch edits that preserve size and modification time.
   [Watcher](../../src/watch.rs) · [Shared refresh selection](../../src/index/refresh.rs)
2. **Persist the results of parsing.** Store per-file declaration, import,
   and signature spans in separate files under the existing project's cache
   directory at `syntax/`. Validate each entry by relative path, exact source
   digest, and grammar, query, and format versions. This lets short-lived `ig`
   commands reuse useful ranges across invocations. Keep the opt-in outside
   the lexical index's build options so enabling it requires only a syntax
   warm-up. [Project cache resolver](../../src/util.rs) · [Index publication options](../../src/index/publication.rs)
3. **Validate against the file the command will display.** Read the current
   source once and reuse spans only if the digest and versions match that
   buffer. On a miss or stale entry, parse the same buffer on demand. This
   covers a read immediately after save, before the watch batch runs, and
   reads after the watcher stops. Code ranking can check cached spans against
   the same bytes it uses to verify lexical matches.
4. **Publish safely and report completion.** Feed the syntax cache from the
   shared refresh selection and eligible changes. The current refresh report
   exposes counts, so pass the paths internally. Publish cache entries
   by writing to a temporary file and atomically renaming it after lexical
   publication. Keep parsing outside the lexical writer lock. A machine crash
   can discard syntax entries, which the watcher can rebuild from source.
   In foreground watch mode, report and retry syntax-cache write
   failures independently. For `--once --json`, add a syntax summary with
   updated, removed, and skipped counts. Surface a cache refresh error if the
   requested warm-up fails. Ordinary syntax reads can still parse on demand.

At this stage the watcher parses each changed file once per batch, and cache
hits reuse the resulting spans. If profiling shows that reparsing frequently
edited files dominates watch latency, keep a bounded set of live trees and
their input bytes in the watcher. Incremental parsing then requires computing
the byte and point edit ranges, applying the edit to the old tree, and passing
that tree into the next parse. A cold or evicted file uses a full parse.
[Tree-sitter incremental parsing](https://tree-sitter.github.io/tree-sitter/using-parsers/3-advanced-parsing.html#editing)

**Acceptance checks.** Warm an already indexed project and confirm a second
command reuses its spans. Verify that one edit updates the lexical index and
the syntax entry without reparsing other files. Check an immediate read
ahead of the watcher, a same-size edit with a preserved timestamp, a rename
across extensions, a deletion, an ignore change, scoped `--once`, restart
recovery, and a failed cache write. Measure warm-up and periodic
reconciliation cost on a representative project.

## Performance, freshness, and release checks

- **Direct reads.** Measure cached reads and on-demand parsing separately. Use
  the existing file-size policy as the starting point for syntax workloads
  and fall back to the live heuristic when parsing would exceed the budget.
  Measure large and partially edited files in addition to typical source
  files. The earlier in-memory probe was about 3 ms for one real file and
  120 ms for 64 candidate files using Python bindings.
- **Search freshness.** Indexed candidate selection uses the existing
  watch or explicit refresh workflow. Direct syntax reads validate against
  the file they read, so they can reflect a saved edit before indexed search
  has caught up. [Incremental refresh spec](SPEC-incremental-index-refresh.md)
- **Correctness and latency.** Run `cargo fmt -- --check`,
  `cargo clippy --locked -- -D warnings`, and `cargo test --locked` on a supported
  build host. Compare normal search and legacy output with v2.5.1 fixtures.
  Record p50 and p95 for direct reads and ranked searches, index build and
  refresh timings, and release binary sizes.
- **CI and release binaries.** Ubuntu runs the full regression suite. Native
  macOS also runs the syntax, ranking, and watcher integration suites. Before
  a release draft is created, each staged Linux and macOS binary runs
  [the syntax smoke test](../../scripts/smoke-syntax.sh) on its target
  architecture. It checks one-off symbol extraction across all bundled grammars,
  cache population and reuse, verified definition metadata, and retained calls.
- **Agent outcomes.** Rerun matched coding tasks for finding a Python
  declaration, reading a complete signature, and opening an exact context
  block after an edit. Add analogous tasks for each language wave. Use the same
  model and prompts in both arms. Compare task success, files opened, follow-up
  tool calls, actual model tokens, and end-to-end wall time. Require correct
  spans and preserved task success. Use the observed call and latency results
  to decide whether to expand default syntax use.

## Delivery order

| Milestone | Ready when |
|---|---|
| Python single-file syntax | The three commands pass the Python fixtures on fresh files and after saved edits, and the release binary passes the platform smoke tests. |
| Opt-in project syntax cache | The watcher and `--once` warm and refresh eligible spans. Direct reads reuse verified entries and return current spans during the debounce window. |
| Existing language parity | Rust, JavaScript/JSX, TypeScript/TSX, Go, and PHP pass their fixtures through the same API and CLI. |
| Opt-in code ranking | Definitions can move ahead of incidental mentions, truncation counts files, and budget exhaustion is visible in stats. |
| Remaining language waves | Each grammar passes the intake checks and release binaries advertise only verified coverage. |
| Broader symbol scans or incremental parsing | Measurements justify bulk syntax extraction or retaining a bounded set of live trees in the watcher. |
