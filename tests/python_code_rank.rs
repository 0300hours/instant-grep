use std::fs::{self, FileTimes, OpenOptions};
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use tempfile::TempDir;

#[path = "support/syntax.rs"]
mod syntax;

use syntax::{command, json_lines, json_value, package_project};

const NAME: &str = "refresh_paths";

fn project() -> TempDir {
    let project = package_project();
    fs::create_dir(project.path().join("src")).unwrap();
    project
}

fn ig(root: &Path, state: &str) -> Command {
    let mut command = command(root, state);
    command.env("IG_LOCAL_INDEX", "0").env("IG_SEMANTIC", "0");
    command
}

fn code_search(root: &Path, state: &str, top: &str, flags: &[&str]) -> Vec<Value> {
    json_lines(
        ig(root, state)
            .args(["search", "-F", "--top", top, "--rank", "code", "--json"])
            .args(flags)
            .args([NAME, "src/"]),
    )
}

fn search_stats(mut results: Vec<Value>) -> (Vec<Value>, Value) {
    let last = results.pop().expect("search results and statistics");
    assert!(last["_stats"]["code_rank"].is_object(), "{last}");
    (results, last)
}

#[test]
fn search_json_escapes_control_characters_on_incidental_matches() {
    let project = project();
    let root = project.path();
    let file = "src/control chars.py";
    let comment = "# refresh_paths \x01\x08\x0b\x0c\x1f\t";
    let declaration = "def refresh_paths(): pass";
    let call = "refresh_paths()";
    fs::write(
        root.join(file),
        format!("{comment}\n{declaration}\n{call}\n"),
    )
    .unwrap();

    let plain = json_lines(ig(root, ".search").args([
        "search",
        "-F",
        "--json",
        "--no-index",
        NAME,
        "src/",
    ]));
    assert_eq!(
        plain,
        [
            json!({"file": file, "line": 1, "text": comment}),
            json!({"file": file, "line": 2, "text": declaration}),
            json!({"file": file, "line": 3, "text": call}),
        ]
    );

    let report =
        json_value(ig(root, ".search").args(["watch", ".", "--once", "--syntax-cache", "--json"]));
    assert_eq!(report["syntax"]["updated"], 1);
    let ranked = code_search(root, ".search", "1", &["--no-index"]);
    assert_eq!(ranked.len(), 3);
    assert_eq!(ranked[0]["file"], file);
    assert_eq!(ranked[0]["line"], 2);
    assert_eq!(ranked[0]["text"], declaration);
    assert_eq!(ranked[0]["definitions"][0]["name"], NAME);
    assert_eq!(ranked[1], plain[0]);
    assert_eq!(ranked[2], plain[2]);
}

#[test]
fn ranking_promotes_the_exact_python_definition_below_the_bm25_cutoff() {
    let project = project();
    let root = project.path();
    fs::write(
        root.join("src/decl.py"),
        concat!(
            "print(\"refresh_paths\")\n",
            "class Catalog:\n",
            "    @staticmethod\n",
            "    def refresh_paths(path): return refresh_paths(path)\n",
            "refresh_paths(\"another\")\n",
        ),
    )
    .unwrap();
    fs::write(
        root.join("src/mentions.py"),
        format!(
            "\"\"\"\ndef refresh_paths(): pass\n{}\n\"\"\"\n",
            "refresh_paths ".repeat(16)
        ),
    )
    .unwrap();
    fs::write(
        root.join("src/decl.java"),
        "class Fixture { void refresh_paths() {} }\n",
    )
    .unwrap();

    let legacy = json_lines(ig(root, ".search").args([
        "search",
        "-F",
        "--no-index",
        "--top",
        "1",
        "--json",
        NAME,
        "src/",
    ]));
    assert_eq!(legacy.len(), 2);
    assert_eq!(
        legacy[0],
        json!({"file":"src/mentions.py","line":2,"text":"def refresh_paths(): pass"})
    );
    assert!(legacy.iter().all(|row| row.get("definitions").is_none()));

    let ranked = code_search(root, ".search", "1", &["--no-index"]);
    assert_eq!(
        ranked,
        [
            json!({
                "file": "src/decl.py",
                "line": 4,
                "text": "    def refresh_paths(path): return refresh_paths(path)",
                "definitions": [{
                    "kind": "method",
                    "name": NAME,
                    "signature": "def refresh_paths(path):",
                    "name_range": {"line":4,"start_byte_column":9,"end_byte_column":22},
                    "definition_range": {"start_line":3,"end_line":4},
                }],
            }),
            json!({"file":"src/decl.py","line":1,"text":"print(\"refresh_paths\")"}),
            json!({"file":"src/decl.py","line":5,"text":"refresh_paths(\"another\")"}),
        ]
    );

    let all_ranked = code_search(root, ".search", "3", &["--no-index"]);
    assert_eq!(&all_ranked[..ranked.len()], ranked.as_slice());
    assert!(
        all_ranked[ranked.len()..]
            .iter()
            .any(|row| row["file"] == "src/decl.java")
    );
    assert!(
        all_ranked[ranked.len()..]
            .iter()
            .any(|row| row["file"] == "src/mentions.py")
    );
    assert!(
        all_ranked[ranked.len()..]
            .iter()
            .all(|row| row.get("definitions").is_none())
    );

    let text = ig(root, ".search")
        .env("IG_COMPACT", "1")
        .env("IG_MAX_MATCHES_PER_FILE", "1")
        .args([
            "search",
            "-F",
            "--top",
            "1",
            "--rank",
            "code",
            "--no-index",
            NAME,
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
    let annotation = text
        .find("[method definition, lines 3-4]")
        .unwrap_or_else(|| panic!("{text}"));
    let incidental = text
        .find("print(\"refresh_paths\")")
        .unwrap_or_else(|| panic!("{text}"));
    assert!(annotation < incidental, "{text}");
}

#[test]
fn ranked_stub_output_agrees_with_and_without_a_lexical_index() {
    let project = project();
    let root = project.path();
    fs::write(
        root.join("src/api.pyi"),
        "def refresh_paths(path: str) -> None: ...\n",
    )
    .unwrap();
    fs::write(root.join("src/client.py"), "refresh_paths(\"some/path\")\n").unwrap();
    for file in ["install.txt", "notes.txt", "usage.txt"] {
        fs::write(
            root.join("src").join(file),
            "Unrelated text with no matching identifiers.\n",
        )
        .unwrap();
    }

    let (missing, missing_stats) = search_stats(code_search(root, ".missing", "2", &["--stats"]));
    assert_eq!(missing_stats["_stats"]["used_index"], false);
    json_value(ig(root, ".indexed").args(["watch", ".", "--once", "--json"]));
    let (indexed, indexed_stats) = search_stats(code_search(root, ".indexed", "2", &["--stats"]));
    assert_eq!(indexed_stats["_stats"]["used_index"], true);
    assert_eq!(indexed, missing);
    assert_eq!(code_search(root, ".indexed", "2", &["--no-index"]), indexed);
    let shortcut = json_lines(ig(root, ".indexed").args([
        "-F", "-w", "--top", "2", "--rank", "code", "--json", NAME, "src/",
    ]));
    assert_eq!(shortcut, indexed);
    assert_eq!(indexed[0]["file"], "src/api.pyi");
    assert_eq!(
        indexed[0]["definitions"],
        json!([{
            "kind":"function",
            "name":NAME,
            "signature":"def refresh_paths(path: str) -> None:",
            "name_range":{"line":1,"start_byte_column":5,"end_byte_column":18},
            "definition_range":{"start_line":1,"end_line":1},
        }])
    );
    assert_eq!(
        indexed[1],
        json!({"file":"src/client.py","line":1,"text":"refresh_paths(\"some/path\")"})
    );
}

#[test]
fn recomputes_a_stale_syntax_cache_entry_even_when_file_metadata_matches() {
    let project = project();
    let root = project.path();
    let file = root.join("src/app.py");
    fs::write(&file, "def refresh_paths(): return 1\n# A spare line\n").unwrap();
    json_value(ig(root, ".cache-test").args(["watch", ".", "--once", "--json"]));

    let (cold, cold_stats) = search_stats(code_search(root, ".cache-test", "1", &["--stats"]));
    let cold_stats = &cold_stats["_stats"]["code_rank"];
    assert_eq!(cold_stats["cache_hits"], 0);
    assert_eq!(cold_stats["files_parsed"], 1);
    assert_eq!(cold_stats["budget_exhausted"], false);
    assert_eq!(cold[0]["definitions"][0]["name_range"]["line"], 1);

    let watch = json_value(ig(root, ".cache-test").args([
        "watch",
        ".",
        "--once",
        "--syntax-cache",
        "--json",
    ]));
    assert_eq!(watch["syntax"]["updated"], 1);
    let (warm, warm_stats) = search_stats(code_search(root, ".cache-test", "1", &["--stats"]));
    let warm_stats = &warm_stats["_stats"]["code_rank"];
    assert_eq!(warm, cold);
    assert_eq!(warm_stats["cache_hits"], 1);
    assert_eq!(warm_stats["files_parsed"], 0);
    assert_eq!(warm_stats["budget_exhausted"], false);

    let before = fs::metadata(&file).unwrap();
    fs::write(&file, "# A spare line\ndef refresh_paths(): return 1\n").unwrap();
    OpenOptions::new()
        .write(true)
        .open(&file)
        .unwrap()
        .set_times(FileTimes::new().set_modified(before.modified().unwrap()))
        .unwrap();
    let edited = fs::metadata(&file).unwrap();
    assert_eq!(edited.modified().unwrap(), before.modified().unwrap());
    assert_eq!(edited.len(), before.len());

    let (stale, stale_stats) = search_stats(code_search(root, ".cache-test", "1", &["--stats"]));
    let stale_stats = &stale_stats["_stats"]["code_rank"];
    assert_eq!(stale.len(), 1);
    assert_eq!(stale[0]["line"], 2);
    assert_eq!(stale[0]["definitions"][0]["name_range"]["line"], 2);
    assert_eq!(stale_stats["cache_hits"], 0);
    assert_eq!(stale_stats["files_parsed"], 1);
}

#[test]
fn same_name_definitions_keep_distinct_ranges_and_break_score_ties_by_path() {
    let project = project();
    let root = project.path();
    fs::write(root.join("src/b.py"), "def refresh_paths(): return 2\n").unwrap();
    fs::write(root.join("src/a.py"), "def refresh_paths(): return 1\n").unwrap();

    let hits = code_search(root, ".search", "2", &["--no-index"]);
    assert_eq!(hits.len(), 2);
    for (hit, path) in hits.iter().zip(["src/a.py", "src/b.py"]) {
        assert_eq!(hit["file"], path);
        assert_eq!(hit["definitions"].as_array().unwrap().len(), 1);
        assert_eq!(hit["definitions"][0]["name"], NAME);
    }
}

#[test]
fn files_over_the_syntax_budget_keep_their_lexical_hits() {
    let project = project();
    let root = project.path();
    let padding = "# Padding outside the matching line.\n".repeat(16_000);
    fs::write(
        root.join("src/large.py"),
        format!("def refresh_paths(): pass\n{padding}"),
    )
    .unwrap();

    let (hits, stats) = search_stats(code_search(
        root,
        ".search",
        "1",
        &["--no-index", "--stats"],
    ));
    assert_eq!(
        hits,
        [json!({"file":"src/large.py","line":1,"text":"def refresh_paths(): pass"})]
    );
    assert_eq!(
        stats["_stats"]["code_rank"],
        json!({"cache_hits":0,"files_parsed":0,"budget_exhausted":true})
    );
}

#[test]
fn declaration_hints_promote_a_definition_beyond_the_file_budget() {
    let project = project();
    let root = project.path();
    const CALL_FILES: usize = 20;
    let call = format!("{NAME}()");
    let calls = format!("{call}\n").repeat(5);
    for index in 0..CALL_FILES {
        fs::write(root.join(format!("src/calls-{index:02}.py")), &calls).unwrap();
    }
    fs::write(
        root.join("src/definition.py"),
        format!("def {NAME}(): return 1\n"),
    )
    .unwrap();
    let watch =
        json_value(ig(root, ".search").args(["watch", ".", "--once", "--syntax-cache", "--json"]));
    assert_eq!(watch["syntax"]["updated"], CALL_FILES + 1);

    let plain = json_lines(ig(root, ".search").args([
        "search",
        "-F",
        "--top",
        "16",
        "--no-index",
        "--json",
        NAME,
        "src/",
    ]));
    assert_eq!(plain.len(), 16 * 5);
    assert!(plain.iter().all(|row| row["file"] != "src/definition.py"));

    let (ranked, stats) = search_stats(code_search(
        root,
        ".search",
        "21",
        &["--no-index", "--stats"],
    ));
    let rank = &stats["_stats"]["code_rank"];
    assert_eq!(rank["budget_exhausted"], true);
    assert_eq!(rank["files_parsed"], 0);
    assert!((1..=16).contains(&rank["cache_hits"].as_u64().unwrap()));
    assert_eq!(ranked[0]["file"], "src/definition.py", "{stats}");
    assert_eq!(ranked[0]["definitions"][0]["name"], NAME);
    assert_eq!(ranked.len(), CALL_FILES * 5 + 1);
    assert!(
        ranked[1..]
            .iter()
            .all(|row| row["text"] == call.as_str() && row.get("definitions").is_none())
    );
}

#[test]
fn code_ranking_rejects_flags_that_cannot_produce_exact_match_positions() {
    let project = project();
    let root = project.path();
    for (flags, expected) in [
        (&["--top", "1"][..], "-F"),
        (&["-F"][..], "--top"),
        (&["-F", "--top", "0"][..], "--top"),
        (&["-F", "--top", "1", "-i"][..], "-i"),
        (&["-F", "--top", "1", "-c"][..], "-c"),
        (&["-F", "--top", "1", "-l"][..], "-l"),
        (&["-F", "--top", "1", "--compact"][..], "--compact"),
        (&["-F", "--top", "1", "--semantic"][..], "--semantic"),
        (&["-F", "--top", "1", "-C", "1"][..], "-C"),
    ] {
        let output = ig(root, ".search")
            .args(["search", "--rank", "code", "--no-index"])
            .args(flags)
            .args([NAME, "src/"])
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(2), "{flags:?}: {stderr}");
        assert!(stderr.contains(expected), "{flags:?}: {stderr}");
    }
}
