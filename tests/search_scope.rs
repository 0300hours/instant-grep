use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

#[path = "support/syntax.rs"]
mod support;

const NEEDLE: &str = "search_scope_marker_xyz";

fn ig(root: &Path) -> Command {
    let mut command = support::command(root, ".test-state");
    command.env("IG_LOCAL_INDEX", "0").env("IG_SEMANTIC", "0");
    command
}

fn index(root: &Path, options: &[&str]) -> Value {
    support::json_value(
        ig(root)
            .args(["watch", ".", "--once", "--json"])
            .args(options),
    )
}

fn write(root: &Path, file: &str, source: &str) {
    let path = root.join(file);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, source).unwrap();
}

fn fixtures(root: &Path) {
    for n in 0..12 {
        write(root, &format!("unrelated-{n}.txt"), "unrelated content\n");
    }
}

fn search(root: &Path, options: &[&str], paths: &[&str], live: bool) -> Output {
    let mut command = ig(root);
    command
        .args(["search", "-F", "-l", "--json", "--stats"])
        .args(options);
    if live {
        command.arg("--no-index");
    }
    command.arg(NEEDLE).args(paths).output().unwrap()
}

fn assert_search(root: &Path, options: &[&str], paths: &[&str], files: &[&str], indexed: bool) {
    for live in [false, true] {
        let output = search(root, options, paths, live);
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            output.status.code(),
            Some(i32::from(files.is_empty())),
            "{options:?} {paths:?} live={live}: {stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut records: Vec<Value> = stdout
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        if !live {
            let stats = records
                .pop()
                .expect("expected a stats row from a ready index");
            assert_eq!(stats["_stats"]["used_index"], indexed, "{stdout}");
        }
        let actual: Vec<_> = records
            .iter()
            .map(|record| record["file"].as_str().unwrap().replace('\\', "/"))
            .collect();
        assert_eq!(actual, files, "{options:?} {paths:?} live={live}");
    }
}

#[test]
fn invalid_and_outside_explicit_paths_are_errors() {
    let project = support::package_project();
    let root = project.path();
    let outside = support::package_project();
    write(root, "match.txt", NEEDLE);
    index(root, &[]);

    for live in [false, true] {
        for (paths, message) in [
            (vec!["missing.txt"], "resolve search path"),
            (vec![".", "missing.txt"], "resolve search path"),
            (
                vec![".", outside.path().to_str().unwrap()],
                "outside project root",
            ),
        ] {
            let output = search(root, &[], &paths, live);
            assert_eq!(output.status.code(), Some(2), "{paths:?}");
            assert!(output.stdout.is_empty(), "{paths:?}");
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(stderr.contains(message), "{paths:?}: {stderr}");
        }
    }
}

#[test]
fn one_absolute_directory_can_select_another_project() {
    let project = support::package_project();
    let outside = support::package_project();
    let root = project.path();
    let target = outside.path().to_str().unwrap();
    write(root, "local.txt", NEEDLE);
    fixtures(outside.path());
    write(outside.path(), "external.txt", NEEDLE);
    support::json_value(ig(root).args(["watch", target, "--once", "--json"]));

    assert_search(root, &[], &[target], &["external.txt"], true);
}

#[cfg(unix)]
#[test]
fn a_named_symlink_must_resolve_inside_the_project() {
    let project = support::package_project();
    let outside = support::package_project();
    let root = project.path();
    write(root, "local.txt", NEEDLE);
    write(outside.path(), "external.txt", NEEDLE);
    std::os::unix::fs::symlink(outside.path().join("external.txt"), root.join("link.txt")).unwrap();
    index(root, &[]);

    for live in [false, true] {
        let output = search(root, &[], &["link.txt"], live);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stderr.contains("outside project root"), "{stderr}");
    }
}

#[test]
fn directories_and_explicit_files_form_a_union() {
    let project = support::package_project();
    let root = project.path();
    fixtures(root);
    write(root, "src/inside.txt", NEEDLE);
    write(root, "src-sibling/elsewhere.txt", NEEDLE);
    write(root, "src-sibling/updated.txt", "unrelated text\n");
    write(root, "ignored.txt", NEEDLE);
    write(root, ".ignore", "ignored.txt\n");
    index(root, &[]);

    assert_search(root, &[], &["src"], &["src/inside.txt"], true);
    assert_search(root, &[], &["ignored.txt"], &["ignored.txt"], false);
    assert_search(
        root,
        &[],
        &[".", "src/inside.txt", "ignored.txt"],
        &["ignored.txt", "src-sibling/elsewhere.txt", "src/inside.txt"],
        false,
    );

    write(root, "src-sibling/updated.txt", NEEDLE);
    assert_search(
        root,
        &[],
        &["src", "src-sibling/updated.txt"],
        &["src-sibling/updated.txt", "src/inside.txt"],
        false,
    );
}

#[test]
fn search_options_must_fit_the_published_index() {
    let project = support::package_project();
    let root = project.path();
    fixtures(root);
    write(root, "small.txt", NEEDLE);
    write(root, "big.txt", &format!("{NEEDLE} {}", "x".repeat(70)));
    write(root, "node_modules/dependency.txt", NEEDLE);
    index(root, &["--max-file-size", "40"]);

    assert_search(
        root,
        &["--max-file-size", "30"],
        &["."],
        &["small.txt"],
        true,
    );
    assert_search(
        root,
        &["--max-file-size", "0"],
        &["."],
        &["big.txt", "small.txt"],
        false,
    );
    assert_search(
        root,
        &["--max-file-size", "40", "--no-default-excludes"],
        &["."],
        &["node_modules/dependency.txt", "small.txt"],
        false,
    );
    index(root, &["--no-default-excludes"]);
    assert_search(root, &[], &["."], &["big.txt", "small.txt"], false);
}

#[test]
fn indexed_search_rechecks_the_current_binary_prefix() {
    let project = support::package_project();
    let root = project.path();
    fixtures(root);
    write(root, "sample.txt", NEEDLE);
    index(root, &[]);
    assert_search(root, &[], &["."], &["sample.txt"], true);

    // The ready index still nominates this path using the old text contents.
    write(root, "sample.txt", &format!("{NEEDLE}\0binary\n"));
    assert_search(root, &[], &["."], &[], true);

    // Both search paths check the same prefix length.
    write(
        root,
        "sample.txt",
        &format!("{NEEDLE}\n{}\0", "x".repeat(8192)),
    );
    assert_search(root, &[], &["."], &["sample.txt"], true);
}

#[test]
fn positive_globs_can_include_ignored_files_and_index_overlay_paths() {
    let project = support::package_project();
    let root = project.path();
    fixtures(root);
    write(root, "visible.py", NEEDLE);
    write(root, "ignored.py", NEEDLE);
    write(root, ".ignore", "ignored.py\n");
    index(root, &[]);

    write(root, "visible.py", &format!("{NEEDLE} updated\n"));
    assert_eq!(index(root, &[])["mode"], "overlay");
    assert_search(root, &[], &["."], &["visible.py"], true);
    assert_search(root, &["-g", "visible.py"], &["."], &["visible.py"], true);
    assert_search(
        root,
        &["-g", "*.py"],
        &["."],
        &["ignored.py", "visible.py"],
        false,
    );
}
