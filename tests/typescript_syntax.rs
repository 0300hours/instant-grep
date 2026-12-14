use std::fs;

use serde_json::json;

#[path = "support/syntax.rs"]
mod syntax;

use syntax::{header_line, ig_syntax_with_local_state as ig, names_and_kinds, package_project};

#[test]
fn typescript_type_declarations_overloads_and_decorators_have_exact_ranges() {
    let root = package_project();
    let source = concat!(
        "import type {\n",
        "  Options,\n",
        "} from './options';\n",
        "// function decoy(): string { return 'no'; }\n",
        "export interface Reader<T> {\n",
        "  read<U>(item: U): T;\n",
        "}\n",
        "export type Result<T> = T | undefined;\n",
        "@sealed\n",
        "export class Catalog<T> {\n",
        "  @trace\n",
        "  café(\n",
        "    raw: unknown,\n",
        "  ): T {\n",
        "    const coerced = <T>raw;\n",
        "    function nested(value: T): T {\n",
        "      return value;\n",
        "    }\n",
        "    return nested(coerced);\n",
        "  }\n",
        "}\n",
        "export function convert(input: string): string;\n",
        "export function convert(input: number): number;\n",
        "export function convert(input: number | string) {\n",
        "  return input;\n",
        "}\n",
        "export declare function external<T>(value: T): T;\n",
        "export namespace Net {\n",
        "  export enum State { ready, closed }\n",
        "  export abstract class Peer {\n",
        "    abstract close(): void;\n",
        "    #produce = function* () { yield 1; };\n",
        "  }\n",
        "}\n",
    );
    fs::write(root.path().join("catalog.ts"), source).unwrap();

    let symbols = ig(root.path(), &["symbols", "catalog.ts"]);
    assert_eq!(
        names_and_kinds(&symbols),
        [
            ("Reader", "interface"),
            ("read", "method"),
            ("Result", "type_alias"),
            ("Catalog", "class"),
            ("café", "method"),
            ("nested", "function"),
            ("convert", "function"),
            ("convert", "function"),
            ("convert", "function"),
            ("external", "function"),
            ("Net", "namespace"),
            ("State", "enum"),
            ("Peer", "class"),
            ("close", "method"),
            ("#produce", "method"),
        ]
    );
    assert_eq!(symbols[3]["symbol"], "export class Catalog<T> {");
    assert_eq!(
        symbols[4]["name_range"],
        json!({"line": 12, "start_byte_column": 3, "end_byte_column": 8})
    );
    assert_eq!(
        symbols[4]["definition_range"],
        json!({"start_line": 11, "end_line": 20})
    );

    let headers = ig(root.path(), &["read", "catalog.ts", "-s"]);
    for (line, text) in [
        (3, "} from './options';"),
        (6, "  read<U>(item: U): T"),
        (8, "export type Result<T> = T | undefined;"),
        (9, "@sealed"),
        (11, "  @trace"),
        (14, "  ): T {"),
        (16, "    function nested(value: T): T {"),
        (22, "export function convert(input: string): string;"),
        (27, "export declare function external<T>(value: T): T;"),
        (29, "  export enum State {"),
        (32, "    #produce = function* () {"),
    ] {
        assert_eq!(header_line(&headers, line), Some(text));
    }
    for line in [4, 15, 17, 19, 25] {
        assert_eq!(header_line(&headers, line), None);
    }

    for (line, start, end) in [("17", 16, 18), ("19", 11, 20), ("10", 9, 21)] {
        let context = ig(root.path(), &["context", "catalog.ts", line]);
        assert_eq!(context[0]["start"], start, "at line {line}");
        assert_eq!(context[0]["end"], end, "at line {line}");
    }
}

#[test]
fn tsx_bindings_capture_generic_and_named_components_without_render_bodies() {
    let root = package_project();
    let source = concat!(
        "import { Fragment } from 'react';\n",
        "export interface Props<T> {\n",
        "  value: T;\n",
        "}\n",
        "export const Card = <T,>({ value }: Props<T>) => (\n",
        "  <Fragment>\n",
        "    <span>{String(value)}</span>\n",
        "  </Fragment>\n",
        ");\n",
        "const build = function local(value: string) {\n",
        "  return <em>{value}</em>;\n",
        "};\n",
        "const left = () => <i />, right = () => <i />;\n",
    );
    fs::write(root.path().join("view.tsx"), source).unwrap();

    let symbols = ig(root.path(), &["symbols", "view.tsx"]);
    assert_eq!(
        names_and_kinds(&symbols),
        [
            ("Props", "interface"),
            ("Card", "function"),
            ("build", "function"),
            ("left", "function"),
            ("right", "function"),
        ]
    );
    assert_eq!(
        symbols[1]["name_range"],
        json!({"line": 5, "start_byte_column": 14, "end_byte_column": 18})
    );
    assert_eq!(
        symbols[1]["definition_range"],
        json!({"start_line": 5, "end_line": 9})
    );

    let headers = ig(root.path(), &["read", "view.tsx", "-s"]);
    assert_eq!(
        header_line(&headers, 5),
        Some("export const Card = <T,>({ value }: Props<T>) =>")
    );
    assert_eq!(
        header_line(&headers, 10),
        Some("const build = function local(value: string) {")
    );
    assert_eq!(header_line(&headers, 7), None);
    assert_eq!(header_line(&headers, 11), None);

    let context = ig(root.path(), &["context", "view.tsx", "7"]);
    assert_eq!(context[0]["start"], 5);
    assert_eq!(context[0]["end"], 9);
    assert_eq!(
        context[0]["lines"][2]["text"],
        "    <span>{String(value)}</span>"
    );
}

#[test]
fn class_expression_symbols_use_the_exported_binding_and_its_ranges() {
    let root = package_project();
    let source = concat!(
        "export const Store = class LocalStore {\n",
        "  read(): string {\n",
        "    return '';\n",
        "  }\n",
        "};\n",
    );
    for file in ["store.ts", "store.tsx"] {
        fs::write(root.path().join(file), source).unwrap();

        let symbols = ig(root.path(), &["symbols", file]);
        assert_eq!(
            names_and_kinds(&symbols),
            [("Store", "class"), ("read", "method")]
        );
        assert_eq!(
            symbols[0]["name_range"],
            json!({"line": 1, "start_byte_column": 14, "end_byte_column": 19})
        );
        assert_eq!(
            symbols[0]["definition_range"],
            json!({"start_line": 1, "end_line": 5})
        );

        let headers = ig(root.path(), &["read", file, "-s"]);
        assert_eq!(
            header_line(&headers, 1),
            Some("export const Store = class LocalStore {")
        );
        assert_eq!(header_line(&headers, 3), None);

        let context = ig(root.path(), &["context", file, "1"]);
        assert_eq!(context[0]["start"], 1);
        assert_eq!(context[0]["end"], 5);
    }
}

#[test]
fn typescript_module_and_declaration_suffixes_select_the_typescript_grammar() {
    let root = package_project();
    for file in [
        "module.mts",
        "module.cts",
        "types.d.ts",
        "types.d.mts",
        "types.d.cts",
    ] {
        let source = if file.starts_with("types.") {
            "declare function convert(value: unknown): number;"
        } else {
            "export function convert(value: unknown) { return <number>value; }"
        };
        fs::write(root.path().join(file), source).unwrap();

        let symbols = ig(root.path(), &["symbols", file]);
        assert_eq!(names_and_kinds(&symbols), [("convert", "function")]);
        assert_eq!(
            symbols[0]["definition_range"],
            json!({"start_line": 1, "end_line": 1})
        );
    }
}
