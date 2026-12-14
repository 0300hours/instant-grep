use std::fs;

use serde_json::json;
use tempfile::TempDir;

#[path = "support/syntax.rs"]
mod syntax;

use syntax::{ig_syntax as ig, names_and_kinds, numbered_lines};

#[test]
fn go_syntax_reads_grouped_types_generics_and_complete_imports() {
    let root = TempDir::new().unwrap();
    let source = r#"package sample

import (
    _ "embed"
    j "encoding/json"
)
import "os"

type Récord[T any] struct {
    value T
}
type (
    Item[T any] struct { Value T }
    Alias[T any] = Item[T]
    Count uint64
    Access interface {
        Read(
            key string,
        ) (int, error)
    }
    Embedded = (interface{ Reset() })
)
func Pick[T any](
    value T,
) T { return value }
func (r *Récord[T]) Value() T {
    return r.value
}
func native(value int) int
"#;
    fs::write(root.path().join("sample.go"), source.replace('\n', "\r\n")).unwrap();

    let symbols = ig(root.path(), &["symbols", "sample.go"]);
    assert_eq!(
        names_and_kinds(&symbols),
        [
            ("Récord", "struct"),
            ("Item", "struct"),
            ("Alias", "type_alias"),
            ("Count", "type"),
            ("Access", "interface"),
            ("Read", "method"),
            ("Embedded", "type_alias"),
            ("Reset", "method"),
            ("Pick", "function"),
            ("Value", "method"),
            ("native", "function"),
        ]
    );
    assert_eq!(
        symbols[0]["name_range"],
        json!({"line": 9, "start_byte_column": 6, "end_byte_column": 13})
    );
    assert_eq!(
        symbols[2]["definition_range"],
        json!({"start_line": 14, "end_line": 14})
    );
    assert_eq!(symbols[8]["symbol"], "func Pick[T any]( value T, ) T {");
    assert_eq!(symbols[9]["symbol"], "func (r *Récord[T]) Value() T {");

    let signatures = ig(root.path(), &["read", "sample.go", "-s"]);
    assert_eq!(
        numbered_lines(&signatures),
        [
            (3, "import ("),
            (4, "    _ \"embed\""),
            (5, "    j \"encoding/json\""),
            (6, ")"),
            (7, "import \"os\""),
            (9, "type Récord[T any] struct {"),
            (13, "    Item[T any] struct {"),
            (14, "    Alias[T any] = Item[T]"),
            (15, "    Count uint64"),
            (16, "    Access interface {"),
            (17, "        Read("),
            (18, "            key string,"),
            (19, "        ) (int, error)"),
            (21, "    Embedded = (interface{"),
            (21, "Reset()"),
            (23, "func Pick[T any]("),
            (24, "    value T,"),
            (25, ") T {"),
            (26, "func (r *Récord[T]) Value() T {"),
            (29, "func native(value int) int"),
        ]
    );

    for (line, start, end) in [
        ("14", 14, 14),
        ("16", 16, 20),
        ("18", 17, 19),
        ("27", 26, 28),
    ] {
        let context = ig(root.path(), &["context", "sample.go", line]);
        assert_eq!(context[0]["start"], start, "at line {line}");
        assert_eq!(context[0]["end"], end, "at line {line}");
    }
}

#[test]
fn go_syntax_keeps_verified_items_inside_an_incomplete_file() {
    let root = TempDir::new().unwrap();
    let source = r#"package sample
func Before() {}
func Broken() {
    type Local struct { Value int }
    s := `func Fake() {}`
    x =
}
// func CommentDecoy() {}
func After(v interface{ Hidden() }) {}
func _() {}
type (
    Kept int
    @
    Also struct { Value int }
)
func unfinished(
"#;
    fs::write(root.path().join("unfinished.go"), source).unwrap();

    let symbols = ig(root.path(), &["symbols", "unfinished.go"]);
    let names: Vec<_> = symbols
        .iter()
        .map(|symbol| symbol["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Before", "Local", "After", "Kept", "Also"]);
    assert_eq!(symbols[1]["kind"], "struct");
    assert_eq!(symbols[1]["symbol"], "type Local struct {");
    assert_eq!(symbols[3]["symbol"], "Kept int");
    assert_eq!(symbols[4]["symbol"], "Also struct {");
    let context = ig(root.path(), &["context", "unfinished.go", "4"]);
    assert_eq!(context[0]["start"], 4);
    assert_eq!(context[0]["end"], 4);
}
