use std::fs;

#[path = "support/syntax.rs"]
mod support;

#[test]
fn licenses_prints_embedded_notices_without_initializing_state() {
    let outside_project = tempfile::tempdir().unwrap();
    let root = outside_project.path();
    let output = support::command(root, "state")
        .arg("licenses")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    assert_eq!(output.stdout, include_bytes!("../THIRD_PARTY_NOTICES"));
    assert_eq!(fs::read_dir(root).unwrap().count(), 0);

    let help = support::command(root, "state")
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success(), "{help:?}");
    assert!(String::from_utf8(help.stdout).unwrap().contains("licenses"));
}

#[test]
fn licenses_remains_searchable_as_a_literal() {
    let project = support::package_project();
    let root = project.path();
    fs::write(root.join("example.txt"), "bundled licenses\n").unwrap();
    for args in [
        ["search", "-F", "licenses", "example.txt"],
        ["-F", "--", "licenses", "example.txt"],
    ] {
        let rows = support::json_lines(
            support::command(root, "state")
                .args(["--no-index", "--json"])
                .args(args),
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["text"], "bundled licenses");
    }
}
