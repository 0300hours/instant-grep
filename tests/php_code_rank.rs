use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

#[path = "support/syntax.rs"]
mod syntax;

use syntax::{command, json_lines, json_value};

fn php_command(root: &Path) -> Command {
    let mut cmd = command(root, ".ig");
    cmd.env("IG_LOCAL_INDEX", "0").env("IG_SEMANTIC", "0");
    cmd
}

fn live_ranked(root: &Path) -> (Vec<Value>, Value) {
    let mut rows = json_lines(php_command(root).args([
        "search",
        "-F",
        "-w",
        "--no-index",
        "--top",
        "1",
        "--rank",
        "code",
        "--json",
        "--stats",
        "resolvePath",
        ".",
    ]));
    let stats = rows.pop().unwrap();
    (rows, stats["_stats"]["code_rank"].clone())
}

#[test]
fn php_code_rank_skips_cold_parsing_of_member_only_matches() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    fs::write(root.join("composer.json"), "{}").unwrap();
    fs::write(
        root.join("calls.php"),
        "<?php\nLoader:: resolvePath();\n$store?->resolvePath();\nresolvePath::class;\n",
    )
    .unwrap();

    let (cold, cold_stats) = live_ranked(root);
    assert_eq!(cold_stats["files_parsed"], 0, "{cold_stats}");
    assert_eq!(cold_stats["cache_hits"], 0);
    assert_eq!(
        cold,
        [
            json!({"file":"calls.php", "line":2, "text":"Loader:: resolvePath();"}),
            json!({"file":"calls.php", "line":3, "text":"$store?->resolvePath();"}),
            json!({"file":"calls.php", "line":4, "text":"resolvePath::class;"}),
        ]
    );

    json_value(php_command(root).args(["watch", ".", "--once", "--syntax-cache", "--json"]));
    let (warm, warm_stats) = live_ranked(root);
    assert_eq!(warm_stats["cache_hits"], 1);
    assert_eq!(warm_stats["files_parsed"], 0);
    assert_eq!(warm, cold);
}

#[test]
fn php_code_rank_captures_comment_split_methods_and_properties() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    fs::write(root.join("composer.json"), "{}").unwrap();
    fs::write(
        root.join("store.php"),
        concat!(
            "<?php\n",
            "class Store {\n",
            "    public string $resolvePath = '';\n",
            "    public function // ->\n",
            "        resolvePath(): string { return $this->resolvePath; }\n",
            "}\n",
        ),
    )
    .unwrap();

    let (cold, cold_stats) = live_ranked(root);
    assert_eq!(cold_stats["files_parsed"], 1, "{cold_stats}");
    assert_eq!(cold.len(), 2);
    for (row, kind, line, column, start_line) in [
        (&cold[0], "property", 3, 20, 3),
        (&cold[1], "method", 5, 9, 4),
    ] {
        assert_eq!(row["line"], line);
        let definitions = row["definitions"].as_array().unwrap();
        assert_eq!(definitions.len(), 1);
        let definition = &definitions[0];
        assert_eq!(definition["kind"], kind);
        assert_eq!(definition["name"], "resolvePath");
        assert_eq!(
            definition["name_range"],
            json!({"line":line, "start_byte_column":column, "end_byte_column":column + 11})
        );
        assert_eq!(
            definition["definition_range"],
            json!({"start_line":start_line, "end_line":line})
        );
    }
    assert_eq!(
        cold[1]["text"],
        "        resolvePath(): string { return $this->resolvePath; }"
    );

    json_value(php_command(root).args(["watch", ".", "--once", "--syntax-cache", "--json"]));
    let (warm, warm_stats) = live_ranked(root);
    assert_eq!(warm_stats["cache_hits"], 1);
    assert_eq!(warm, cold);
}

#[test]
fn php_code_rank_verifies_promoted_properties_with_cold_and_warm_caches() {
    const PREVIOUS_REVISION: [u8; 32] = [
        51, 245, 227, 7, 15, 131, 89, 83, 74, 204, 164, 237, 139, 199, 216, 186, 171, 213, 164,
        236, 166, 143, 91, 47, 176, 208, 98, 35, 116, 225, 19, 193,
    ];
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    fs::write(root.join("composer.json"), "{}").unwrap();
    fs::write(
        root.join("store.php"),
        concat!(
            "<?php\n",
            "class Store {\n",
            "    public function __construct(public string $resolvePath) {}\n",
            "    public function read(): string { return $this->resolvePath; }\n",
            "}\n",
        ),
    )
    .unwrap();

    let (cold, stats) = live_ranked(root);
    assert_eq!(stats["files_parsed"], 1);
    assert_eq!(stats["cache_hits"], 0);
    assert_eq!(cold.len(), 2);
    assert_eq!(cold[0]["line"], 3);
    assert_eq!(
        cold[0]["definitions"],
        json!([{
            "kind":"property",
            "name":"resolvePath",
            "signature":"public string $resolvePath",
            "name_range":{"line":3,"start_byte_column":48,"end_byte_column":59},
            "definition_range":{"start_line":3,"end_line":3},
        }])
    );
    assert_eq!(
        cold[1],
        json!({"file":"store.php","line":4,"text":"    public function read(): string { return $this->resolvePath; }"})
    );

    let watch_once =
        || json_value(php_command(root).args(["watch", ".", "--once", "--syntax-cache", "--json"]));
    assert_eq!(watch_once()["syntax"]["updated"], 1);
    let (warm, stats) = live_ranked(root);
    assert_eq!(stats["files_parsed"], 0);
    assert_eq!(stats["cache_hits"], 1);
    assert_eq!(warm, cold);

    let entry = fs::read_dir(root.join(".ig/syntax"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let mut stale: Value = serde_json::from_slice(&fs::read(&entry).unwrap()).unwrap();
    assert_ne!(stale["revision"], json!(PREVIOUS_REVISION));
    stale["revision"] = json!(PREVIOUS_REVISION);
    stale["syntax"]["declarations"]
        .as_array_mut()
        .unwrap()
        .retain(|symbol| symbol["kind"] != "property");
    fs::write(entry, serde_json::to_vec(&stale).unwrap()).unwrap();
    let (reparsed, stats) = live_ranked(root);
    assert_eq!(stats["files_parsed"], 1);
    assert_eq!(stats["cache_hits"], 0);
    assert_eq!(reparsed, cold);
    assert_eq!(watch_once()["syntax"]["updated"], 1);
}

#[test]
fn php_code_rank_matches_cached_definitions_after_cold_grouped_import_recovery() {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    let file = "checkout.php";
    let name = "resolvePath";
    let call = "(new LocalStore())->resolvePath();";
    fs::write(root.join("composer.json"), "{}").unwrap();
    fs::write(
        root.join(file),
        r#"<?php
namespace Fixture;
use Vendor\Tools\{Loader,};
interface Store {
    public function resolvePath(): string;
}
final class LocalStore implements Store {
    #[Route]
    public function resolvePath(): string {
        return '/tmp';
    }
}
(new LocalStore())->resolvePath();
"#,
    )
    .unwrap();

    let ig = || php_command(root);
    let search = || {
        let mut rows = json_lines(ig().args([
            "search", "-F", "-w", "--top", "1", "--rank", "code", "--json", "--stats", name, ".",
        ]));
        let stats = rows.pop().unwrap();
        assert_eq!(stats["_stats"]["used_index"], true, "{stats}");
        (rows, stats["_stats"]["code_rank"].clone())
    };
    json_value(ig().args(["watch", ".", "--once", "--json"]));
    let (cold, cold_stats) = search();
    assert_eq!(cold_stats["files_parsed"], 1);
    assert_eq!(cold_stats["cache_hits"], 0);

    let warmup = json_value(ig().args(["watch", ".", "--once", "--syntax-cache", "--json"]));
    assert_eq!(warmup["mode"], "unchanged");
    assert_eq!(warmup["syntax"]["updated"], 1);
    let (warm, warm_stats) = search();
    assert_eq!(warm_stats["files_parsed"], 0);
    assert_eq!(warm_stats["cache_hits"], 1);
    assert_eq!(cold, warm);

    assert_eq!(cold.len(), 3);
    assert_eq!(cold[0]["line"], 9);
    assert_eq!(
        cold[0]["definitions"],
        json!([{
            "kind":"method",
            "role":"implementation",
            "name":name,
            "signature":"#[Route] public function resolvePath(): string {",
            "name_range":{"line":9,"start_byte_column":21,"end_byte_column":32},
            "definition_range":{"start_line":8,"end_line":11},
        }])
    );
    assert_eq!(cold[1]["line"], 5);
    assert_eq!(cold[1]["definitions"][0]["role"], "signature");
    assert_eq!(cold[2], json!({"file":file,"line":13,"text":call}));
}

#[test]
fn php_code_rank_promotes_method_below_the_budget_and_preserves_matching_calls() {
    const CALL_FILES: usize = 17;
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    fs::write(root.join("composer.json"), "{}").unwrap();
    fs::create_dir(root.join("src")).unwrap();
    let ig = || php_command(root);
    let file = "src/definition.php";
    fs::write(
        root.join(file),
        concat!(
            "<?php\n",
            "interface Store {\n",
            "    public function seekPath(int $id): string;\n",
            "}\n",
            "final class LocalStore implements Store {\n",
            "    public function seekPath(int $id): string {\n",
            "        return 'path';\n",
            "    }\n",
            "}\n",
            "(new LocalStore())->seekPath(1);\n",
        ),
    )
    .unwrap();
    let call = "$store->seekPath(1);";
    let call_lines = format!("{call}\n").repeat(5);
    let calls = format!("<?php\n{call_lines}$store->SEEKPATH(0);\n");
    for index in 0..CALL_FILES {
        fs::write(root.join(format!("src/calls-{index:02}.php")), &calls).unwrap();
    }
    for index in 0..4 {
        fs::write(root.join(format!("src/readme-{index}.txt")), "Unrelated\n").unwrap();
    }

    let watch = json_value(ig().args(["watch", ".", "--once", "--syntax-cache", "--json"]));
    assert_eq!(watch["syntax"]["updated"], CALL_FILES + 1);

    let plain = json_lines(ig().args([
        "search", "-F", "-w", "-t", "php", "--top", "16", "--json", "seekPath", "src/",
    ]));
    assert_eq!(plain.len(), 16 * 5);
    assert!(plain.iter().all(|row| row["text"] == call));

    let mut ranked = json_lines(ig().args([
        "search", "-F", "-w", "-t", "php", "--top", "18", "--rank", "code", "--json", "--stats",
        "seekPath", "src/",
    ]));
    let stats = ranked.pop().unwrap();
    assert_eq!(stats["_stats"]["used_index"], true, "{stats}");
    let ranking = &stats["_stats"]["code_rank"];
    assert_eq!(ranking["budget_exhausted"], true);
    assert_eq!(ranking["files_parsed"], 0);
    assert!((1..=16).contains(&ranking["cache_hits"].as_u64().unwrap()));

    assert_eq!(ranked.len(), CALL_FILES * 5 + 3);
    for (index, line, end_line, role) in [(0, 6, 8, "implementation"), (1, 3, 3, "signature")] {
        let hit = &ranked[index];
        assert_eq!(hit["file"], file, "{stats}");
        assert_eq!(hit["line"], line);
        let definition = &hit["definitions"][0];
        assert_eq!(definition["kind"], "method");
        assert_eq!(definition["name"], "seekPath");
        assert_eq!(definition["role"], role);
        assert_eq!(
            definition["name_range"],
            json!({"line":line, "start_byte_column":21, "end_byte_column":29})
        );
        assert_eq!(
            definition["definition_range"],
            json!({"start_line":line, "end_line":end_line})
        );
    }
    assert_eq!(
        ranked[2],
        json!({"file":file, "line":10, "text":"(new LocalStore())->seekPath(1);"})
    );
    assert!(
        ranked[3..]
            .iter()
            .all(|row| row["text"] == call && row.get("definitions").is_none())
    );
}
