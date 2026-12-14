use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

#[path = "support/syntax.rs"]
mod syntax;

use syntax::{command, json_lines, json_value, package_project};

const TERM: &str = "rankTypeAliasProbe";
const TYPESCRIPT_FILES: [&str; 4] = ["src/a.ts", "src/b.tsx", "src/c.mts", "src/d.cts"];

fn ig(root: &Path) -> Command {
    let mut command = command(root, ".test-state");
    command.env("IG_LOCAL_INDEX", "0").env("IG_SEMANTIC", "0");
    command
}

fn search(root: &Path, alias: &str, flags: &[&str]) -> Vec<Value> {
    json_lines(
        ig(root)
            .args(["search", "-F", "--json", "--type", alias])
            .args(flags)
            .args([TERM, "src/"]),
    )
}

#[test]
fn typescript_aliases_match_all_four_suffixes_in_indexed_and_live_search() {
    let project = package_project();
    let root = project.path();
    fs::create_dir(root.join("src")).unwrap();
    let source = format!("export function {TERM}(): number {{ return 1; }}\n");
    for file in TYPESCRIPT_FILES.into_iter().chain(["src/excluded.txt"]) {
        fs::write(root.join(file), &source).unwrap();
    }
    // Keep the indexed query selective enough to avoid its live fallback.
    for i in 0..4 {
        fs::write(
            root.join(format!("src/unrelated-{i}.txt")),
            "unrelated text\n",
        )
        .unwrap();
    }
    let warmed = json_value(ig(root).args(["watch", ".", "--once", "--syntax-cache", "--json"]));
    assert_eq!(warmed["syntax"]["updated"], TYPESCRIPT_FILES.len());

    for alias in ["ts", "typescript"] {
        let plain = search(root, alias, &[]);
        assert_eq!(plain, search(root, alias, &["--no-index"]), "{alias}");
        assert_eq!(
            plain
                .iter()
                .map(|row| row["file"].as_str().unwrap())
                .collect::<Vec<_>>(),
            TYPESCRIPT_FILES,
            "{alias}"
        );
        assert!(plain.iter().all(|row| row.get("definitions").is_none()));

        let mut indexed = search(root, alias, &["--rank", "code", "--top", "4", "--stats"]);
        let stats = indexed.pop().unwrap();
        assert_eq!(stats["_stats"]["used_index"], true, "{alias}: {stats}");
        assert_eq!(stats["_stats"]["code_rank"]["files_parsed"], 0);
        assert_eq!(
            stats["_stats"]["code_rank"]["cache_hits"],
            TYPESCRIPT_FILES.len()
        );
        let live = search(root, alias, &["--rank", "code", "--top", "4", "--no-index"]);
        assert_eq!(indexed, live, "{alias}");
        assert_eq!(indexed.len(), TYPESCRIPT_FILES.len());
        for hit in &indexed {
            let definitions = hit["definitions"].as_array().unwrap();
            assert_eq!(definitions.len(), 1, "{hit}");
            assert_eq!(definitions[0]["name"], TERM);
        }
    }
}

#[test]
fn ranked_type_and_glob_filters_match_in_indexed_and_live_search() {
    let project = package_project();
    let root = project.path();
    let files = [
        "src/main.ts",
        "src/nested/feature.ts",
        "src/nested/view.tsx",
        "src/module.mts",
        "src/module.cts",
        "src/legacy.js",
        "src/decoy.py",
        "src/generated/automatic.ts",
    ];
    fs::create_dir_all(root.join("src/nested")).unwrap();
    fs::create_dir_all(root.join("src/generated")).unwrap();
    for file in files {
        let source = if file.ends_with(".py") {
            format!("def {TERM}(): return 1\n")
        } else {
            format!("export function {TERM}() {{ return 1; }}\n")
        };
        fs::write(root.join(file), source).unwrap();
    }
    // Reserve enough nonmatches to keep the index's candidate set selective.
    for i in 0..12 {
        fs::write(root.join(format!("src/unrelated-{i}.txt")), "unrelated\n").unwrap();
    }
    let _ = json_value(ig(root).args(["watch", ".", "--once", "--syntax-cache", "--json"]));

    for (flags, expected) in [
        (&["--type", "tsx"][..], vec![files[2]]),
        (&["--type", "mts"], vec![files[3]]),
        (&["--type", "cts"], vec![files[4]]),
        (&["--type", "javascript"], vec![files[5]]),
        (&["--type", "js"], vec![files[5]]),
        (&["-g", "src/**/*.ts"], vec![files[0], files[1], files[7]]),
        (&["-g", "!*.py"], [&files[..6], &files[7..]].concat()),
        (&["-g", "!src/generated/"], files[..7].to_vec()),
        (&["-g", "src/**", "--type", "tsx"], vec![files[2]]),
    ] {
        let run = |mode: &[&str]| {
            json_lines(
                ig(root)
                    .args([
                        "search", "-F", "--rank", "code", "--top", "10", "--json", "--stats",
                    ])
                    .args(mode)
                    .args(flags)
                    .args([TERM, "."]),
            )
        };
        let mut indexed = run(&[]);
        let mut live = run(&["--no-index"]);
        assert_eq!(
            indexed.pop().unwrap()["_stats"]["used_index"],
            true,
            "{flags:?}"
        );
        assert_eq!(
            live.pop().unwrap()["_stats"]["used_index"],
            false,
            "{flags:?}"
        );
        assert_eq!(indexed, live, "{flags:?}");

        let mut actual: Vec<_> = indexed
            .iter()
            .map(|row| row["file"].as_str().unwrap())
            .collect();
        let mut expected = expected;
        actual.sort_unstable();
        expected.sort_unstable();
        assert_eq!(actual, expected, "{flags:?}");
    }
}

#[test]
fn live_single_file_search_respects_candidate_filters() {
    let project = package_project();
    let root = project.path();
    fs::write(root.join("sample.ts"), format!("function {TERM}() {{}}\n")).unwrap();
    for flags in [["--type", "py"], ["-g", "*.py"], ["--max-file-size", "1"]] {
        let output = ig(root)
            .args([
                "search",
                "-F",
                "--no-index",
                "--rank",
                "code",
                "--top",
                "5",
                "--json",
            ])
            .args(flags)
            .args([TERM, "sample.ts"])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(1), "{flags:?}");
        assert!(output.stdout.is_empty(), "{flags:?}");
    }
}

#[test]
fn invalid_candidate_filters_report_an_error() {
    let project = package_project();
    let root = project.path();
    for (flags, message) in [
        (["--type", "*.tsx"], "invalid --type"),
        (["-g", "["], "invalid --glob"),
    ] {
        let output = ig(root)
            .args(["search", "-F", "--no-index"])
            .args(flags)
            .args([TERM, "."])
            .output()
            .unwrap();
        assert!(!output.status.success(), "{flags:?}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains(message),
            "{flags:?}: {:?}",
            output
        );
    }
}
