use std::path::{Path, PathBuf};
use std::time::Instant;

use ahash::AHashSet;
use anyhow::{Context, Result};
use rayon::prelude::*;
use regex::bytes::RegexBuilder;

use crate::index::reader::{IndexReader, ResolveStats};
use crate::query::extract::regex_to_query_costed;
use crate::search::fallback;
use crate::search::matcher::{self, FileMatches, SearchConfig};
use crate::search::scope::SearchPaths;
use crate::walk::FileFilters;

pub struct SearchStats {
    pub total_files: usize,
    pub candidate_files: usize,
    pub search_duration: std::time::Duration,
    pub used_index: bool,
    pub resolve_stats: Option<ResolveStats>,
}

/// Search using the trigram index.
/// Falls back to brute-force if the pattern cannot be optimized.
#[allow(clippy::too_many_arguments)]
pub fn search_indexed(
    root: &Path,
    reader: &IndexReader,
    pattern: &str,
    case_insensitive: bool,
    config: &SearchConfig,
    type_filter: Option<&str>,
    glob_filter: Option<&str>,
    search_paths: &SearchPaths,
    max_file_size: u64,
    use_default_excludes: bool,
) -> Result<(Vec<FileMatches>, SearchStats)> {
    let start = Instant::now();
    let total_files = reader.total_file_count() as usize;
    let regex = RegexBuilder::new(pattern)
        .case_insensitive(case_insensitive)
        .unicode(false)
        .build()
        .context("invalid regex")?;
    let filters = FileFilters::new(root, type_filter, glob_filter)?;
    let candidate_files = || {
        fallback::candidate_files(
            root,
            search_paths,
            &filters,
            max_file_size,
            use_default_excludes,
        )
    };
    let search_live = |selected: Option<&[PathBuf]>, resolve_stats| {
        let walked;
        let files = if let Some(files) = selected {
            files
        } else {
            walked = candidate_files()?;
            &walked
        };
        let results = fallback::search_candidates(root, &regex, config, files);
        let stats = SearchStats {
            total_files: files.len(),
            candidate_files: files.len(),
            search_duration: start.elapsed(),
            used_index: false,
            resolve_stats,
        };
        Ok((results, stats))
    };

    if !reader.covers_search(root, max_file_size, use_default_excludes)
        || !search_paths.files.is_empty()
    {
        return search_live(None, None);
    }

    // A positive glob can ask the walker for files the index's ignore rules
    // omitted. Keep the index only if it covers the live selection.
    let glob_files = glob_filter
        .is_some_and(|glob| !glob.starts_with('!'))
        .then(candidate_files)
        .transpose()?;
    let glob_paths = glob_files.as_ref().map(|files| {
        files
            .iter()
            .filter_map(|file| file.strip_prefix(root).ok())
            .collect::<AHashSet<_>>()
    });
    if let Some(paths) = &glob_paths {
        let mut missing = paths.clone();
        for path in reader.live_paths() {
            missing.remove(path);
            if missing.is_empty() {
                break;
            }
        }
        if !missing.is_empty() {
            return search_live(glob_files.as_deref(), None);
        }
    }

    let query = regex_to_query_costed(
        pattern,
        case_insensitive,
        reader.df_table.as_ref(),
        |query| reader.estimate_query_cost(query),
    )?;

    if query.is_all() {
        return search_live(glob_files.as_deref(), None);
    }

    let (candidates, resolve_stats) = reader.resolve_with_stats(&query);

    // Escape hatch: if index can't filter enough (>85% of files are candidates),
    // fall back to brute-force. Raised from 60% because lazy line_starts makes
    // the indexed path efficient even with many candidates (false positives bail at
    // regex.find() without any line_starts work).
    if total_files > 0 && candidates.len() * 100 / total_files > 85 {
        return search_live(glob_files.as_deref(), Some(resolve_stats));
    }

    // Collect candidate paths, applying type/glob/path filters
    let candidate_paths: Vec<(u32, String)> = candidates
        .iter()
        .filter_map(|doc_id| {
            let rel_path = reader.file_path(*doc_id).to_string();
            let relative = Path::new(&rel_path);
            if !glob_paths.as_ref().map_or_else(
                || search_paths.includes_walk_path(relative) && filters.matches(relative),
                |paths| paths.contains(relative),
            ) {
                return None;
            }

            // Apply max file size filter
            if max_file_size > 0 {
                let full_path = root.join(&rel_path);
                if let Ok(metadata) = std::fs::metadata(&full_path)
                    && metadata.len() > max_file_size
                {
                    return None;
                }
            }

            Some((*doc_id, rel_path))
        })
        .collect();

    let filtered_count = candidate_paths.len();

    // Parallel candidate verification with rayon.
    // `map_init` clones the regex *once per worker thread* (instead of once
    // per candidate file), avoiding the regex internal-pool mutex contention
    // (regex#934) without paying the clone cost N times.
    let mut results: Vec<FileMatches> = candidate_paths
        .par_iter()
        .map_init(
            || regex.clone(),
            |local_re, (_doc_id, rel_path)| {
                matcher::match_file(root, rel_path, local_re, config)
                    .ok()
                    .flatten()
            },
        )
        .filter_map(|opt| opt)
        .collect();

    // Sort by path for deterministic output
    results.sort_by(|a, b| a.path.cmp(&b.path));

    let stats = SearchStats {
        total_files,
        candidate_files: filtered_count,
        search_duration: start.elapsed(),
        used_index: true,
        resolve_stats: Some(resolve_stats),
    };

    Ok((results, stats))
}
