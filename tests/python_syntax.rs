use std::fs;

use serde_json::json;
use tempfile::TempDir;

#[path = "support/syntax.rs"]
mod syntax;

use syntax::{command, header_line, ig_syntax as ig, json_lines, names_and_kinds, numbered_lines};

fn project() -> TempDir {
    let root = tempfile::tempdir().unwrap();
    fs::write(
        root.path().join("pyproject.toml"),
        "[project]\nname = 'test'\n",
    )
    .unwrap();
    root
}

#[test]
fn one_off_python_commands_use_complete_headers_and_exact_locations() {
    let root = project();
    let source = r#"from typing import (
    Iterable,
    overload,
)

sample = """
def fake(): pass
"""

class Loader:
    @audit
    async def café[T](
        self, values: Iterable[T],
    ) -> list[T]:
        return list(values)

@overload
def load(value: int) -> str: ...
type Result[T] = list[T]
"#;
    fs::write(root.path().join("loader.pyi"), source.replace('\n', "\r\n")).unwrap();

    let symbols = ig(root.path(), &["symbols", "loader.pyi"]);
    assert_eq!(symbols.len(), 4);
    let method = &symbols[1];
    assert_eq!(method["name"], "café");
    assert_eq!(method["kind"], "method");
    assert_eq!(method["line"], 12);
    assert_eq!(
        method["name_range"],
        json!({"line": 12, "start_byte_column": 15, "end_byte_column": 20})
    );
    assert_eq!(
        method["definition_range"],
        json!({"start_line": 11, "end_line": 15})
    );
    assert_eq!(symbols[3]["name"], "Result");

    let headers = ig(root.path(), &["read", "loader.pyi", "-s"]);
    assert_eq!(header_line(&headers, 4), Some(")"));
    assert_eq!(header_line(&headers, 11), Some("    @audit"));
    assert_eq!(
        header_line(&headers, 13),
        Some("        self, values: Iterable[T],")
    );
    assert_eq!(header_line(&headers, 14), Some("    ) -> list[T]:"));
    assert_eq!(header_line(&headers, 15), None);
    assert_eq!(
        header_line(&headers, 18),
        Some("def load(value: int) -> str:")
    );

    let context = ig(root.path(), &["context", "loader.pyi", "15"]);
    assert_eq!(context[0]["start"], 11);
    assert_eq!(context[0]["end"], 15);
    assert_eq!(context[0]["lines"][0]["text"], "    @audit");
}

#[test]
fn syntax_read_and_context_json_preserve_control_characters() {
    let root = project();
    let header = "def load(value=\"a\u{c}b\"):";
    let comment = "    # note \u{c} and \u{1f}";
    fs::write(
        root.path().join("controls.py"),
        format!("{header}\n{comment}\n    return value\n"),
    )
    .unwrap();

    let headers = ig(root.path(), &["read", "controls.py", "-s"]);
    assert_eq!(
        headers,
        [json!({"file": "controls.py", "line": 1, "text": header})]
    );
    let context = ig(root.path(), &["context", "controls.py", "3"]);
    assert_eq!(
        context,
        [json!({
            "file": "controls.py",
            "start": 1,
            "end": 3,
            "lines": [
                {"line": 1, "text": header},
                {"line": 2, "text": comment},
                {"line": 3, "text": "    return value"}
            ]
        })]
    );
}

#[test]
fn incomplete_python_and_unsupported_files_keep_useful_output() {
    let root = project();
    fs::write(
        root.path().join("unfinished.py"),
        "def complete(): pass\n\ndef in_progress():\n",
    )
    .unwrap();
    let symbols = ig(root.path(), &["symbols", "unfinished.py"]);
    assert_eq!(symbols.len(), 1);
    assert_eq!(symbols[0]["name"], "complete");

    fs::write(
        root.path().join("Example.java"),
        "// unsupported grammar\nclass Example {}\n",
    )
    .unwrap();
    let symbols = ig(root.path(), &["symbols", "Example.java"]);
    assert_eq!(
        symbols,
        json_lines(command(root.path(), "").args(["symbols", "Example.java", "--json"]))
    );
    assert!(symbols[0].get("definition_range").is_none());
    for args in [
        ["read", "Example.java", "-s"],
        ["context", "Example.java", "2"],
    ] {
        let legacy = json_lines(command(root.path(), "").args(args).arg("--json"));
        assert!(!legacy.is_empty());
        assert_eq!(ig(root.path(), &args), legacy);
    }
}

#[test]
fn successful_parse_without_declarations_does_not_use_legacy_symbols() {
    let root = project();
    fs::write(
        root.path().join("literals.py"),
        "from os import path\n\ntext = \"\"\"\ndef decoy(): pass\n\"\"\"\n",
    )
    .unwrap();

    let legacy = json_lines(command(root.path(), "").args(["symbols", "literals.py", "--json"]));
    assert_eq!(legacy[0]["symbol"], "def decoy(): pass");
    assert!(ig(root.path(), &["symbols", "literals.py"]).is_empty());
    assert_eq!(
        numbered_lines(&ig(root.path(), &["read", "literals.py", "-s"])),
        [(1, "from os import path")]
    );
}

#[test]
fn nested_context_uses_the_smallest_scope_and_exact_line_boundaries() {
    let root = project();
    let source = concat!(
        "class Container:\n",
        "    @wrap(\n",
        "        marker=\"{\",\n",
        "    )\n",
        "    def outer(self):\n",
        "        text = \"}\"\n",
        "        def inner():\n",
        "            return \"{\"\n",
        "        return inner() + text\n",
        "\n",
        "    # def decoy(): pass\n",
        "    def sibling(self):\n",
        "        return \"}\"",
    );
    fs::write(root.path().join("scopes.py"), source).unwrap();

    let symbols = ig(root.path(), &["symbols", "scopes.py"]);
    assert_eq!(
        names_and_kinds(&symbols),
        [
            ("Container", "class"),
            ("outer", "method"),
            ("inner", "function"),
            ("sibling", "method"),
        ]
    );

    for (line, start, end, first_line) in [
        ("1", 1, 13, "class Container:"),
        ("3", 2, 9, "    @wrap("),
        ("8", 7, 8, "        def inner():"),
        ("9", 2, 9, "    @wrap("),
        ("13", 12, 13, "    def sibling(self):"),
    ] {
        let context = ig(root.path(), &["context", "scopes.py", line]);
        assert_eq!(context[0]["start"], start, "at line {line}");
        assert_eq!(context[0]["end"], end, "at line {line}");
        assert_eq!(context[0]["lines"][0]["text"], first_line);
    }
}

#[test]
fn syntax_output_preserves_continued_headers_and_slices_shared_lines() {
    let root = project();
    let source = r#"from __future__ import annotations
record = 1; import sys; from os import path; print(record)
@tag(
    marker=":",
)
async def \
    joined(*, value: str = ":") -> str: return "private"
"#;
    fs::write(root.path().join("continued.py"), source).unwrap();

    let symbols = ig(root.path(), &["symbols", "continued.py"]);
    assert_eq!(symbols.len(), 1);
    assert_eq!(symbols[0]["name"], "joined");
    assert_eq!(symbols[0]["line"], 7);
    assert_eq!(
        symbols[0]["definition_range"],
        json!({"start_line": 3, "end_line": 7})
    );
    let preview = symbols[0]["symbol"].as_str().unwrap();
    assert!(preview.starts_with("async def "), "{preview}");
    assert!(
        preview.ends_with("joined(*, value: str = \":\") -> str:"),
        "{preview}"
    );

    let headers = ig(root.path(), &["read", "continued.py", "-s"]);
    assert_eq!(
        numbered_lines(&headers),
        [
            (1, "from __future__ import annotations"),
            (2, "import sys"),
            (2, "from os import path"),
            (3, "@tag("),
            (4, "    marker=\":\","),
            (5, ")"),
            (6, "async def \\"),
            (7, "    joined(*, value: str = \":\") -> str:"),
        ]
    );
}

#[test]
fn syntax_flags_require_a_single_file_and_signature_mode() {
    let root = project();
    fs::write(root.path().join("example.py"), "def example(): pass\n").unwrap();
    for (args, diagnostic) in [
        (
            &["symbols", ".", "--syntax"][..],
            "--syntax requires a file",
        ),
        (&["read", "example.py", "--syntax"][..], "--signatures"),
        (
            &["read", "example.py", "-s", "--syntax", "--plain"][..],
            "--plain",
        ),
    ] {
        let output = command(root.path(), "")
            .args(args)
            .arg("--json")
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{args:?}: {stderr}");
        assert!(stderr.contains(diagnostic), "{args:?}: {stderr}");
    }
}
