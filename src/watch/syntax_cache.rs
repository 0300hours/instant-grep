use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use ahash::AHashSet;
use anyhow::{Context, Result};
use serde::Serialize;

use crate::index::publication::IndexOptions;
use crate::index::refresh::Selection;
use crate::syntax::{self, Grammar, cache::Cache};
use crate::walk::walk_index_files;

#[derive(Default, Serialize)]
pub(crate) struct SyntaxRefreshReport {
    pub updated: usize,
    pub removed: usize,
    pub skipped: usize,
}

pub(super) fn refresh(
    root: &Path,
    index_dir: &Path,
    options: IndexOptions,
    selection: Selection<'_>,
) -> Result<SyntaxRefreshReport> {
    let cache = Cache::open(index_dir);
    let files = walk_index_files(
        root,
        index_dir,
        options.use_default_excludes,
        options.max_file_size,
        selection.walk(root),
    )?;
    // Only existing entries can be evicted. Listing them before publication
    // avoids reopening the entries we just wrote during the initial warm-up.
    // An absent event path might be a removed directory with cached descendants.
    let evictable: Vec<PathBuf> = match selection {
        Selection::Paths(paths)
            if paths
                .iter()
                .all(|path| path.symlink_metadata().is_ok_and(|meta| meta.is_file())) =>
        {
            paths
                .iter()
                .map(|path| path.strip_prefix(root).map(Path::to_path_buf))
                .collect::<Result<_, _>>()?
        }
        _ => cache.paths().context("list cached syntax paths")?,
    };
    let mut live = AHashSet::new();
    let mut report = SyntaxRefreshReport::default();
    for file in &files {
        let Some(grammar) = Grammar::for_path(file) else {
            continue;
        };
        let relative = file.strip_prefix(root)?;
        let source = match syntax::read_source(file, options.max_file_size) {
            Err(error) if error.kind() == ErrorKind::PermissionDenied => {
                eprintln!(
                    "warning: skipping syntax source {}: {error}",
                    file.display()
                );
                // Readers validate the bytes before using any previous entry.
                live.insert(relative);
                None
            }
            result => result.with_context(|| format!("read syntax source {}", file.display()))?,
        };
        let Some(source) = source else {
            report.skipped += 1;
            continue;
        };
        if cache.load(relative, &source).is_some() {
            report.skipped += 1;
        } else {
            let Some(syntax) = syntax::extract(grammar, &source) else {
                report.skipped += 1;
                continue;
            };
            cache
                .store(relative, &source, &syntax)
                .with_context(|| format!("cache syntax for {}", file.display()))?;
            report.updated += 1;
        }
        live.insert(relative);
    }
    for relative in evictable {
        if !live.contains(relative.as_path())
            && selection.contains(&root.join(&relative))
            && cache
                .remove(&relative)
                .with_context(|| format!("remove cached syntax for {}", relative.display()))?
        {
            report.removed += 1;
        }
    }
    Ok(report)
}
