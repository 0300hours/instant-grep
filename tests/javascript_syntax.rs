use std::fs;

use serde_json::json;

#[path = "support/syntax.rs"]
mod syntax;

use syntax::{
    command, header_line, ig_syntax_with_local_state as ig, json_lines, json_value,
    names_and_kinds, package_project,
};

#[test]
fn javascript_symbols_keep_export_and_decorator_extents() {
    let root = package_project();
    let source = concat!(
        "import {\n",
        "  join,\n",
        "} from 'node:path';\n",
        "const text = 'function fake() {}';\n",
        "@sealed\n",
        "export class Café {\n",
        "  @audit\n",
        "  async load(path) {\n",
        "    function normalize(input) {\n",
        "      return join(input);\n",
        "    }\n",
        "    return await read(normalize(path));\n",
        "  }\n",
        "  #listener = (value) => value.ready;\n",
        "}\n",
        "const Factory = class {\n",
        "  create() { return new Café(); }\n",
        "};\n",
        "export function* counter(max) {\n",
        "  yield max;\n",
        "}\n",
    );
    fs::write(root.path().join("catalog.js"), source).unwrap();

    let symbols = ig(root.path(), &["symbols", "catalog.js"]);
    assert_eq!(
        names_and_kinds(&symbols),
        [
            ("Café", "class"),
            ("load", "method"),
            ("normalize", "function"),
            ("#listener", "method"),
            ("Factory", "class"),
            ("create", "method"),
            ("counter", "function"),
        ]
    );
    assert_eq!(
        symbols[0]["name_range"],
        json!({"line": 6, "start_byte_column": 14, "end_byte_column": 19})
    );
    assert_eq!(symbols[0]["symbol"], "export class Café {");
    assert_eq!(symbols[1]["symbol"], "async load(path) {");
    assert_eq!(
        symbols[1]["definition_range"],
        json!({"start_line": 7, "end_line": 13})
    );

    let headers = ig(root.path(), &["read", "catalog.js", "-s"]);
    for (line, expected) in [
        (3, "} from 'node:path';"),
        (5, "@sealed"),
        (7, "  @audit"),
        (9, "    function normalize(input) {"),
        (14, "  #listener = (value) =>"),
        (16, "const Factory = class {"),
        (17, "  create() {"),
        (19, "export function* counter(max) {"),
    ] {
        assert_eq!(header_line(&headers, line), Some(expected));
    }
    for line in [4, 10, 12, 20] {
        assert_eq!(header_line(&headers, line), None);
    }

    for (line, start, end) in [("10", 9, 11), ("12", 7, 13)] {
        let context = ig(root.path(), &["context", "catalog.js", line]);
        assert_eq!(context[0]["start"], start, "at line {line}");
        assert_eq!(context[0]["end"], end, "at line {line}");
    }

    fs::write(root.path().join("catalog.mjs"), source).unwrap();
    let esm = ig(root.path(), &["symbols", "catalog.mjs"]);
    assert_eq!(names_and_kinds(&esm), names_and_kinds(&symbols));
}

#[test]
fn jsx_components_keep_their_binding_and_skip_render_bodies() {
    let root = package_project();
    let source = concat!(
        "import { Fragment } from 'react';\n",
        "const View = ({ title }) => (\n",
        "  <Fragment>\n",
        "    <h1>{title}</h1>\n",
        "  </Fragment>\n",
        ");\n",
        "export default function Page(props) {\n",
        "  const render = () => <View title={props.title} />;\n",
        "  return (\n",
        "    <main>{render()}</main>\n",
        "  );\n",
        "}\n",
    );
    fs::write(root.path().join("view.jsx"), source).unwrap();

    let symbols = ig(root.path(), &["symbols", "view.jsx"]);
    assert_eq!(
        names_and_kinds(&symbols),
        [
            ("View", "function"),
            ("Page", "function"),
            ("render", "function"),
        ]
    );
    assert_eq!(
        symbols[0]["name_range"],
        json!({"line": 2, "start_byte_column": 7, "end_byte_column": 11})
    );
    assert_eq!(
        symbols[0]["definition_range"],
        json!({"start_line": 2, "end_line": 6})
    );

    let headers = ig(root.path(), &["read", "view.jsx", "-s"]);
    assert_eq!(
        header_line(&headers, 2),
        Some("const View = ({ title }) =>")
    );
    assert_eq!(header_line(&headers, 8), Some("  const render = () =>"));
    assert_eq!(header_line(&headers, 4), None);
    assert_eq!(header_line(&headers, 10), None);

    let context = ig(root.path(), &["context", "view.jsx", "4"]);
    assert_eq!(context[0]["start"], 2);
    assert_eq!(context[0]["end"], 6);
    assert_eq!(context[0]["lines"][2]["text"], "    <h1>{title}</h1>");
}

#[test]
fn jsx_class_attribute_recovers_the_class_and_method_with_original_source() {
    let root = package_project();
    let source = concat!(
        "exports.prepare = () => true;\n",
        "export default class ProfilerDemo {\n",
        "  render() {\n",
        "    return <div class=\"foo\">Profiler</div>;\n",
        "  }\n",
        "}\n",
        "const Panel = class {\n",
        "  render() { return <section class=\"panel\"><span class = \"label\" /></section>; }\n",
        "};\n",
        "const Badge = () => <span class=\"tag\" />;\n",
    );
    fs::write(root.path().join("profiler.jsx"), source).unwrap();

    let symbols = ig(root.path(), &["symbols", "profiler.jsx"]);
    assert_eq!(
        names_and_kinds(&symbols),
        [
            ("prepare", "function"),
            ("ProfilerDemo", "class"),
            ("render", "method"),
            ("Panel", "class"),
            ("render", "method"),
            ("Badge", "function")
        ]
    );
    assert_eq!(
        symbols[1]["definition_range"],
        json!({"start_line": 2, "end_line": 6})
    );
    assert_eq!(symbols[3]["symbol"], "const Panel = class {");
    assert_eq!(
        symbols[3]["definition_range"],
        json!({"start_line": 7, "end_line": 9})
    );
    assert_eq!(
        symbols[4]["name_range"],
        json!({"line": 8, "start_byte_column": 3, "end_byte_column": 9})
    );
    assert_eq!(symbols[5]["symbol"], "const Badge = () =>");
    let headers = ig(root.path(), &["read", "profiler.jsx", "-s"]);
    assert_eq!(header_line(&headers, 3), Some("  render() {"));
    assert_eq!(header_line(&headers, 4), None);
    assert_eq!(header_line(&headers, 8), Some("  render() {"));
    assert_eq!(header_line(&headers, 10), Some("const Badge = () =>"));

    let context = ig(root.path(), &["context", "profiler.jsx", "4"]);
    assert_eq!(context[0]["start"], 3);
    assert_eq!(context[0]["end"], 5);
    assert_eq!(
        context[0]["lines"][1]["text"],
        "    return <div class=\"foo\">Profiler</div>;"
    );
}

#[test]
fn jsx_class_recovery_retains_complete_declarations_in_a_broken_file() {
    let project = package_project();
    let root = project.path();
    let source = concat!(
        "export function PartialView() {\n",
        "  return <div class=\"valid\" />;\n",
        "}\n",
        "module . exports.renderPanel = () => <section class=\"export\" />;\n",
        "mock.exports.ignored = () => <div class=\"mock\" />;\n",
        "function scope(exports) {\n",
        "  exports.inner = () => <div class=\"nested\" />;\n",
        "}\n",
        "function BrokenView() {\n",
        "  const missing = ;\n",
        "  return <div class=\"valid\" />;\n",
        "}\n",
        "function BrokenAttribute() { return <div class= />; }\n",
        "function TypedLookalike(input: string) {\n",
        "  return <div data-class=\"example\" title=\"class\" />;\n",
        "}\n",
        "const unfinished =\n",
    );
    fs::write(root.join("mixed.jsx"), source).unwrap();
    for i in 0..4 {
        fs::write(root.join(format!("unrelated-{i}.txt")), "unrelated text\n").unwrap();
    }

    let cold_symbols = ig(root, &["symbols", "mixed.jsx"]);
    assert_eq!(
        names_and_kinds(&cold_symbols),
        [
            ("PartialView", "function"),
            ("renderPanel", "function"),
            ("scope", "function"),
        ]
    );
    assert_eq!(
        cold_symbols[0]["definition_range"],
        json!({"start_line": 1, "end_line": 3})
    );
    assert_eq!(
        cold_symbols[1]["symbol"],
        "module . exports.renderPanel = () =>"
    );
    assert_eq!(
        cold_symbols[1]["definition_range"],
        json!({"start_line": 4, "end_line": 4})
    );

    let search = |name, flags: &[&str]| {
        json_lines(
            command(root, ".ig")
                .env("IG_LOCAL_INDEX", "0")
                .args([
                    "search", "-F", "-w", "--top", "1", "--rank", "code", "--stats", "--json",
                ])
                .args(flags)
                .args([name, "."]),
        )
    };
    let mut cold = search("PartialView", &["--no-index"]);
    let cold_stats = cold.pop().unwrap();
    let cold_rank = &cold_stats["_stats"]["code_rank"];
    let budget_exhausted = cold_rank["budget_exhausted"].as_bool().unwrap();
    assert_eq!(cold_rank["cache_hits"], 0);
    assert!(budget_exhausted || cold_rank["files_parsed"] == 1);

    let warmed = json_value(command(root, ".ig").env("IG_LOCAL_INDEX", "0").args([
        "watch",
        ".",
        "--once",
        "--syntax-cache",
        "--json",
    ]));
    assert_eq!(warmed["syntax"]["updated"], 1);
    assert_eq!(ig(root, &["symbols", "mixed.jsx"]), cold_symbols);

    let mut warm = search("PartialView", &[]);
    let warm_stats = warm.pop().unwrap();
    assert_eq!(warm_stats["_stats"]["used_index"], true);
    assert_eq!(warm_stats["_stats"]["code_rank"]["cache_hits"], 1);
    assert_eq!(warm_stats["_stats"]["code_rank"]["files_parsed"], 0);
    assert_eq!(
        warm[0]["definitions"][0]["definition_range"],
        cold_symbols[0]["definition_range"]
    );
    if !budget_exhausted {
        assert_eq!(cold, warm);
    }
    assert!(search("BrokenView", &[])[0].get("definitions").is_none());
    assert_eq!(
        search("renderPanel", &[])[0]["definitions"][0]["name"],
        "renderPanel"
    );
}

#[test]
fn commonjs_imports_and_exported_functions_use_static_module_scope_forms() {
    let root = package_project();
    let source = concat!(
        "const { readFile } = require('node:fs');\n",
        "var options = require('./defaults');\n",
        "require('./global');\n",
        "const combined = require('./extra'), helper = () => true;\n",
        "const dynamic = require(name);\n",
        "const objectRequire = loader.require('./elsewhere');\n",
        "exports.publish = function implementation(value) { return value; };\n",
        "module . exports.subscribe = (key) => key;\n",
        "mock.exports.ignored = () => true;\n",
        "function scope(exports) {\n",
        "  exports.inner = () => true;\n",
        "}\n",
        "exports['dynamic'] = () => true;\n",
        "require?.('./maybe');\n",
    );
    fs::write(root.path().join("module.cjs"), source).unwrap();

    let symbols = ig(root.path(), &["symbols", "module.cjs"]);
    assert_eq!(
        names_and_kinds(&symbols),
        [
            ("helper", "function"),
            ("publish", "function"),
            ("subscribe", "function"),
            ("scope", "function"),
        ]
    );
    let headers = ig(root.path(), &["read", "module.cjs", "-s"]);
    for (line, expected) in [
        (1, "const { readFile } = require('node:fs');"),
        (2, "var options = require('./defaults');"),
        (3, "require('./global');"),
        (4, "helper = () =>"),
        (7, "exports.publish = function implementation(value) {"),
        (8, "module . exports.subscribe = (key) =>"),
    ] {
        assert_eq!(header_line(&headers, line), Some(expected));
    }
    for line in [5, 6, 9, 11, 13, 14] {
        assert_eq!(header_line(&headers, line), None);
    }
}
