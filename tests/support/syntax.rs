#![allow(dead_code)] // Each integration-test crate uses only some of these helpers.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;
use tempfile::TempDir;

pub fn package_project() -> TempDir {
    let project = tempfile::tempdir().unwrap();
    fs::write(project.path().join("package.json"), "{}").unwrap();
    project
}

pub fn command(root: &Path, state_dir: &str) -> Command {
    let state = root.join(state_dir);
    let mut command = Command::new(env!("CARGO_BIN_EXE_ig"));
    command
        .current_dir(root)
        .env("IG_CACHE_DIR", state.join("cache"))
        .env("IG_TELEMETRY_DISABLED", "1")
        .env("XDG_CONFIG_HOME", state.join("config"));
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

pub fn json_value(command: &mut Command) -> Value {
    serde_json::from_slice(&success(command).stdout).unwrap()
}

pub fn json_lines(command: &mut Command) -> Vec<Value> {
    String::from_utf8(success(command).stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

pub fn ig_syntax(root: &Path, args: &[&str]) -> Vec<Value> {
    json_lines(command(root, "").args(args).args(["--syntax", "--json"]))
}

pub fn ig_syntax_with_local_state(root: &Path, args: &[&str]) -> Vec<Value> {
    json_lines(command(root, ".ig").args(args).args(["--syntax", "--json"]))
}

pub fn names_and_kinds(symbols: &[Value]) -> Vec<(&str, &str)> {
    symbols
        .iter()
        .map(|symbol| {
            (
                symbol["name"].as_str().unwrap(),
                symbol["kind"].as_str().unwrap(),
            )
        })
        .collect()
}

pub fn header_line(headers: &[Value], line: usize) -> Option<&str> {
    headers
        .iter()
        .find(|row| row["line"] == line)
        .and_then(|row| row["text"].as_str())
}

pub fn numbered_lines(rows: &[Value]) -> Vec<(u64, &str)> {
    rows.iter()
        .map(|row| (row["line"].as_u64().unwrap(), row["text"].as_str().unwrap()))
        .collect()
}
