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
    ];
    let file_count = fixtures.len();
    for (path, source, _, _) in fixtures {
        fs::write(root.join(path), source).unwrap();
    }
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
    assert_eq!(revisions.len(), 6); // JS and JSX share a parser revision.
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

fn start_watcher(root: &Path, log: &Path) -> Watcher {
    let watch = Watcher(
        ig(root)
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
    let watch = start_watcher(root, &log);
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
    let _watch = start_watcher(root, &log);
    assert_ne!(fs::read(entry).unwrap(), before_offline_edit);
    assert_indexed_file(root, "saved_offline_name", moved);

    fs::remove_file(root.join(moved)).unwrap();
    wait_for(&log, || entries(root).is_empty());
}
