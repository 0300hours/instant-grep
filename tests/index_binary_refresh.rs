use std::fs;
use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};
use tempfile::TempDir;

const NEEDLE: &str = "binary_refresh_marker_xyz";
const BINARY: &str = "binary_refresh_marker_xyz\0payload\n";

fn project() -> TempDir {
    let project = tempfile::tempdir().unwrap();
    fs::create_dir(project.path().join(".ig")).unwrap();
    // Keep searches selective and a one-file overlay below the compaction limit.
    for i in 0..12 {
        fs::write(
            project.path().join(format!("fixture-{i}.txt")),
            format!("unrelated text fixture {i}\n"),
        )
        .unwrap();
    }
    project
}

fn ig(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ig"));
    command
        .current_dir(root)
        .env("IG_CACHE_DIR", root.join(".ig/cache"))
        .env("IG_SEMANTIC", "0")
        .env("IG_TELEMETRY_DISABLED", "1")
        .env_remove("HOME")
        .env_remove("XDG_CONFIG_HOME");
    command
}

fn index(root: &Path) -> String {
    let output = ig(root).args(["index", "."]).output().unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    stderr.into_owned()
}

fn assert_search(root: &Path, expected: &[&str]) {
    let output = ig(root)
        .args(["search", "-l", "--json", "--stats", NEEDLE, "."])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(i32::from(expected.is_empty())),
        "{stdout}\n{stderr}"
    );
    let mut records = stdout
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap());
    let stats = records.next_back().unwrap();
    assert_eq!(stats["_stats"]["used_index"], true, "{stdout}");
    let expected: Vec<_> = expected
        .iter()
        .map(|path| json!({ "file": path }))
        .collect();
    assert_eq!(records.collect::<Vec<_>>(), expected, "{stdout}");
}

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(root)
        .args([
            "-c",
            "user.name=Index Test",
            "-c",
            "user.email=index-test@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=.ig/no-hooks",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn init_git(root: &Path) {
    git(root, &["init", "-q"]);
    fs::write(root.join(".gitignore"), ".ig/\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "Initial files"]);
}

fn add_binaries(root: &Path) {
    for i in 0..101 {
        fs::write(root.join(format!("asset-{i}.txt")), BINARY).unwrap();
    }
}

#[test]
fn text_to_binary_matches_a_clean_build() {
    let fixture = project();
    let root = fixture.path();
    let path = root.join("converted.txt");
    fs::write(&path, NEEDLE).unwrap();
    index(root);
    assert_search(root, &["converted.txt"]);

    fs::write(&path, BINARY).unwrap();
    let refresh = index(root);
    assert!(refresh.contains("building overlay"), "{refresh}");
    assert_search(root, &[]);

    let clean = project();
    fs::write(clean.path().join("converted.txt"), BINARY).unwrap();
    index(clean.path());
    assert_search(clean.path(), &[]);
}

#[test]
fn text_added_by_an_overlay_can_become_binary() {
    let project = project();
    let root = project.path();
    index(root);

    let path = root.join("added.txt");
    fs::write(&path, NEEDLE).unwrap();
    index(root);
    assert_search(root, &["added.txt"]);

    fs::write(&path, BINARY).unwrap();
    let refresh = index(root);
    assert!(refresh.contains("building overlay"), "{refresh}");
    assert_search(root, &[]);
}

#[test]
fn unchanged_binaries_do_not_trigger_a_rebuild() {
    let project = project();
    let root = project.path();
    add_binaries(root);
    index(root);

    let refresh = index(root);
    assert!(refresh.contains("Index is up to date"), "{refresh}");
    assert_search(root, &[]);
}

#[test]
fn filesystem_refresh_counts_only_eligible_new_files() {
    let project = project();
    let root = project.path();
    index(root);

    add_binaries(root);
    fs::write(root.join("added.txt"), NEEDLE).unwrap();
    let refresh = index(root);
    assert!(
        refresh.contains("Detected 1 changed files, building overlay"),
        "{refresh}"
    );
    assert_search(root, &["added.txt"]);
}

#[test]
fn git_refresh_skips_new_binaries_and_invalidates_converted_text() {
    let project = project();
    let root = project.path();
    let path = root.join("converted.txt");
    fs::write(&path, NEEDLE).unwrap();
    init_git(root);
    index(root);

    add_binaries(root);
    fs::write(&path, BINARY).unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "Convert text and add assets"]);
    let refresh = index(root);
    assert!(
        refresh.contains("Detected 1 changed files, building overlay"),
        "{refresh}"
    );
    assert_search(root, &[]);
}

#[test]
fn empty_git_diff_checks_the_live_index_count() {
    let project = project();
    let root = project.path();
    let text_path = root.join("converted.txt");
    let binary_path = root.join("asset.txt");
    fs::write(&text_path, NEEDLE).unwrap();
    fs::write(&binary_path, BINARY).unwrap();
    init_git(root);
    index(root);

    fs::write(&text_path, BINARY).unwrap();
    fs::write(&binary_path, NEEDLE).unwrap();
    index(root);
    assert_search(root, &["asset.txt"]);

    // The new HEAD has the base tree, and the live count is still one in
    // either case. The overlay needs to reflect which path is text.
    fs::write(&text_path, NEEDLE).unwrap();
    fs::write(&binary_path, BINARY).unwrap();
    git(root, &["commit", "--allow-empty", "-qm", "Same tree"]);
    index(root);
    assert_search(root, &["converted.txt"]);
}

#[test]
fn empty_git_diff_checks_a_restored_binary() {
    let project = project();
    let root = project.path();
    let path = root.join("asset.txt");
    fs::write(&path, BINARY).unwrap();
    init_git(root);
    index(root);

    fs::write(&path, NEEDLE).unwrap();
    index(root);
    assert_search(root, &["asset.txt"]);

    fs::write(&path, BINARY).unwrap();
    git(root, &["commit", "--allow-empty", "-qm", "Same tree"]);
    index(root);
    assert_search(root, &[]);
}

#[test]
fn binary_prefix_boundary_and_binary_to_text_match_the_build() {
    let project = project();
    let root = project.path();
    let mut bytes = NEEDLE.as_bytes().to_vec();
    bytes.resize(8191, b' ');
    bytes.push(0);
    let inside = root.join("inside.txt");
    fs::write(&inside, &bytes).unwrap();
    index(root);
    assert_search(root, &[]);

    bytes.insert(8191, b' ');
    fs::write(root.join("outside.txt"), &bytes).unwrap();
    let refresh = index(root);
    assert!(
        refresh.contains("Detected 1 changed files, building overlay"),
        "{refresh}"
    );
    assert_search(root, &["outside.txt"]);

    fs::write(inside, NEEDLE).unwrap();
    let output = ig(root)
        .args(["index", "--max-file-size", "0", "."])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_search(root, &["inside.txt", "outside.txt"]);
}
