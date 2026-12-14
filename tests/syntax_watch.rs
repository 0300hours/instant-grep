use std::collections::HashSet;
use std::fs::{self, FileTimes, OpenOptions};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tempfile::TempDir;

#[path = "support/syntax.rs"]
mod syntax;

use syntax::{command, json_lines, json_value};

fn project() -> TempDir {
    let project = tempfile::tempdir().unwrap();
    let root = project.path();
    for dir in [".ig", "src", "scripts"] {
        fs::create_dir(root.join(dir)).unwrap();
    }
    fs::write(root.join("pyproject.toml"), "[project]\nname = 'fixture'\n").unwrap();
    for i in 0..12 {
        fs::write(root.join(format!("file-{i}.txt")), "unrelated text\n").unwrap();
    }
    project
}

fn ig(root: &Path) -> Command {
    let mut command = command(root, ".ig");
    command.env("IG_SEMANTIC", "0");
    command
}

fn watch_once(root: &Path, directory: &str) -> Value {
    json_value(ig(root).args(["watch", directory, "--once", "--syntax-cache", "--json"]))
}

fn entries(root: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(root.join(".ig/syntax"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .collect();
    paths.sort();
    paths
}

fn assert_indexed_file(root: &Path, name: &str, file: &str) {
    let hits = json_lines(ig(root).args(["search", "-F", "-l", "--json", "--stats", name, "."]));
    assert_eq!(hits[0], json!({"file":file}));
    assert_eq!(hits[1]["_stats"]["used_index"], true);
}

fn symbol(root: &Path, file: &str) -> Value {
    json_value(ig(root).args(["symbols", file, "--syntax", "--json"]))
}

#[test]
fn once_warms_unchanged_index_and_detects_edit_with_same_metadata() {
    let project = project();
    let root = project.path();
    let path = root.join("src/app.py");
    fs::write(&path, "def before():\n    pass\n\n# first\n").unwrap();
    fs::write(root.join("src/app.pyi"), "def stub() -> None: ...\n").unwrap();

    let report = json_value(ig(root).args(["watch", ".", "--once", "--json"]));
    assert!(report.get("syntax").is_none());
    assert!(!root.join(".ig/syntax").exists());

    let warmed = watch_once(root, ".");
    assert_eq!(warmed["mode"], "unchanged");
    assert_eq!(
        warmed["syntax"],
        json!({"updated":2,"removed":0,"skipped":0})
    );
    assert_eq!(watch_once(root, ".")["syntax"]["skipped"], 2);

    let previous = fs::metadata(&path).unwrap();
    fs::write(&path, "# first\n\ndef afterx():\n    pass\n").unwrap();
    OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(previous.modified().unwrap()))
        .unwrap();
    assert_eq!(previous.len(), fs::metadata(&path).unwrap().len());

    let symbol = symbol(root, "src/app.py");
    assert_eq!(symbol["name"], "afterx");
    assert_eq!(symbol["line"], 3);
    let refreshed = watch_once(root, ".");
    assert_eq!(refreshed["mode"], "unchanged");
    assert_eq!(
        refreshed["syntax"],
        json!({"updated":1,"removed":0,"skipped":1})
    );
}

#[test]
fn scoped_once_reconciles_renames_and_ignore_rules_in_its_directory() {
    let project = project();
    let root = project.path();
    fs::write(root.join("src/first.py"), "def first(): pass\n").unwrap();
    fs::write(root.join("src/ignore.py"), "def ignored(): pass\n").unwrap();
    fs::write(root.join("scripts/outside.py"), "def outside(): pass\n").unwrap();
    assert_eq!(watch_once(root, ".")["syntax"]["updated"], 3);

    fs::rename(root.join("src/first.py"), root.join("src/first.pyi")).unwrap();
    fs::write(root.join("src/.ignore"), "ignore.py\n").unwrap();
    fs::remove_file(root.join("scripts/outside.py")).unwrap();
    assert_eq!(
        watch_once(root, "src")["syntax"],
        json!({"updated":1,"removed":2,"skipped":0})
    );
    assert_eq!(entries(root).len(), 2);
    assert_eq!(watch_once(root, ".")["syntax"]["removed"], 1);
    assert_eq!(entries(root).len(), 1);
}

#[test]
fn once_warms_mixed_languages_and_changes_revision_on_tsx_rename() {
    let project = project();
    let root = project.path();
    let fixtures = [
        ("src/app.py", "def run(): pass\n", "run", 1),
        ("src/app.rs", "pub fn answer() -> u32 { 42 }\n", "answer", 1),
        (
            "src/logic.ts",
            "export function normalize(value: number): number { return value; }\n",
            "normalize",
            1,
        ),
        (
            "src/app.tsx",
            "export function App() { return <p>Hello</p>; }\n",
            "App",
            1,
        ),
        (
            "src/util.js",
            "export function double(value) { return value * 2; }\n",
            "double",
            1,
        ),
        (
            "src/panel.jsx",
            "export function Panel() { return <section />; }\n",
            "Panel",
            1,
        ),
        (
            "src/app.go",
            "package example\n\nfunc Enabled() bool { return true }\n",
            "Enabled",
            3,
        ),
        (
            "src/formatter.php",
            "<?php\n\nfunction formatValue(string $value): string { return $value; }\n",
            "formatValue",
            3,
        ),
    ];
    let file_count = fixtures.len();
    for (path, source, _, _) in fixtures {
        fs::write(root.join(path), source).unwrap();
    }
    let lexical_only = json_value(ig(root).args(["watch", ".", "--once", "--json"]));
    assert!(lexical_only.get("syntax").is_none());
    assert!(!root.join(".ig/syntax").exists());
    assert_eq!(
        watch_once(root, ".")["syntax"],
        json!({"updated":file_count,"removed":0,"skipped":0})
    );
    for (path, _, name, line) in fixtures {
        let result = symbol(root, path);
        assert_eq!(result["name"], name);
        assert_eq!(result["definition_range"]["start_line"], line);
    }
    assert_eq!(watch_once(root, ".")["syntax"]["skipped"], file_count);

    let before: Vec<_> = entries(root)
        .into_iter()
        .map(|path| {
            let entry: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            (path, entry)
        })
        .collect();
    let revisions: HashSet<_> = before
        .iter()
        .map(|(_, entry)| entry["revision"].to_string())
        .collect();
    assert_eq!(revisions.len(), file_count - 1); // JS and JSX share a parser revision.
    fs::rename(root.join("src/logic.ts"), root.join("src/logic.tsx")).unwrap();
    assert_eq!(
        watch_once(root, ".")["syntax"],
        json!({"updated":1,"removed":1,"skipped":file_count - 1})
    );
    let after = entries(root);
    let (_, removed) = before
        .iter()
        .find(|(path, _)| !after.contains(path))
        .unwrap();
    let added = after
        .iter()
        .find(|path| before.iter().all(|(old, _)| old != *path))
        .unwrap();
    let added: Value = serde_json::from_slice(&fs::read(added).unwrap()).unwrap();
    assert_eq!(added["content"], removed["content"]);
    assert_ne!(added["revision"], removed["revision"]);
    assert_eq!(symbol(root, "src/logic.tsx")["name"], "normalize");
    assert_eq!(watch_once(root, ".")["syntax"]["skipped"], file_count);
}

#[test]
fn once_keeps_lexical_index_on_cache_write_failure_and_repairs_corruption() {
    let project = project();
    let root = project.path();
    let source = "src/app.py";
    fs::write(root.join(source), "def current_name(): pass\n").unwrap();
    let cache_path = root.join(".ig/syntax");
    fs::write(&cache_path, "blocks cache directory creation").unwrap();

    let failed = ig(root)
        .args(["watch", ".", "--once", "--syntax-cache", "--json"])
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("refreshing syntax cache"));
    assert_indexed_file(root, "current_name", source);
    let expected = symbol(root, source);
    assert_eq!(expected["name"], "current_name");

    fs::remove_file(cache_path).unwrap();
    let warmed = watch_once(root, ".");
    assert_eq!(warmed["mode"], "unchanged");
    assert_eq!(warmed["syntax"]["updated"], 1);
    assert_eq!(watch_once(root, ".")["syntax"]["skipped"], 1);
    let [entry] = entries(root).try_into().unwrap();
    let corrupt = b"{truncated";
    fs::write(&entry, corrupt).unwrap();

    assert_eq!(symbol(root, source), expected);
    assert_eq!(fs::read(&entry).unwrap().as_slice(), corrupt);
    assert_eq!(watch_once(root, ".")["syntax"]["updated"], 1);
    assert_eq!(watch_once(root, ".")["syntax"]["skipped"], 1);
}

#[test]
fn once_replaces_a_previous_javascript_revision_for_unchanged_source() {
    // JavaScript cache revision from the initial syntax-cache release (89a8382).
    const PREVIOUS_REVISION: [u8; 32] = [
        24, 16, 1, 241, 18, 103, 41, 229, 63, 74, 39, 97, 180, 88, 88, 155, 82, 34, 189, 231, 164,
        246, 232, 197, 129, 126, 94, 241, 57, 239, 123, 248,
    ];
    let project = project();
    let root = project.path();
    let source = "src/widget.jsx";
    fs::write(
        root.join(source),
        "export function Widget() { return <div class=\"widget\" />; }\n",
    )
    .unwrap();
    watch_once(root, ".");
    let [entry] = entries(root).try_into().unwrap();
    let current = fs::read(&entry).unwrap();
    let mut previous: Value = serde_json::from_slice(&current).unwrap();
    assert_ne!(previous["revision"], json!(PREVIOUS_REVISION));
    previous["revision"] = json!(PREVIOUS_REVISION);
    previous["syntax"]["declarations"] = json!([]);
    let previous = serde_json::to_vec(&previous).unwrap();
    fs::write(&entry, &previous).unwrap();

    // The former JavaScript query omitted the declaration containing `class` JSX.
    assert_eq!(symbol(root, source)["name"], "Widget");
    assert_eq!(fs::read(&entry).unwrap(), previous);

    let refreshed = watch_once(root, ".");
    assert_eq!(refreshed["mode"], "unchanged");
    assert_eq!(
        refreshed["syntax"],
        json!({"updated":1,"removed":0,"skipped":0})
    );
    assert_eq!(fs::read(&entry).unwrap(), current);
}

#[cfg(unix)]
fn unprivileged_ig(root: &Path) -> Command {
    use std::os::unix::fs::{MetadataExt, PermissionsExt, chown};
    use std::os::unix::process::CommandExt;

    let mut command = ig(root);
    if fs::metadata(root).unwrap().uid() == 0 {
        // The test container runs as root. Exercise real permission errors in the child.
        let nobody = 65_534;
        fs::set_permissions(root, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(root.join("src"), fs::Permissions::from_mode(0o755)).unwrap();
        chown(root.join(".ig"), Some(nobody), Some(nobody)).unwrap();
        command.uid(nobody).gid(nobody);
    }
    command
}

#[cfg(unix)]
#[test]
fn once_skips_an_unreadable_source_and_caches_readable_files() {
    use std::os::unix::fs::PermissionsExt;

    let project = project();
    let root = project.path();
    let blocked = root.join("src/blocked.py");
    let readable = root.join("src/readable.py");
    fs::write(&blocked, "def blocked(): pass\n").unwrap();
    fs::write(&readable, "def readable(): pass\n").unwrap();
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).unwrap();
    fs::set_permissions(&readable, fs::Permissions::from_mode(0o644)).unwrap();

    let output = unprivileged_ig(root)
        .args(["watch", ".", "--once", "--syntax-cache", "--json"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr
            .lines()
            .any(|line| line.contains("warning: skipping syntax source")
                && line.contains("blocked.py")),
        "{stderr}"
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["syntax"],
        json!({"updated":1,"removed":0,"skipped":1})
    );
    assert_eq!(entries(root).len(), 1);
}

#[cfg(unix)]
#[test]
fn once_keeps_unreadable_entries_and_refreshes_other_edits_in_a_ready_index() {
    use std::os::unix::fs::PermissionsExt;

    let project = project();
    let root = project.path();
    let blocked = root.join("src/blocked.py");
    let readable = root.join("src/readable.py");
    fs::write(&blocked, "def before_block(): pass\n").unwrap();
    fs::write(&readable, "def before_edit(): pass\n").unwrap();
    for path in [&blocked, &readable] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
    }
    let initial = json_value(unprivileged_ig(root).args([
        "watch",
        ".",
        "--once",
        "--syntax-cache",
        "--json",
    ]));
    assert_eq!(initial["mode"], "rebuild");
    assert_eq!(initial["syntax"]["updated"], 2);
    let cached = entries(root);

    fs::write(&blocked, "def recovered_after_reading(): pass\n").unwrap();
    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).unwrap();
    fs::write(&readable, "def healthy_edit_visible(): pass\n").unwrap();
    let output = unprivileged_ig(root)
        .args(["watch", ".", "--once", "--syntax-cache", "--json"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert!(
        stderr
            .lines()
            .any(|line| line.contains("skipping index source") && line.contains("blocked.py")),
        "{stderr}"
    );
    let report: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report,
        json!({"mode":"overlay","updated":1,"removed":0,"syntax":{"updated":1,"removed":0,"skipped":1}})
    );
    assert_eq!(entries(root), cached);
    assert_indexed_file(root, "healthy_edit_visible", "src/readable.py");

    fs::set_permissions(&blocked, fs::Permissions::from_mode(0o644)).unwrap();
    let recovered = json_value(unprivileged_ig(root).args([
        "watch",
        ".",
        "--once",
        "--syntax-cache",
        "--json",
    ]));
    assert_eq!(recovered, report);
    assert_indexed_file(root, "recovered_after_reading", "src/blocked.py");
    assert_indexed_file(root, "healthy_edit_visible", "src/readable.py");
}

struct Watcher(Child);

impl Drop for Watcher {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn wait_for(log: &Path, mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(12);
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "watch log:\n{}",
            fs::read_to_string(log).unwrap()
        );
        std::thread::sleep(Duration::from_millis(40));
    }
}

fn start_watcher(mut command: Command, log: &Path) -> Watcher {
    let watch = Watcher(
        command
            .args(["watch", ".", "--syntax-cache"])
            .stdout(Stdio::null())
            .stderr(fs::File::create(log).unwrap())
            .spawn()
            .unwrap(),
    );
    wait_for(log, || {
        fs::read_to_string(log).unwrap().contains("Watching ")
    });
    watch
}

#[test]
fn nested_cache_is_reconciled_and_does_not_wake_the_watcher() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("repo");
    let nested = root.join("ig-cache");
    let outside = temp.path().join("outside-cache");
    fs::create_dir_all(&nested).unwrap();
    fs::write(root.join("pyproject.toml"), "[project]\nname = 'fixture'\n").unwrap();
    let source = root.join("app.py");
    fs::write(&source, "def project_source(): pass\n").unwrap();
    let artifact = nested.join("artifact.py");
    fs::write(&artifact, "def formerly_indexed_artifact(): pass\n").unwrap();

    let ig = |cache: &Path| {
        let mut cmd = command(&root, "ig-cache");
        cmd.env("IG_CACHE_DIR", cache)
            .env("IG_AUTO_GC", "0")
            .env_remove("IG_LOCAL_INDEX");
        cmd
    };
    let once_args = ["watch", ".", "--once", "--syntax-cache", "--json"];
    assert_eq!(
        json_value(ig(&outside).args(once_args))["syntax"]["updated"],
        2
    );
    // Reuse the same project index after relocating the XDG cache into the tree.
    for entry in fs::read_dir(&outside).unwrap() {
        let entry = entry.unwrap();
        fs::rename(entry.path(), nested.join(entry.file_name())).unwrap();
    }
    let relative_cache = Path::new("ig-cache");
    let reconciled = json_value(ig(relative_cache).args(once_args));
    assert_eq!(reconciled["removed"], 1);
    assert_eq!(
        reconciled["syntax"],
        json!({"updated":0,"removed":1,"skipped":1})
    );

    let log = temp.path().join("watch.log");
    let _watch = start_watcher(ig(relative_cache), &log);
    fs::write(&artifact, "def cache_artifact_updated(): pass\n").unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    let stderr = fs::read_to_string(&log).unwrap();
    assert!(!stderr.contains("Refreshed index ("), "{stderr}");

    let name = "healthy_edit_after_cache_activity";
    fs::write(&source, format!("def {name}(): pass\n")).unwrap();
    wait_for(&log, || {
        fs::read_to_string(&log)
            .unwrap()
            .contains("Refreshed syntax cache (1 updated, 0 removed)")
    });
    let args = ["search", "-F", "-l", "--json", "--stats"];
    let hits = json_lines(ig(relative_cache).args(args).args([name, "."]));
    assert_eq!(hits[0], json!({"file":"app.py"}));
    assert_eq!(hits[1]["_stats"]["used_index"], true);
    for (scope, live) in [(".", false), (".", true), ("ig-cache/artifact.py", true)] {
        let mut search = ig(relative_cache);
        search.args(args);
        if live {
            search.args(["--no-index", "--glob", "**/*.py"]);
        }
        let miss = search
            .args(["cache_artifact_updated", scope])
            .output()
            .unwrap();
        assert_eq!(miss.status.code(), Some(1), "{miss:?}");
        if live {
            assert!(miss.stdout.is_empty(), "{miss:?}");
        } else {
            let stats: Value = serde_json::from_slice(&miss.stdout).unwrap();
            assert_eq!(stats["_stats"]["used_index"], true);
        }
    }
}

#[test]
fn cache_root_equal_to_project_keeps_project_sources() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("pyproject.toml"), "[project]\nname = 'fixture'\n").unwrap();
    fs::write(root.join("app.py"), "def project_source(): pass\n").unwrap();
    let report = json_value(
        command(root, "state")
            .env("IG_CACHE_DIR", root)
            .env("IG_AUTO_GC", "0")
            .env_remove("IG_LOCAL_INDEX")
            .args(["watch", ".", "--once", "--syntax-cache", "--json"]),
    );
    assert_eq!(report["syntax"]["updated"], 1);
}

#[test]
fn foreground_watcher_publishes_lexical_edits_while_syntax_retry_waits() {
    let project = project();
    let root = project.path();
    let first = "src/first.py";
    let second = "src/second.py";
    fs::write(root.join(first), "def first(): pass\n").unwrap();
    fs::write(root.join(second), "def second(): pass\n").unwrap();
    let cache_path = root.join(".ig/syntax");
    fs::write(&cache_path, "blocks cache directory creation").unwrap();

    let log = root.join(".ig/watch.log");
    let watch = start_watcher(ig(root), &log);
    for (batch, (file, name)) in [
        (first, "changed_first"),
        (second, "changed_second"),
        (second, "latest_second"),
    ]
    .into_iter()
    .enumerate()
    {
        fs::write(root.join(file), format!("def {name}(): pass\n")).unwrap();
        wait_for(&log, || {
            fs::read_to_string(&log)
                .unwrap()
                .matches("Refreshed index (")
                .count()
                > batch
        });
        assert_indexed_file(root, name, file);
    }
    let stderr = fs::read_to_string(&log).unwrap();
    assert_eq!(
        stderr.matches("Syntax cache refresh failed").count(),
        1,
        "{stderr}"
    );

    // Only the cache changes here, so recovery cannot depend on another lexical event.
    fs::remove_file(cache_path).unwrap();
    wait_for(&log, || {
        fs::read_to_string(&log)
            .unwrap()
            .contains("Refreshed syntax cache (2 updated, 0 removed)")
    });
    drop(watch);
    assert_eq!(
        watch_once(root, ".")["syntax"],
        json!({"updated":0,"removed":0,"skipped":2})
    );
}

#[test]
fn foreground_syntax_retry_recreates_index_and_cache_after_gc() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("repo");
    let cache = temp.path().join("cache");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("pyproject.toml"), "[project]\nname = 'fixture'\n").unwrap();
    fs::write(root.join("app.py"), "def gc_retry_fixture(): pass\n").unwrap();
    let ig = || {
        let mut cmd = command(&root, ".");
        cmd.env("IG_CACHE_DIR", &cache)
            .env("XDG_CONFIG_HOME", temp.path().join("config"))
            .env("IG_AUTO_GC", "0")
            .env_remove("IG_LOCAL_INDEX");
        cmd
    };
    json_value(ig().args(["watch", ".", "--once", "--json"]));
    let index = fs::read_dir(cache.join("projects"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.is_dir())
        .unwrap();
    let syntax = index.join("syntax");
    fs::write(&syntax, "blocks cache directory creation").unwrap();

    let log = temp.path().join("watch.log");
    let _watch = start_watcher(ig(), &log);
    assert!(
        fs::read_to_string(&log)
            .unwrap()
            .contains("Syntax cache refresh failed")
    );
    wait_for(&log, || {
        let gc = ig().args(["gc", "--max-size", "1B"]).output().unwrap();
        assert!(gc.status.success(), "{gc:?}");
        !index.exists()
    });

    // The cache is outside the watched directory. Only the retry timer can recover it.
    wait_for(&log, || {
        fs::read_to_string(&log)
            .unwrap()
            .contains("Refreshed syntax cache (1 updated, 0 removed)")
    });
    assert_eq!(fs::read_dir(syntax).unwrap().count(), 1);
    let hits = json_lines(ig().args([
        "search",
        "-F",
        "-l",
        "--json",
        "--stats",
        "gc_retry_fixture",
        ".",
    ]));
    assert_eq!(hits[0], json!({"file":"app.py"}));
    assert_eq!(hits[1]["_stats"]["used_index"], true);
}

#[test]
fn foreground_watcher_refreshes_search_and_syntax_after_saves_and_restart() {
    let project = project();
    let root = project.path();
    fs::create_dir(root.join("src/pkg")).unwrap();
    let source = root.join("src/pkg/app.tsx");
    fs::write(
        &source,
        "function initial_name() { return <p>Initial</p>; }\n",
    )
    .unwrap();
    let log = root.join(".ig/watch.log");
    let watch = start_watcher(ig(root), &log);
    let [entry] = entries(root).try_into().unwrap();
    let previous = fs::read(&entry).unwrap();

    fs::write(
        &source,
        "function refreshed_name() { return <p>Refreshed</p>; }\n",
    )
    .unwrap();
    wait_for(&log, || {
        fs::read(&entry).is_ok_and(|bytes| bytes != previous)
    });
    assert_eq!(entries(root), [entry.clone()]);
    assert_indexed_file(root, "refreshed_name", "src/pkg/app.tsx");

    let new_sources = [
        (
            "scripts/helper.rs",
            "pub fn new_rust() -> u32 { 1 }\n",
            "pub fn updated_rust() -> u32 { 2 }\n",
            "updated_rust",
        ),
        (
            "scripts/helper.ts",
            "export function newTypeScript(): number { return 1; }\n",
            "export function updatedTypeScript(): number { return 2; }\n",
            "updatedTypeScript",
        ),
        (
            "scripts/helper.js",
            "export function newHelper() { return 1; }\n",
            "export function updatedHelper() { return 2; }\n",
            "updatedHelper",
        ),
        (
            "scripts/widget.jsx",
            "export function NewWidget() { return <b>New</b>; }\n",
            "export function UpdatedWidget() { return <b>Updated</b>; }\n",
            "UpdatedWidget",
        ),
        (
            "scripts/example.go",
            "package example\n\nfunc NewGo() int { return 1 }\n",
            "package example\n\nfunc UpdatedGo() int { return 2 }\n",
            "UpdatedGo",
        ),
        (
            "scripts/example.PHP",
            "<?php\nfunction newPhp(): int { return 1; }\n",
            "<?php\nfunction updatedPhp(): int { return 2; }\n",
            "updatedPhp",
        ),
    ];
    for (relative, initial, saved, name) in new_sources {
        let file = root.join(relative);
        fs::write(&file, initial).unwrap();
        wait_for(&log, || entries(root).len() == 2);
        let new_entry = entries(root)
            .into_iter()
            .find(|path| path != &entry)
            .unwrap();
        let previous = fs::read(&new_entry).unwrap();
        fs::write(&file, saved).unwrap();
        wait_for(&log, || {
            fs::read(&new_entry).is_ok_and(|bytes| bytes != previous)
        });
        assert_eq!(symbol(root, relative)["name"], name);
        assert_indexed_file(root, name, relative);
        fs::remove_file(file).unwrap();
        wait_for(&log, || !new_entry.exists());
    }

    let previous = fs::read(&entry).unwrap();
    let replacement = root.join("src/pkg/.app.tsx.tmp");
    fs::write(
        &replacement,
        "function replaced_name() { return <p>Replaced</p>; }\n",
    )
    .unwrap();
    fs::rename(replacement, &source).unwrap();
    wait_for(&log, || {
        fs::read(&entry).is_ok_and(|bytes| bytes != previous)
    });
    assert_eq!(symbol(root, "src/pkg/app.tsx")["name"], "replaced_name");
    assert_indexed_file(root, "replaced_name", "src/pkg/app.tsx");

    fs::rename(root.join("src/pkg"), root.join("src/moved")).unwrap();
    wait_for(&log, || {
        let current = entries(root);
        current.len() == 1 && current[0] != entry
    });
    drop(watch);

    let moved = "src/moved/app.tsx";
    let [entry] = entries(root).try_into().unwrap();
    let before_offline_edit = fs::read(&entry).unwrap();
    fs::write(
        root.join(moved),
        "function saved_offline_name() { return <p>Offline</p>; }\n",
    )
    .unwrap();
    let _watch = start_watcher(ig(root), &log);
    assert_ne!(fs::read(entry).unwrap(), before_offline_edit);
    assert_indexed_file(root, "saved_offline_name", moved);

    fs::remove_file(root.join(moved)).unwrap();
    wait_for(&log, || entries(root).is_empty());
}
