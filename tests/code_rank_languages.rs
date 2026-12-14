use std::fs;
use std::path::Path;

use serde_json::{Value, json};

#[path = "support/syntax.rs"]
mod syntax;

use syntax::{command, json_lines, json_value, package_project};

struct Fixture {
    extension: &'static str,
    name: &'static str,
    kind: &'static str,
    source: &'static str,
    call: &'static str,
    reference_line: usize,
    name_line: usize,
    start_line: usize,
    end_line: usize,
}

const CLASS_COMPONENT: Fixture = Fixture {
    extension: "jsx",
    name: "ProfilerDemo",
    kind: "class",
    source: concat!(
        "const preview = () => <ProfilerDemo />;\n",
        "\n",
        "export class ProfilerDemo extends Component {\n",
        "  render() {\n",
        "    return <div class=\"foo\">Profiler</div>;\n",
        "  }\n",
        "}\n",
    ),
    call: "<ProfilerDemo />;",
    reference_line: 1,
    name_line: 3,
    start_line: 3,
    end_line: 7,
};

const FIXTURES: &[Fixture] = &[
    Fixture {
        extension: "rs",
        name: "refresh_paths",
        kind: "function",
        source: "fn run() { let _ = refresh_paths(); }\n\n#[inline]\npub(crate) async fn refresh_paths() -> usize { 1 }\n",
        call: "let _ = refresh_paths();",
        reference_line: 1,
        name_line: 4,
        start_line: 3,
        end_line: 4,
    },
    Fixture {
        extension: "rs",
        name: "FETCH_LIMIT",
        kind: "const",
        source: "fn run() { let _ = FETCH_LIMIT; }\n\n#[cfg(unix)]\npub(crate) const FETCH_LIMIT: usize = 1;\n",
        call: "let _ = FETCH_LIMIT;",
        reference_line: 1,
        name_line: 4,
        start_line: 3,
        end_line: 4,
    },
    Fixture {
        extension: "rs",
        name: "FETCH_STATE",
        kind: "static",
        source: "fn run() { let _ = FETCH_STATE; }\n\nstatic FETCH_STATE: usize = 1;\n",
        call: "let _ = FETCH_STATE;",
        reference_line: 1,
        name_line: 3,
        start_line: 3,
        end_line: 3,
    },
    Fixture {
        extension: "rs",
        name: "fetch_rule",
        kind: "macro",
        source: "// Call fetch_rule!() here.\n\n#[macro_export]\nmacro_rules! fetch_rule { () => { 1 }; }\n",
        call: "fetch_rule!();",
        reference_line: 1,
        name_line: 4,
        start_line: 3,
        end_line: 4,
    },
    Fixture {
        extension: "ts",
        name: "refreshPaths",
        kind: "function",
        source: "const result = refreshPaths('src');\n\nexport function refreshPaths(\n  root: string,\n): string {\n  return root;\n}\n",
        call: "refreshPaths('tests');",
        reference_line: 1,
        name_line: 3,
        start_line: 3,
        end_line: 7,
    },
    Fixture {
        extension: "tsx",
        name: "PathCard",
        kind: "function",
        source: "const demo = <PathCard path='src' />;\n\nexport const PathCard = ({ path }: { path: string }) => (\n  <article>{path}</article>\n);\n",
        call: "<PathCard path='tests' />;",
        reference_line: 1,
        name_line: 3,
        start_line: 3,
        end_line: 5,
    },
    Fixture {
        extension: "ts",
        name: "PathStore",
        kind: "class",
        source: "const demo = new PathStore<string>();\n\nexport const PathStore = class<T> {\n  read(path: T): T { return path; }\n};\n",
        call: "new PathStore();",
        reference_line: 1,
        name_line: 3,
        start_line: 3,
        end_line: 5,
    },
    Fixture {
        extension: "tsx",
        name: "ClassCard",
        kind: "class",
        source: "const demo = <ClassCard />;\n\nexport const ClassCard = class {\n  render() { return <article />; }\n};\n",
        call: "<ClassCard />;",
        reference_line: 1,
        name_line: 3,
        start_line: 3,
        end_line: 5,
    },
    Fixture {
        extension: "js",
        name: "refreshPaths",
        kind: "function",
        source: "const result = refreshPaths('src');\n\nexport function refreshPaths(\n  root,\n) {\n  return root;\n}\n",
        call: "refreshPaths('tests');",
        reference_line: 1,
        name_line: 3,
        start_line: 3,
        end_line: 7,
    },
    Fixture {
        extension: "jsx",
        name: "PathCard",
        kind: "function",
        source: "const demo = <PathCard path='src' />;\n\nexport const PathCard = ({ path }) => (\n  <article>{path}</article>\n);\n",
        call: "<PathCard path='tests' />;",
        reference_line: 1,
        name_line: 3,
        start_line: 3,
        end_line: 5,
    },
    CLASS_COMPONENT,
    Fixture {
        extension: "js",
        ..CLASS_COMPONENT
    },
    Fixture {
        extension: "cjs",
        name: "resolveModule",
        kind: "function",
        source: "exports.resolveModule('src');\n\nexports.resolveModule = function resolve(name) {\n  return name;\n};\n",
        call: "exports.resolveModule('tests');",
        reference_line: 1,
        name_line: 3,
        start_line: 3,
        end_line: 5,
    },
    Fixture {
        extension: "mjs",
        name: "streamPaths",
        kind: "function",
        source: "const stream = streamPaths('src');\n\nexport function* streamPaths(root) {\n  yield root;\n}\n",
        call: "streamPaths('tests');",
        reference_line: 1,
        name_line: 3,
        start_line: 3,
        end_line: 5,
    },
    Fixture {
        extension: "go",
        name: "RefreshPaths",
        kind: "method",
        source: "package navigation\n\nfunc use(s *Store[string]) { _ = s.RefreshPaths(\"src\") }\n\ntype Store[T any] struct {}\n\nfunc (s *Store[T]) RefreshPaths(\n  root T,\n) T {\n  return root\n}\n",
        call: "_ = s.RefreshPaths(\"tests\")",
        reference_line: 3,
        name_line: 7,
        start_line: 7,
        end_line: 11,
    },
    Fixture {
        extension: "php",
        name: "resolveConfigPath",
        kind: "function",
        source: concat!(
            "<?php\n",
            "namespace Fixture;\n",
            "resolveConfigPath('src');\n",
            "\n",
            "function &resolveConfigPath(\n",
            "    string $path,\n",
            "): string {\n",
            "    return $path;\n",
            "}\n",
        ),
        call: "resolveConfigPath('tests');",
        reference_line: 3,
        name_line: 5,
        start_line: 5,
        end_line: 9,
    },
];

fn search(root: &Path, name: &str, flags: &[&str]) -> Vec<Value> {
    json_lines(
        command(root, ".ig")
            .env("IG_LOCAL_INDEX", "0")
            .env("IG_SEMANTIC", "0")
            .args(["search", "-F", "-w", "--json"])
            .args(flags)
            .args([name, "src/"]),
    )
}

fn warm_syntax(root: &Path) -> Value {
    json_value(
        command(root, ".ig")
            .env("IG_LOCAL_INDEX", "0")
            .env("IG_SEMANTIC", "0")
            .args(["watch", ".", "--once", "--syntax-cache", "--json"]),
    )
}

#[test]
fn supported_languages_rank_definitions_and_retain_calls_in_cold_and_warm_searches() {
    for fixture in FIXTURES {
        let project = package_project();
        let root = project.path();
        fs::create_dir(root.join("src")).unwrap();
        let declaration = format!("src/definition.{}", fixture.extension);
        let calls = format!("src/calls.{}", fixture.extension);
        fs::write(root.join(&declaration), fixture.source).unwrap();
        let call_sites = format!("{}\n", fixture.call).repeat(20);
        let call_source = match fixture.extension {
            "rs" => format!("fn call() {{\n{call_sites}}}\n"),
            "go" => format!(
                "package navigation\n\nfunc testCalls(s *Store[string]) {{\n{call_sites}}}\n"
            ),
            "php" => format!("<?php\n{call_sites}"),
            _ => call_sites,
        };
        fs::write(root.join(&calls), call_source).unwrap();
        for index in 0..4 {
            fs::write(root.join(format!("src/readme-{index}.txt")), "Unrelated\n").unwrap();
        }

        let plain = search(root, fixture.name, &["--no-index", "--top", "1"]);
        assert_eq!(plain[0]["file"], calls, "{}", fixture.extension);
        assert!(plain.iter().all(|hit| hit.get("definitions").is_none()));

        let mut cold = search(
            root,
            fixture.name,
            &["--no-index", "--top", "2", "--rank", "code", "--stats"],
        );
        let cold_stats = cold.pop().unwrap();
        assert_eq!(cold_stats["_stats"]["used_index"], false);
        assert_eq!(cold_stats["_stats"]["code_rank"]["cache_hits"], 0);
        let exhausted = cold_stats["_stats"]["code_rank"]["budget_exhausted"]
            .as_bool()
            .unwrap();
        assert!(
            exhausted
                || cold_stats["_stats"]["code_rank"]["files_parsed"]
                    .as_u64()
                    .unwrap()
                    > 0
        );

        let warmup = warm_syntax(root);
        assert_eq!(warmup["syntax"]["updated"], 2);
        let mut warm = search(
            root,
            fixture.name,
            &["--top", "2", "--rank", "code", "--stats"],
        );
        let warm_stats = warm.pop().unwrap();
        assert_eq!(warm_stats["_stats"]["used_index"], true);
        assert_eq!(warm_stats["_stats"]["code_rank"]["cache_hits"], 2);
        assert_eq!(warm_stats["_stats"]["code_rank"]["files_parsed"], 0);
        assert_eq!(
            warm[0]["file"], declaration,
            "{}: {warm_stats}",
            fixture.extension
        );
        assert_eq!(warm[0]["line"], fixture.name_line);
        let definitions = warm[0]["definitions"].as_array().unwrap();
        assert_eq!(definitions.len(), 1);
        assert_eq!(definitions[0]["name"], fixture.name);
        assert_eq!(definitions[0]["kind"], fixture.kind);
        let source_line = fixture.source.lines().nth(fixture.name_line - 1).unwrap();
        let name_start = source_line.find(fixture.name).unwrap() + 1;
        assert_eq!(
            definitions[0]["name_range"],
            json!({
                "line": fixture.name_line,
                "start_byte_column": name_start,
                "end_byte_column": name_start + fixture.name.len(),
            })
        );
        assert_eq!(
            definitions[0]["definition_range"],
            json!({"start_line":fixture.start_line,"end_line":fixture.end_line})
        );
        let reference = fixture
            .source
            .lines()
            .nth(fixture.reference_line - 1)
            .unwrap();
        assert_eq!(
            warm[1],
            json!({"file":declaration,"line":fixture.reference_line,"text":reference})
        );
        assert_eq!(warm.len(), 22);
        assert!(
            warm[2..]
                .iter()
                .all(|hit| hit["file"] == calls && hit.get("definitions").is_none())
        );

        let mut warm_live = search(
            root,
            fixture.name,
            &["--no-index", "--top", "2", "--rank", "code", "--stats"],
        );
        let live_stats = warm_live.pop().unwrap();
        assert_eq!(live_stats["_stats"]["used_index"], false);
        assert_eq!(
            live_stats["_stats"]["code_rank"],
            warm_stats["_stats"]["code_rank"]
        );
        assert_eq!(warm_live, warm, "{}", fixture.extension);

        if exhausted {
            // Cold query initialization in debug builds can use up the budget.
            // All lexical hits must still survive, including calls in either file.
            assert_eq!(
                lexical_hits(&cold),
                lexical_hits(&warm),
                "{}",
                fixture.extension
            );
            if let Some(verified) = cold.iter().find(|hit| hit.get("definitions").is_some()) {
                assert_eq!(verified, &warm[0], "{}", fixture.extension);
            }
        } else {
            assert_eq!(warm, cold, "{}", fixture.extension);
        }
    }
}

#[test]
fn typescript_rank_puts_implementations_before_overload_signatures() {
    let project = package_project();
    let root = project.path();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(
        root.join("src/overloads.ts"),
        concat!(
            "export function accept(value: string): string;\n",
            "export function accept(value: number): number;\n",
            "export function accept(value: string | number) {\n",
            "    return value;\n",
            "}\n",
            "const example = accept('a');\n",
            "class Store {\n",
            "    lookup(value: string): string;\n",
            "    lookup(value: number): number; lookup(value: string | number) { return value; }\n",
            "}\n",
            "new Store().lookup(1);\n",
        ),
    )
    .unwrap();
    assert_eq!(warm_syntax(root)["syntax"]["updated"], 1);

    let flags = ["--no-index", "--rank", "code", "--top", "1", "--stats"];
    let mut functions = search(root, "accept", &flags);
    assert_eq!(
        functions.pop().unwrap()["_stats"]["code_rank"]["cache_hits"],
        1
    );
    assert_eq!(functions.len(), 4);
    for (hit, line, role, end) in [
        (&functions[0], 3, "implementation", 5),
        (&functions[1], 1, "signature", 1),
        (&functions[2], 2, "signature", 2),
    ] {
        assert_eq!(hit["line"], line);
        assert_eq!(hit["definitions"][0]["kind"], "function");
        assert_eq!(hit["definitions"][0]["role"], role);
        assert_eq!(
            hit["definitions"][0]["definition_range"],
            json!({"start_line":line,"end_line":end})
        );
    }
    assert_eq!(functions[3]["line"], 6);
    assert!(functions[3].get("definitions").is_none());

    let mut methods = search(root, "lookup", &flags);
    assert_eq!(
        methods.pop().unwrap()["_stats"]["code_rank"]["cache_hits"],
        1
    );
    assert_eq!(methods.len(), 3);
    assert_eq!(methods[0]["line"], 9);
    let definitions = methods[0]["definitions"].as_array().unwrap();
    assert_eq!(definitions.len(), 2);
    assert_eq!(definitions[0]["kind"], "method");
    assert_eq!(definitions[0]["role"], "implementation");
    assert_eq!(definitions[1]["role"], "signature");
    assert_eq!(methods[1]["line"], 8);
    assert_eq!(methods[1]["definitions"][0]["role"], "signature");
    assert_eq!(methods[2]["line"], 11);
    assert!(methods[2].get("definitions").is_none());

    let text = command(root, ".ig")
        .env("IG_LOCAL_INDEX", "0")
        .env("IG_SEMANTIC", "0")
        .args([
            "search",
            "-F",
            "-w",
            "--no-index",
            "--rank",
            "code",
            "--top",
            "1",
            "accept",
            "src/",
        ])
        .output()
        .unwrap();
    assert!(
        text.status.success(),
        "{}",
        String::from_utf8_lossy(&text.stderr)
    );
    let text = String::from_utf8(text.stdout).unwrap();
    let hits: Vec<_> = text
        .lines()
        .filter(|line| line.contains("accept"))
        .collect();
    assert_eq!(hits.len(), 4, "{text}");
    assert!(
        hits[0].ends_with("[function implementation, lines 3-5]"),
        "{text}"
    );
    assert!(
        hits[1].ends_with("[function signature, lines 1-1]"),
        "{text}"
    );
    assert!(
        hits[2].ends_with("[function signature, lines 2-2]"),
        "{text}"
    );
    assert!(hits[3].ends_with("const example = accept('a');"), "{text}");
}

fn lexical_hits(rows: &[Value]) -> Vec<(&str, u64, &str)> {
    let mut hits: Vec<_> = rows
        .iter()
        .map(|row| {
            (
                row["file"].as_str().unwrap(),
                row["line"].as_u64().unwrap(),
                row["text"].as_str().unwrap(),
            )
        })
        .collect();
    hits.sort_unstable();
    hits
}
