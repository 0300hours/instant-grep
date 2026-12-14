use std::fs::{self, FileTimes, OpenOptions};
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

#[path = "index_refresh/watch_once.rs"]
mod watch_once;

fn project() -> TempDir {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    for dir in [".ig", "src", "scripts"] {
        fs::create_dir(root.join(dir)).unwrap();
    }
    fs::write(root.join("Cargo.toml"), "[package]\nname = \"fixture\"\n").unwrap();
    for i in 0..50 {
        fs::write(root.join(format!("fixture-{i}.txt")), "unrelated text\n").unwrap();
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
        .env("XDG_CONFIG_HOME", root.join(".ig/config"));
    command
}

fn success(command: &mut Command) -> Output {
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "{command:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
}

fn refresh(root: &Path, paths: &[&str]) -> Value {
    let mut command = ig(root);
    command.args(["index", "--json"]);
    for path in paths {
        command.args(["--changed", path]);
    }
    serde_json::from_slice(&success(&mut command).stdout).unwrap()
}

fn search(root: &Path, term: &str) -> Vec<Value> {
    search_with_options(root, term, &[])
}

fn search_with_options(root: &Path, term: &str, options: &[&str]) -> Vec<Value> {
    let output = ig(root)
        .args(["search", "-F", "-l", "--json", "--stats", term, "."])
        .args(options)
        .output()
        .unwrap();
    assert!(
        matches!(output.status.code(), Some(0 | 1)),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn assert_indexed(root: &Path, term: &str, files: &[&str]) {
    assert_indexed_with_options(root, term, files, &[]);
}

fn assert_indexed_with_options(root: &Path, term: &str, files: &[&str], options: &[&str]) {
    let mut records = search_with_options(root, term, options);
    assert_eq!(records.pop().unwrap()["_stats"]["used_index"], true);
    let expected: Vec<_> = files.iter().map(|path| json!({ "file": path })).collect();
    assert_eq!(records, expected);
}

#[test]
fn refresh_only_applies_reported_edits_and_keeps_earlier_postings() {
    let project = project();
    let root = project.path();
    let a = root.join("src/a.rs");
    fs::write(&a, "pub fn old_identifier_qzx() {}\n").unwrap();
    fs::write(root.join("src/b.rs"), "initial fixture\n").unwrap();
    success(ig(root).arg("index"));
    let base = fs::read(root.join(".ig/postings.bin")).unwrap();
    let before = fs::metadata(&a).unwrap().modified().unwrap();
    fs::write(&a, "pub fn new_identifier_kmx() {}\n").unwrap();
    OpenOptions::new()
        .write(true)
        .open(&a)
        .unwrap()
        .set_times(FileTimes::new().set_modified(before))
        .unwrap();
    fs::write(root.join("src/b.rs"), "second_batch_marker_agf\n").unwrap();

    assert_eq!(
        refresh(root, &["src/a.rs", a.to_str().unwrap()]),
        json!({"mode":"overlay","updated":1,"removed":0})
    );
    assert_indexed(root, "new_identifier_kmx", &["src/a.rs"]);
    assert_indexed(root, "second_batch_marker_agf", &[]);
    let read = success(ig(root).args(["read", "-s", "src/a.rs"]));
    assert!(String::from_utf8_lossy(&read.stdout).contains("new_identifier_kmx"));
    let context = success(ig(root).args(["context", "src/a.rs", "1"]));
    assert!(String::from_utf8_lossy(&context.stdout).contains("new_identifier_kmx"));

    fs::write(
        &a,
        "pub fn new_identifier_kmx() {}\npub fn unreported_name_uzq() {}\n",
    )
    .unwrap();
    assert_eq!(refresh(root, &["src/b.rs"])["mode"], "overlay");
    assert_indexed(root, "new_identifier_kmx", &["src/a.rs"]);
    assert_indexed(root, "unreported_name_uzq", &[]);
    assert_indexed(root, "second_batch_marker_agf", &["src/b.rs"]);
    assert_eq!(base, fs::read(root.join(".ig/postings.bin")).unwrap());
}

#[test]
fn refresh_applies_rename_and_keeps_ineligible_paths_out() {
    let project = project();
    let root = project.path();
    fs::write(root.join("src/.ignore"), "ignored.rs\n").unwrap();
    let term = "renamed_file_marker_pwv";
    fs::write(root.join("src/old name.rs"), term).unwrap();
    success(ig(root).arg("index"));
    fs::rename(root.join("src/old name.rs"), root.join("src/new name.rs")).unwrap();
    fs::write(root.join("src/ignored.rs"), term).unwrap();

    assert_eq!(
        refresh(
            root,
            &["src/old name.rs", "src/new name.rs", "src/ignored.rs"]
        ),
        json!({"mode":"overlay","updated":1,"removed":1})
    );
    assert_indexed(root, term, &["src/new name.rs"]);

    let outside = ig(root)
        .args(["index", "--changed", "../outside.rs"])
        .output()
        .unwrap();
    assert!(!outside.status.success());
    #[cfg(unix)]
    {
        let external = tempfile::tempdir().unwrap();
        fs::write(
            external.path().join("external.rs"),
            "linked_file_marker_ewj",
        )
        .unwrap();
        std::os::unix::fs::symlink(external.path(), root.join("src/alias")).unwrap();
        assert_eq!(
            refresh(root, &["src/alias/external.rs"])["mode"],
            "unchanged"
        );
        assert_indexed(root, "linked_file_marker_ewj", &[]);
    }
    fs::write(root.join("src/new name.rs"), format!("{term}\0")).unwrap();
    assert_eq!(refresh(root, &["src/new name.rs"])["removed"], 1);
    assert_indexed(root, term, &[]);
}

#[test]
fn incomplete_publish_uses_live_search_and_can_be_rebuilt() {
    let project = project();
    let root = project.path();
    let term = "new_after_interruption_zjq";
    success(ig(root).arg("index"));
    let state = root.join(".ig/index-state.json");
    let mut marker: Value = serde_json::from_slice(&fs::read(&state).unwrap()).unwrap();
    marker["ready"] = false.into();
    fs::write(state, marker.to_string()).unwrap();
    fs::write(root.join("src/new.rs"), term).unwrap();

    // Stand in for a live writer to keep the search from scheduling repair.
    let lock = hold_index_lock(root);
    assert_eq!(search(root, term), [json!({"file":"src/new.rs"})]);
    drop(lock);

    assert_eq!(refresh(root, &["src/new.rs"])["mode"], "rebuild");
    assert_indexed(root, term, &["src/new.rs"]);
}

struct WatchProcess(Child);

impl Drop for WatchProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for(log: &Path, mut expected: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(12);
    while !expected() {
        assert!(
            Instant::now() < deadline,
            "watch log:\n{}",
            fs::read_to_string(log).unwrap()
        );
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn hold_index_lock(root: &Path) -> fs::File {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join(".ig/index.lock"))
        .unwrap();
    lock.lock().unwrap();
    lock
}

fn start_watcher(root: &Path, directory: &str) -> (WatchProcess, std::path::PathBuf) {
    let log = root.join(".ig/watch.log");
    let watcher = WatchProcess(
        ig(root)
            .args(["watch", directory])
            .stdout(Stdio::null())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap(),
    );
    wait_for(&log, || {
        fs::read_to_string(&log).unwrap().contains("Watching ")
    });
    (watcher, log)
}

fn wait_for_indexed(log: &Path, root: &Path, term: &str, files: &[&str]) {
    let expected: Vec<_> = files.iter().map(|file| json!({ "file": file })).collect();
    wait_for(log, || {
        search(root, term)
            .split_last()
            .is_some_and(|(stats, records)| {
                stats["_stats"]["used_index"] == true && records == expected
            })
    });
}

#[test]
fn watcher_refreshes_only_its_directory_and_preserves_agent_updates() {
    let project = project();
    let root = project.path();
    fs::remove_file(root.join("Cargo.toml")).unwrap();
    success(ig(root).arg("index"));
    fs::write(root.join("src/before.rs"), "startup_reconcile_hkm").unwrap();
    fs::write(root.join("scripts/outside.rs"), "outside_directory_xbg").unwrap();

    let (_watch, log) = start_watcher(root, "./src");
    wait_for_indexed(&log, root, "startup_reconcile_hkm", &["src/before.rs"]);
    wait_for_indexed(&log, root, "outside_directory_xbg", &[]);

    fs::write(root.join("scripts/later.rs"), "later_outside_marker_nsc").unwrap();
    fs::create_dir(root.join("src/target")).unwrap();
    fs::write(root.join("src/target/generated.rs"), "generated_marker_kpq").unwrap();
    fs::create_dir(root.join("src/sub")).unwrap();
    fs::write(root.join("src/sub/new.rs"), "watch_event_marker_gek").unwrap();
    assert_eq!(refresh(root, &["scripts/outside.rs"])["mode"], "overlay");
    wait_for_indexed(&log, root, "watch_event_marker_gek", &["src/sub/new.rs"]);
    wait_for_indexed(&log, root, "later_outside_marker_nsc", &[]);
    wait_for_indexed(&log, root, "generated_marker_kpq", &[]);
    wait_for_indexed(&log, root, "outside_directory_xbg", &["scripts/outside.rs"]);

    fs::rename(root.join("src/sub"), root.join("src/moved")).unwrap();
    wait_for_indexed(&log, root, "watch_event_marker_gek", &["src/moved/new.rs"]);
    wait_for_indexed(&log, root, "outside_directory_xbg", &["scripts/outside.rs"]);
}
