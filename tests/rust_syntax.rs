use std::fs;

use serde_json::json;
use tempfile::TempDir;

#[path = "support/syntax.rs"]
mod syntax;

use syntax::{ig_syntax as ig, names_and_kinds, numbered_lines};

#[test]
fn rust_syntax_reads_complete_signatures_and_exact_names() {
    let root = TempDir::new().unwrap();
    let source = r#"use std::{
    fmt,
    io,
};
extern crate alloc; #[cfg(unix)] use self::model::Entry as Imported;
#[derive(Clone)]
pub struct Entry<T>(T);
pub struct Marker;
pub enum Choice { Item, Empty }
pub union Either { integer: u16 }
pub trait Source {
    type Item: Clone;
    #[must_use]
    fn get(
        &self,
    ) -> Self::Item;
}
mod model;
mod nested {
    pub type Alias<T> = Result<T, ()>;
}
pub fn café() { panic!("private"); }
pub fn r#type() {}
// fn comment_decoy() {}
macro_rules! generated { () => { fn macro_decoy() {} } }
#[cfg(unix)]
pub(crate) const LIMIT: usize = {
    8
};
static mut COUNTER: usize = 0;
const _: usize = 0;
trait Limits {
    const VALUE: usize;
}
unsafe extern "C" {
    static mut FOREIGN: usize;
}
macro_rules! parenthesized ( () => {}; );
macro_rules! bracketed [ () => {}; ];
"#;
    fs::write(root.path().join("sample.rs"), source.replace('\n', "\r\n")).unwrap();

    let symbols = ig(root.path(), &["symbols", "sample.rs"]);
    assert_eq!(
        names_and_kinds(&symbols),
        [
            ("Entry", "struct"),
            ("Marker", "struct"),
            ("Choice", "enum"),
            ("Either", "union"),
            ("Source", "trait"),
            ("Item", "associated_type"),
            ("get", "method"),
            ("model", "module"),
            ("nested", "module"),
            ("Alias", "type_alias"),
            ("café", "function"),
            ("r#type", "function"),
            ("generated", "macro"),
            ("LIMIT", "const"),
            ("COUNTER", "static"),
            ("Limits", "trait"),
            ("VALUE", "const"),
            ("FOREIGN", "static"),
            ("parenthesized", "macro"),
            ("bracketed", "macro"),
        ]
    );
    assert_eq!(
        symbols[0]["definition_range"],
        json!({"start_line": 6, "end_line": 7})
    );
    assert_eq!(symbols[6]["symbol"], "fn get( &self, ) -> Self::Item;");
    assert_eq!(
        symbols[10]["name_range"],
        json!({"line": 22, "start_byte_column": 8, "end_byte_column": 13})
    );

    let signatures = ig(root.path(), &["read", "sample.rs", "-s"]);
    assert_eq!(
        numbered_lines(&signatures),
        [
            (1, "use std::{"),
            (2, "    fmt,"),
            (3, "    io,"),
            (4, "};"),
            (5, "extern crate alloc;"),
            (5, "#[cfg(unix)] use self::model::Entry as Imported;"),
            (6, "#[derive(Clone)]"),
            (7, "pub struct Entry<T>(T);"),
            (8, "pub struct Marker;"),
            (9, "pub enum Choice {"),
            (10, "pub union Either {"),
            (11, "pub trait Source {"),
            (12, "    type Item: Clone;"),
            (13, "    #[must_use]"),
            (14, "    fn get("),
            (15, "        &self,"),
            (16, "    ) -> Self::Item;"),
            (18, "mod model;"),
            (19, "mod nested {"),
            (20, "    pub type Alias<T> = Result<T, ()>;"),
            (22, "pub fn café() {"),
            (23, "pub fn r#type() {"),
            (25, "macro_rules! generated {"),
            (26, "#[cfg(unix)]"),
            (27, "pub(crate) const LIMIT: usize ="),
            (30, "static mut COUNTER: usize ="),
            (32, "trait Limits {"),
            (33, "    const VALUE: usize;"),
            (36, "    static mut FOREIGN: usize;"),
            (38, "macro_rules! parenthesized ("),
            (39, "macro_rules! bracketed ["),
        ]
    );
    let context = ig(root.path(), &["context", "sample.rs", "28"]);
    assert_eq!(context[0]["start"], 26);
    assert_eq!(context[0]["end"], 29);
}

#[test]
fn rust_syntax_keeps_valid_methods_and_nested_functions_in_broken_impls() {
    let root = TempDir::new().unwrap();
    let source = r#"impl Reader {
    #[inline]
    // Attribute still belongs to the next item.
    pub(crate) fn parse<T>(
        &self,
        value: T,
    ) -> T
    where
        T: Copy,
    {
        fn nested() {}
        let literal = "} fn decoy() {}";
        value
    }
    fn broken() {
        let item = ;
    }
    fn last() {}
}
"#;
    fs::write(root.path().join("unfinished.rs"), source).unwrap();

    let symbols = ig(root.path(), &["symbols", "unfinished.rs"]);
    assert_eq!(symbols.len(), 3);
    assert_eq!(symbols[0]["name"], "parse");
    assert_eq!(symbols[0]["kind"], "method");
    assert_eq!(
        symbols[0]["symbol"],
        "pub(crate) fn parse<T>( &self, value: T, ) -> T where T: Copy, {"
    );
    assert_eq!(symbols[1]["name"], "nested");
    assert_eq!(symbols[1]["kind"], "function");
    assert_eq!(symbols[2]["name"], "last");
    assert_eq!(symbols[2]["kind"], "method");

    for (line, start, end, first_line) in [
        ("12", 2, 14, "    #[inline]"),
        ("11", 11, 11, "        fn nested() {}"),
        ("18", 18, 18, "    fn last() {}"),
    ] {
        let context = ig(root.path(), &["context", "unfinished.rs", line]);
        assert_eq!(context[0]["start"], start, "at line {line}");
        assert_eq!(context[0]["end"], end, "at line {line}");
        assert_eq!(context[0]["lines"][0]["text"], first_line);
    }
}
