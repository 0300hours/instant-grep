use std::fs;

use serde_json::json;

#[path = "support/syntax.rs"]
mod syntax;

use syntax::{header_line, ig_syntax_with_local_state as ig, names_and_kinds, package_project};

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
