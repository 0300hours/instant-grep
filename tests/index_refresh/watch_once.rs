use std::fs::{self, FileTimes, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::time::Duration;

use serde_json::{Value, json};

use super::{
    WatchProcess, assert_indexed, assert_indexed_with_options, hold_index_lock, ig, project,
    refresh, search, start_watcher, success, wait_for, wait_for_indexed,
};

fn start_once(root: &Path, args: &[&str]) -> (WatchProcess, PathBuf) {
    let log = root.join(".ig/watch-once.log");
    let process = WatchProcess(
        ig(root)
            .args(["watch", "--once"])
            .args(args)
            .stdout(Stdio::piped())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .unwrap(),
    );
    (process, log)
}

fn finish_once(mut process: WatchProcess, log: &Path) -> Output {
    wait_for(log, || process.0.try_wait().unwrap().is_some());
    let mut stdout = Vec::new();
    process
        .0
        .stdout
        .take()
        .unwrap()
        .read_to_end(&mut stdout)
        .unwrap();
    Output {
        status: process.0.wait().unwrap(),
        stdout,
        stderr: fs::read(log).unwrap(),
    }
}

fn run_once(root: &Path, args: &[&str]) -> Output {
    let (process, log) = start_once(root, args);
    finish_once(process, &log)
}

fn report(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn refreshes_detected_project_changes_before_exiting() {
    let project = project();
    let root = project.path();
    fs::write(root.join("src/edited.txt"), "initial text\n").unwrap();
    fs::write(root.join("src/old.txt"), "one_shot_renamed_kwh\n").unwrap();
    fs::write(root.join("scripts/deleted.txt"), "one_shot_deleted_thg\n").unwrap();
    assert_eq!(report(run_once(root, &[".", "--json"]))["mode"], "rebuild");
    let postings = root.join(".ig/postings.bin");
    let base = fs::read(&postings).unwrap();

    fs::write(root.join("src/edited.txt"), "one_shot_new_content_zrx\n").unwrap();
    fs::write(root.join("scripts/added.txt"), "one_shot_added_vpm\n").unwrap();
    fs::rename(root.join("src/old.txt"), root.join("src/renamed.txt")).unwrap();
    fs::remove_file(root.join("scripts/deleted.txt")).unwrap();

    assert_eq!(
        report(run_once(root, &[".", "--json"])),
        json!({"mode":"overlay","updated":3,"removed":2})
    );
    assert_indexed(root, "one_shot_new_content_zrx", &["src/edited.txt"]);
    assert_indexed(root, "one_shot_added_vpm", &["scripts/added.txt"]);
    assert_indexed(root, "one_shot_renamed_kwh", &["src/renamed.txt"]);
    assert_indexed(root, "one_shot_deleted_thg", &[]);
    assert_eq!(fs::read(postings).unwrap(), base);
}

#[test]
fn limits_reconciliation_to_the_requested_directory() {
    let project = project();
    let root = project.path();
    success(ig(root).arg("index"));
    let context_pack = root.join(".ig/context.md");
    assert!(context_pack.is_file());

    fs::create_dir(root.join("src/nested")).unwrap();
    fs::write(root.join("src/nested/local.txt"), "scoped_once_local_fgr\n").unwrap();
    fs::write(
        root.join("scripts/sibling.txt"),
        "scoped_once_sibling_vxn\n",
    )
    .unwrap();

    assert_eq!(
        report(run_once(root, &["./src", "--json"])),
        json!({"mode":"overlay","updated":1,"removed":0})
    );
    assert_indexed(root, "scoped_once_local_fgr", &["src/nested/local.txt"]);
    assert_indexed(root, "scoped_once_sibling_vxn", &[]);
    assert!(!context_pack.exists());

    let state = root.join(".ig/index-state.json");
    let generation = fs::read(&state).unwrap();
    assert_eq!(
        report(run_once(root, &["./src", "--json"])),
        json!({"mode":"unchanged","updated":0,"removed":0})
    );
    assert_eq!(fs::read(state).unwrap(), generation);
}

#[test]
fn detects_size_and_timestamp_changes_independently() {
    let project = project();
    let root = project.path();
    let path = root.join("src/settings.txt");
    let args = [".", "--json"];
    fs::write(&path, "config_port_3000_qzv\n").unwrap();
    report(run_once(root, &args));
    let before = fs::metadata(&path).unwrap().modified().unwrap();
    let file = OpenOptions::new().write(true).open(&path).unwrap();

    fs::write(&path, "config_port_4000_qzv\n").unwrap();
    file.set_times(FileTimes::new().set_modified(before + Duration::from_secs(2)))
        .unwrap();
    let changed = fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(report(run_once(root, &args))["updated"], 1);
    assert_indexed(root, "config_port_4000_qzv", &["src/settings.txt"]);

    fs::write(&path, "config_port_5000_qzv\n").unwrap();
    file.set_times(FileTimes::new().set_modified(changed))
        .unwrap();
    assert_eq!(report(run_once(root, &args))["mode"], "unchanged");
    assert_indexed(root, "config_port_5000_qzv", &[]);
    assert_eq!(refresh(root, &["src/settings.txt"])["updated"], 1);
    assert_indexed(root, "config_port_5000_qzv", &["src/settings.txt"]);

    fs::write(&path, "config_port_6000_with_extra_text_qzv\n").unwrap();
    file.set_times(FileTimes::new().set_modified(changed))
        .unwrap();
    assert_eq!(report(run_once(root, &args))["updated"], 1);
    assert_indexed(
        root,
        "config_port_6000_with_extra_text_qzv",
        &["src/settings.txt"],
    );
}

#[test]
fn removes_files_that_become_ignored_binary_or_oversized() {
    let project = project();
    let root = project.path();
    let args = ["./src", "--max-file-size", "128", "--json"];
    let term = "watch_once_policy_marker_bfv";
    let contents = format!("{term}\n");
    let files = ["src/asset.txt", "src/large.txt", "src/later-ignored.txt"];
    fs::create_dir(root.join("src/target")).unwrap();
    fs::write(root.join("src/.ignore"), "ignored.txt\n").unwrap();
    for path in files
        .into_iter()
        .chain(["src/ignored.txt", "src/target/generated.txt"])
    {
        fs::write(root.join(path), &contents).unwrap();
    }
    assert_eq!(report(run_once(root, &args))["mode"], "rebuild");
    assert_indexed_with_options(root, term, &files, &["--max-file-size", "128"]);

    fs::write(root.join("src/.ignore"), "ignored.txt\nlater-ignored.txt\n").unwrap();
    fs::write(root.join("src/asset.txt"), format!("{term}\0\n")).unwrap();
    fs::write(root.join("src/large.txt"), contents.repeat(8)).unwrap();
    let result = report(run_once(root, &args));
    assert_eq!(result["mode"], "overlay");
    assert_eq!(result["removed"], 3);
    assert_indexed_with_options(root, term, &[], &["--max-file-size", "128"]);

    let relaxed_limit = ["./src", "--max-file-size", "1024", "--json"];
    assert_eq!(report(run_once(root, &relaxed_limit))["mode"], "rebuild");
    assert_indexed_with_options(root, term, &["src/large.txt"], &["--max-file-size", "1024"]);
}

#[test]
fn compacts_when_successive_batches_exceed_the_overlay_budget() {
    let project = project();
    let root = project.path();
    let args = ["./src", "--json"];
    let term = "watch_once_compact_marker_gjp";
    let paths: Vec<_> = (0..101)
        .map(|i| format!("src/changed-{i:03}.txt"))
        .collect();
    report(run_once(root, &args));

    for path in &paths[..60] {
        fs::write(root.join(path), term).unwrap();
    }
    assert_eq!(
        report(run_once(root, &args)),
        json!({"mode":"overlay","updated":60,"removed":0})
    );
    for path in &paths[60..] {
        fs::write(root.join(path), term).unwrap();
    }
    assert_eq!(report(run_once(root, &args))["mode"], "rebuild");
    let expected: Vec<_> = paths.iter().map(String::as_str).collect();
    assert_indexed(root, term, &expected);
}

#[test]
fn reports_a_partial_publication_failure_and_repairs_it_on_retry() {
    let project = project();
    let root = project.path();
    let args = [".", "--json"];
    report(run_once(root, &args));
    let term = "watch_once_publish_failure_marker_snd";
    fs::write(root.join("src/new.txt"), term).unwrap();

    // Force the lexicon rename to fail after overlay postings are published.
    let blocked_lexicon = root.join(".ig/overlay_lex.bin");
    fs::create_dir(&blocked_lexicon).unwrap();
    let failed = run_once(root, &args);
    assert!(!failed.status.success());
    assert!(failed.stdout.is_empty());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("overlay_lex.bin"));
    assert!(root.join(".ig/overlay.bin").is_file());

    // Keep search from scheduling a background repair during the assertion.
    let lock = hold_index_lock(root);
    assert_eq!(search(root, term), [json!({"file":"src/new.txt"})]);
    drop(lock);

    fs::remove_dir(blocked_lexicon).unwrap();
    assert_eq!(report(run_once(root, &args))["mode"], "rebuild");
    assert_indexed(root, term, &["src/new.txt"]);
}

#[test]
fn waits_for_the_index_writer_before_scanning_and_publishing() {
    let project = project();
    let root = project.path();
    let args = [".", "--json"];
    report(run_once(root, &args));
    let state = root.join(".ig/index-state.json");
    let generation = fs::read(&state).unwrap();
    let lock = hold_index_lock(root);
    fs::write(root.join("src/early.txt"), "watch_once_waiting_first_hvb").unwrap();
    let (mut process, log) = start_once(root, &args);
    std::thread::sleep(Duration::from_millis(250));
    assert!(process.0.try_wait().unwrap().is_none());
    assert_eq!(fs::read(state).unwrap(), generation);

    fs::write(root.join("src/late.txt"), "watch_once_waiting_second_czj").unwrap();
    drop(lock);
    assert_eq!(
        report(finish_once(process, &log)),
        json!({"mode":"overlay","updated":2,"removed":0})
    );
    assert_indexed(root, "watch_once_waiting_first_hvb", &["src/early.txt"]);
    assert_indexed(root, "watch_once_waiting_second_czj", &["src/late.txt"]);
}

#[test]
fn defaults_to_the_current_directory_and_rejects_invalid_paths() {
    let project = project();
    let root = project.path();
    report(run_once(root, &["--json"]));
    let term = "watch_once_default_dir_qkm";
    fs::write(root.join("src/default.txt"), term).unwrap();

    let output = run_once(root, &[]);
    assert!(output.status.success());
    assert!(output.stdout.is_empty());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("Refreshed index (1 updated, 0 removed)")
    );
    assert_indexed(root, term, &["src/default.txt"]);

    let state = root.join(".ig/index-state.json");
    let generation = fs::read(&state).unwrap();
    for invalid in ["missing", "src/default.txt"] {
        let output = run_once(root, &[invalid, "--json"]);
        assert!(!output.status.success(), "accepted {invalid}");
        assert!(output.stdout.is_empty());
        assert_eq!(fs::read(&state).unwrap(), generation);
    }
}

#[test]
fn shares_the_index_with_a_running_watcher() {
    let project = project();
    let root = project.path();
    report(run_once(root, &[".", "--json"]));
    let (_watcher, log) = start_watcher(root, "./src");

    fs::write(root.join("src/watched.txt"), "continuous_watch_batch_wzj\n").unwrap();
    fs::write(root.join("scripts/agent.txt"), "one_shot_watch_batch_mxg\n").unwrap();
    assert_eq!(
        report(run_once(root, &["./scripts", "--json"])),
        json!({"mode":"overlay","updated":1,"removed":0})
    );
    wait_for_indexed(
        &log,
        root,
        "continuous_watch_batch_wzj",
        &["src/watched.txt"],
    );
    wait_for_indexed(
        &log,
        root,
        "one_shot_watch_batch_mxg",
        &["scripts/agent.txt"],
    );
}
