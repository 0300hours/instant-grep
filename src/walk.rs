use std::ffi::OsStr;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use ahash::AHashSet;
use anyhow::Result;
use ignore::WalkBuilder;

mod filters;
pub(crate) use filters::FileFilters;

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
    let filters = FileFilters::new(root, type_filter, glob_filter)?;
    walk_filtered_files(root, use_default_excludes, max_file_size, &filters)
}

pub(crate) fn walk_filtered_files(
    root: &Path,
    use_default_excludes: bool,
    max_file_size: u64,
    filters: &FileFilters,
) -> Result<Vec<PathBuf>> {
    let mut builder = project_walker(root);
    if let Some(glob) = filters.glob() {
        builder.overrides(glob.clone());
    }

    let mut paths = collect_files(
        builder,
        use_default_excludes,
        max_file_size,
        filters.cache_paths(root),
        None,
    )?;
    // Overrides can bypass the walker's type matcher, so apply types independently.
    filters.retain_types(&mut paths);
    Ok(paths)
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
        project_cache_exclusions(root, Some(index_dir))
            .into_iter()
            .map(|path| root.join(path))
            .collect(),
        Some(selection),
    )
}

/// Internal cache paths relative to the project root.
pub(crate) fn project_cache_exclusions(root: &Path, index_dir: Option<&Path>) -> Vec<PathBuf> {
    let (Ok(root), Ok(cache_root)) = (
        root.canonicalize(),
        crate::cache::cache_root().canonicalize(),
    ) else {
        return Vec::new();
    };
    if let Ok(nested) = cache_root.strip_prefix(&root)
        && !nested.as_os_str().is_empty()
    {
        return vec![nested.to_path_buf()];
    }
    if !root.starts_with(&cache_root) {
        return Vec::new();
    }

    // Never exclude the project itself if it doubles as the cache root. The
    // index and its sibling lock can still be excluded when in scope.
    let resolved;
    let index_dir = match index_dir {
        Some(index_dir) => index_dir,
        None => {
            resolved = crate::util::ig_dir(&root);
            &resolved
        }
    };
    let Some(parent) = index_dir.parent().and_then(|dir| dir.canonicalize().ok()) else {
        return Vec::new();
    };
    let Ok(parent) = parent.strip_prefix(&root) else {
        return Vec::new();
    };
    std::iter::once(index_dir.to_path_buf())
        .chain(crate::cache::eviction_lock_path(index_dir))
        .filter_map(|path| path.file_name().map(|name| parent.join(name)))
        .collect()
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
    cache_paths: Vec<PathBuf>,
    selection: Option<IndexWalk>,
) -> Result<Vec<PathBuf>> {
    let report_io_errors = selection.is_some();
    builder.filter_entry(move |entry| {
        if cache_paths
            .iter()
            .any(|path| entry.path().starts_with(path))
        {
            return false;
        }
        if entry.file_type().map(|t| t.is_dir()).unwrap_or(false)
            && let Some(name) = entry.path().file_name()
            && excluded_directory(name, use_default_excludes)
        {
            return false;
        }
        selection.as_ref().is_none_or(|selection| match selection {
            IndexWalk::Directory(dir) => {
                entry.path().starts_with(dir) || dir.starts_with(entry.path())
            }
            IndexWalk::Paths(paths) => paths.contains(entry.path()),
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
