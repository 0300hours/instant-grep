use std::fs;
use std::path::Path;
use std::process::Command;

#[path = "support/syntax.rs"]
mod syntax;

use syntax::{command, json_lines, json_value, package_project};

fn ig(root: &Path) -> Command {
    let mut command = command(root, ".ig");
    command.env("IG_LOCAL_INDEX", "0").env("IG_SEMANTIC", "0");
    command
}

#[test]
fn ranked_whole_words_verify_unicode_and_javascript_identifiers() {
    let project = package_project();
    let root = project.path();
    fs::write(
        root.join("app.js"),
        concat!(
            "export function $price() { return 1; }\n",
            "const subtotal = $price();\n",
            "const $$price = () => 0;\n",
            "const $price$ = () => 0;\n",
            "export class Item {\n",
            "  #method() { return $price(); }\n",
            "  call() { return this.#method(); }\n",
            "}\n",
            "function method() { return 1; }\n",
            "method();\n",
        ),
    )
    .unwrap();
    fs::write(
        root.join("app.py"),
        "def café(): return 1\ncafé()\ndef cafés(): pass\ndef décafé(): pass\ndef café\u{0301}(): pass\n",
    )
    .unwrap();
    for i in 0..6 {
        fs::write(root.join(format!("other-{i}.txt")), "unrelated\n").unwrap();
    }
    let report = json_value(ig(root).args(["watch", ".", "--once", "--syntax-cache", "--json"]));
    assert_eq!(report["syntax"]["updated"], 2);

    for no_index in [false, true] {
        let ranked = |name: &str| {
            let mut cmd = ig(root);
            cmd.args([
                "search", "-F", "-w", "--top", "2", "--rank", "code", "--json", "--stats",
            ]);
            if no_index {
                cmd.arg("--no-index");
            }
            cmd.args([name, "."]);
            cmd
        };

        for (name, path, expected) in [
            ("$price", "app.js", &[1, 2, 6][..]),
            ("#method", "app.js", &[6, 7][..]),
            ("method", "app.js", &[9, 10][..]),
            ("café", "app.py", &[1, 2][..]),
        ] {
            let mut rows = json_lines(&mut ranked(name));
            let stats = rows.pop().unwrap();
            assert_eq!(stats["_stats"]["used_index"], !no_index, "{name}: {stats}");
            assert_eq!(
                rows.iter()
                    .map(|row| row["line"].as_u64().unwrap())
                    .collect::<Vec<_>>(),
                expected,
                "{name}: {rows:?}"
            );
            assert!(rows.iter().all(|row| row["file"] == path));
            assert_eq!(rows[0]["definitions"][0]["name"], name, "{stats}");
            assert!(
                rows.iter()
                    .skip(1)
                    .all(|row| row.get("definitions").is_none())
            );
        }
        let partial = ranked("price").output().unwrap();
        assert_eq!(partial.status.code(), Some(1));
        assert_eq!(
            partial
                .stdout
                .split(|byte| *byte == b'\n')
                .filter(|line| !line.is_empty())
                .count(),
            1
        );

        let mut plain = ig(root);
        plain.args(["search", "-F", "-w", "--json"]);
        if no_index {
            plain.arg("--no-index");
        }
        let rows = json_lines(plain.args(["price", "."]));
        assert_eq!(
            rows.iter()
                .map(|row| row["line"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            [1, 2, 3, 4, 6]
        );
    }
}

#[test]
fn word_regexp_bounds_every_alternative() {
    let project = package_project();
    let root = project.path();
    fs::write(root.join("names.txt"), "alpha\nbeta\nalphabet\ndbeta\n").unwrap();
    let rows =
        json_lines(ig(root).args(["search", "-w", "--json", "--no-index", "alpha|beta", "."]));
    assert_eq!(
        rows.iter()
            .map(|row| row["text"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["alpha", "beta"]
    );
}
