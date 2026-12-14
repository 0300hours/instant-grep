use std::io::Read;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use rayon::prelude::*;
use regex::bytes::{Regex, RegexBuilder};

use crate::search::matcher::{self, FileMatches, SearchConfig};
use crate::search::scope::SearchPaths;
use crate::util::{BINARY_CHECK_LEN, is_binary};
use crate::walk::{FileFilters, walk_filtered_files};

/// Quick binary check: read only the first 8KB to look for null bytes.
fn is_binary_file(path: &Path) -> bool {
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    let mut buf = [0u8; BINARY_CHECK_LEN];
    let Ok(n) = (&file).read(&mut buf) else {
        return false;
    };
    is_binary(&buf[..n])
}

/// Brute-force search: scan all files with regex (no index).
/// Uses rayon for parallel file verification.
#[allow(clippy::too_many_arguments)]
pub fn search_brute_force(
    root: &Path,
    pattern: &str,
    case_insensitive: bool,
    config: &SearchConfig,
    type_filter: Option<&str>,
    glob_filter: Option<&str>,
    search_paths: &SearchPaths,
    max_file_size: u64,
    use_default_excludes: bool,
) -> Result<Vec<FileMatches>> {
    let regex = RegexBuilder::new(pattern)
        .case_insensitive(case_insensitive)
        .unicode(false)
        .build()
        .context("invalid regex")?;
    let filters = FileFilters::new(root, type_filter, glob_filter)?;
    let files = candidate_files(
        root,
        search_paths,
        &filters,
        max_file_size,
        use_default_excludes,
    )?;
    Ok(search_candidates(root, &regex, config, &files))
}

pub(super) fn candidate_files(
    root: &Path,
    search_paths: &SearchPaths,
    filters: &FileFilters,
    max_file_size: u64,
    use_default_excludes: bool,
) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    if search_paths.needs_walk() {
        paths = walk_filtered_files(root, use_default_excludes, max_file_size, filters)
            .context("walking files")?;
        paths.retain(|path| {
            path.strip_prefix(root)
                .is_ok_and(|relative| search_paths.includes_walk_path(relative))
        });
    }

    // Explicit files are searched even when the project walk would ignore them.
    if !search_paths.files.is_empty() {
        paths.extend(search_paths.files.iter().filter_map(|relative| {
            if !filters.matches(relative) {
                return None;
            }
            let path = root.join(relative);
            let metadata = path.metadata().ok()?;
            (metadata.is_file() && (max_file_size == 0 || metadata.len() <= max_file_size))
                .then_some(path)
        }));
        paths.sort_unstable();
        paths.dedup();
    }
    Ok(paths)
}

pub(super) fn search_candidates(
    root: &Path,
    regex: &Regex,
    config: &SearchConfig,
    paths: &[PathBuf],
) -> Vec<FileMatches> {
    let search_file = |path: &PathBuf| {
        let relative = path.strip_prefix(root).ok()?.to_string_lossy();
        if is_binary_file(path) {
            return None;
        }
        matcher::match_file(root, &relative, regex, config)
            .ok()
            .flatten()
    };

    if let [file] = paths {
        return search_file(file).into_iter().collect();
    }

    let mut results: Vec<_> = paths.par_iter().filter_map(search_file).collect();
    results.sort_by(|a, b| a.path.cmp(&b.path));
    results
}
