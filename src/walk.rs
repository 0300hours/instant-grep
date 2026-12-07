use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use ahash::AHashSet;
use anyhow::Result;
use ignore::WalkBuilder;

/// Directories excluded by default (in addition to .gitignore).
pub const DEFAULT_EXCLUDES: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    ".next",
    ".nuxt",
    "__pycache__",
    ".venv",
    "venv",
    "vendor",
    ".git",
    ".hg",
    ".svn",
    ".ig",
    "coverage",
    ".cache",
    ".turbo",
    ".output",
    ".vercel",
    "tmp",
    ".temp",
    ".gradle",
    ".idea",
    ".vscode",
    ".terraform",
    ".pants.d",
    "bazel-out",
    ".mypy_cache",
    ".ruff_cache",
    ".pytest_cache",
    ".tox",
    ".eggs",
    "__pypackages__",
    ".hypothesis",
    ".ipynb_checkpoints",
    "htmlcov",
    "bower_components",
    ".dart_tool",
    ".pub-cache",
    ".cargo",
    "Pods",
];

/// Default max file size: 1 MB.
pub const DEFAULT_MAX_FILE_SIZE: u64 = 1_048_576;

/// Walk a directory tree, respecting .gitignore and default exclusions.
/// Returns a sorted list of file paths.
pub fn walk_files(
    root: &Path,
    use_default_excludes: bool,
    max_file_size: u64,
    type_filter: Option<&str>,
    glob_filter: Option<&str>,
) -> Result<Vec<PathBuf>> {
    let mut builder = project_walker(root);

    // Add type filter if specified
    if let Some(file_type) = type_filter {
        let mut types_builder = ignore::types::TypesBuilder::new();
        types_builder.add_defaults();
        // Map short aliases to the names the ignore crate recognizes
        let canonical = match file_type {
            "rs" => "rust",
            "ts" => "ts",
            "js" => "js",
            "py" => "python",
            "rb" => "ruby",
            "yml" => "yaml",
            "md" => "markdown",
            "sh" => "sh",
            other => other,
        };
        types_builder.select(canonical);
        if let Ok(types) = types_builder.build() {
            builder.types(types);
        }
    }

    // Add glob filter if specified
    if let Some(glob) = glob_filter {
        let mut overrides = ignore::overrides::OverrideBuilder::new(root);
        let _ = overrides.add(glob);
        if let Ok(ov) = overrides.build() {
            builder.overrides(ov);
        }
    }

    collect_files(builder, use_default_excludes, max_file_size, None)
}

pub(crate) enum IndexWalk {
    Directory(PathBuf),
    Paths(AHashSet<PathBuf>),
}

/// Start at the project root so scoped walks inherit the same ignore rules.
/// Prune sibling directories before the walker descends into them.
pub(crate) fn walk_index_files(
    root: &Path,
    index_dir: &Path,
    use_default_excludes: bool,
    max_file_size: u64,
    selection: IndexWalk,
) -> Result<Vec<PathBuf>> {
    collect_files(
        project_walker(root),
        use_default_excludes,
        max_file_size,
        Some((index_dir.to_path_buf(), selection)),
    )
}

pub(crate) fn excluded_directory(name: &OsStr, use_default_excludes: bool) -> bool {
    name == ".ig"
        || (use_default_excludes && name.to_str().is_some_and(|s| DEFAULT_EXCLUDES.contains(&s)))
}

fn project_walker(root: &Path) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(false)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true);
    builder
}

fn collect_files(
    mut builder: WalkBuilder,
    use_default_excludes: bool,
    max_file_size: u64,
    selection: Option<(PathBuf, IndexWalk)>,
) -> Result<Vec<PathBuf>> {
    let report_io_errors = selection.is_some();
    builder.filter_entry(move |entry| {
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
            && let Some(name) = entry.path().file_name()
            && excluded_directory(name, use_default_excludes)
        {
            return false;
        }
        selection.as_ref().is_none_or(|(index_dir, selection)| {
            !entry.path().starts_with(index_dir)
                && match selection {
                    IndexWalk::Directory(dir) => {
                        entry.path().starts_with(dir) || dir.starts_with(entry.path())
                    }
                    IndexWalk::Paths(paths) => paths.contains(entry.path()),
                }
        })
    });

    let mut paths = Vec::new();

    for entry in builder.build() {
        let entry = match entry {
            Ok(e) => e,
            Err(e)
                if report_io_errors
                    && e.io_error()
                        .is_some_and(|e| e.kind() != ErrorKind::NotFound) =>
            {
                return Err(e.into());
            }
            Err(_) => continue, // skip permission denied, broken symlinks, etc.
        };
        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        // Skip files larger than max_file_size
        if max_file_size > 0
            && let Ok(meta) = entry.metadata()
            && meta.len() > max_file_size
        {
            continue;
        }
        paths.push(entry.into_path());
    }

    paths.sort();
    Ok(paths)
}
