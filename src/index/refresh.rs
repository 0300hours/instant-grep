use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::{Component, Path, PathBuf};

use ahash::{AHashMap, AHashSet};
use anyhow::{Context, Result, ensure};
use serde::Serialize;

use super::lock::{CacheLease, IndexLock};
use super::metadata::{IndexMetadata, IndexedFile};
use super::overlay::{self, ChangedFileEntry};
use super::publication::{IndexOptions, Publication};
use super::reader::IndexReader;
use super::writer::{full_rebuild, index_ngrams, mtime_nanos};
use crate::util::{ig_dir, is_binary};
use crate::walk::{IndexWalk, walk_index_files};

const OVERLAY_THRESHOLD: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum RefreshMode {
    Overlay,
    Rebuild,
    Unchanged,
}

#[derive(Debug, Serialize)]
pub(crate) struct RefreshReport {
    pub mode: RefreshMode,
    pub updated: usize,
    pub removed: usize,
}

#[derive(Clone, Copy)]
pub(crate) enum Selection<'a> {
    Paths(&'a AHashSet<PathBuf>),
    Directory(&'a Path, &'a AHashSet<PathBuf>),
}

impl Selection<'_> {
    pub(crate) fn walk(&self, root: &Path) -> IndexWalk {
        match self {
            Self::Paths(paths) => IndexWalk::Paths(
                paths
                    .iter()
                    .flat_map(|path| {
                        path.ancestors()
                            .take_while(|parent| parent.starts_with(root))
                    })
                    .map(Path::to_path_buf)
                    .collect(),
            ),
            Self::Directory(dir, _) => IndexWalk::Directory(dir.to_path_buf()),
        }
    }

    pub(crate) fn contains(&self, path: &Path) -> bool {
        match self {
            Self::Paths(paths) => path.ancestors().any(|ancestor| paths.contains(ancestor)),
            Self::Directory(dir, _) => path.starts_with(dir),
        }
    }

    fn reported(&self, path: &Path) -> bool {
        match self {
            Self::Paths(paths) | Self::Directory(_, paths) => paths.contains(path),
        }
    }
}

pub(crate) fn refresh_paths(
    root: &Path,
    options: IndexOptions,
    paths: &[PathBuf],
) -> Result<RefreshReport> {
    let root = root.canonicalize().context("canonicalize project root")?;
    let paths: AHashSet<_> = paths
        .iter()
        .map(|path| normalize(&root, path))
        .collect::<Result<_>>()?;
    for path in &paths {
        ensure!(
            !fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir()),
            "{} is a directory. Run `ig index` to refresh a directory.",
            path.display()
        );
    }
    let selection = if paths.iter().any(|path| is_ignore_file(path)) {
        Selection::Directory(&root, &paths)
    } else {
        Selection::Paths(&paths)
    };
    refresh_selection(&root, options, selection)
}

/// Watch events arrive as absolute paths below the canonical watch directory.
pub(crate) fn watch_selection<'a>(
    dir: &'a Path,
    paths: &'a AHashSet<PathBuf>,
    reconcile: bool,
) -> Selection<'a> {
    if reconcile
        || paths
            .iter()
            .any(|path| is_ignore_file(path) || path.is_dir())
    {
        Selection::Directory(dir, paths)
    } else {
        Selection::Paths(paths)
    }
}

pub(crate) fn refresh_selection(
    root: &Path,
    options: IndexOptions,
    selection: Selection<'_>,
) -> Result<RefreshReport> {
    refresh_selection_with_lease(root, options, selection).map(|(report, _lease)| report)
}

pub(crate) fn refresh_selection_with_lease(
    root: &Path,
    options: IndexOptions,
    selection: Selection<'_>,
) -> Result<(RefreshReport, CacheLease)> {
    let index_dir = ig_dir(root);
    let lock = IndexLock::acquire(&index_dir)?;
    let (_, report) = under_lock(root, &index_dir, options, selection, false)?;
    if report.mode == RefreshMode::Unchanged {
        crate::cache::touch(&index_dir);
    } else {
        let _ = crate::cache::write_meta(&index_dir, root);
    }
    Ok((report, lock.into_cache_lease()))
}

fn normalize(root: &Path, path: &Path) -> Result<PathBuf> {
    let relative = if path.is_absolute() {
        // Keep the suffix lexical so removed files work with aliases of the
        // root, such as /var and /private/var on macOS.
        path.strip_prefix(root)
            .ok()
            .or_else(|| {
                path.ancestors()
                    .skip(1)
                    .find(|ancestor| ancestor.canonicalize().ok().as_deref() == Some(root))
                    .and_then(|ancestor| path.strip_prefix(ancestor).ok())
            })
            .with_context(|| format!("changed path is outside project root: {}", path.display()))?
    } else {
        path
    };
    let clean: PathBuf = relative
        .components()
        .filter(|c| *c != Component::CurDir)
        .collect();
    ensure!(
        !clean.as_os_str().is_empty()
            && clean
                .components()
                .all(|c| matches!(c, Component::Normal(_)))
            && !path.components().any(|c| c == Component::ParentDir),
        "invalid changed path: {}",
        path.display()
    );
    Ok(root.join(clean))
}

pub(crate) fn is_ignore_file(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name == ".gitignore" || name == ".ignore")
}

pub(super) fn under_lock(
    root: &Path,
    index_dir: &Path,
    options: IndexOptions,
    selection: Selection<'_>,
    manual: bool,
) -> Result<(IndexMetadata, RefreshReport)> {
    let index = IndexReader::open(index_dir).ok().filter(|index| {
        index.metadata.root == root.to_string_lossy()
            && Publication::read_ready(index_dir)
                .ok()
                .flatten()
                .is_some_and(|state| state.options == options)
    });
    let Some(index) = index else {
        return rebuild(root, index_dir, options, manual, None);
    };
    let live = live_files(&index);
    let Some(mut patch) = collect_changes(root, index_dir, options, selection, &index, &live)?
    else {
        return rebuild(root, index_dir, options, manual, Some(&live));
    };
    if patch.updated.is_empty() && patch.removed.is_empty() {
        if manual {
            eprintln!("Index is up to date");
        }
        return Ok((
            index.metadata,
            RefreshReport {
                mode: RefreshMode::Unchanged,
                updated: 0,
                removed: 0,
            },
        ));
    }

    let report = RefreshReport {
        mode: RefreshMode::Overlay,
        updated: patch.updated.len(),
        removed: patch.removed.len(),
    };
    if let Some(ref previous) = index.overlay
        && let Err(error) = patch.retain_overlay(&index.metadata, previous)
    {
        eprintln!("Rebuilding invalid overlay: {error:#}");
        return rebuild(root, index_dir, options, manual, Some(&live));
    }
    if patch.exceeds_budget() {
        return rebuild(root, index_dir, options, manual, Some(&live));
    }

    if manual {
        eprintln!(
            "Detected {} changed files, building overlay...",
            report.updated + report.removed
        );
    }
    let publication = Publication::begin(index_dir, options)?;
    overlay::build_overlay(index_dir, &index.metadata, &patch.updated, &patch.removed)?;
    invalidate_summaries(index_dir)?;
    publication.finish(index_dir)?;
    Ok((index.metadata, report))
}

fn live_files(index: &IndexReader) -> AHashMap<&str, &IndexedFile> {
    let mut files: AHashMap<_, _> = index
        .metadata
        .files
        .iter()
        .enumerate()
        .filter(|(id, _)| {
            index
                .overlay
                .as_ref()
                .is_none_or(|overlay| !overlay.is_tombstoned(*id as u32))
        })
        .map(|(_, file)| (file.path.as_str(), file))
        .collect();
    if let Some(ref overlay) = index.overlay {
        files.extend(
            overlay
                .metadata
                .added_files
                .iter()
                .map(|file| (file.path.as_str(), file)),
        );
    }
    files
}

#[derive(Default)]
struct Patch {
    updated: Vec<ChangedFileEntry>,
    removed: Vec<String>,
}

impl Patch {
    fn retain_overlay(
        &mut self,
        base: &IndexMetadata,
        previous: &overlay::OverlayReader,
    ) -> Result<()> {
        let changed: AHashSet<&str> = self
            .updated
            .iter()
            .map(|(path, ..)| path.as_str())
            .chain(self.removed.iter().map(String::as_str))
            .collect();
        let retained = previous.retain_files(&changed)?;
        let prior_removals = previous
            .metadata
            .tombstone_doc_ids
            .iter()
            .map(|&id| base.files[id as usize].path.as_str())
            .filter(|path| !changed.contains(path))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        self.updated.extend(retained);
        self.removed.extend(prior_removals);
        Ok(())
    }

    fn exceeds_budget(&self) -> bool {
        // A base tombstone for a replaced file is part of the same change.
        let paths: AHashSet<_> = self
            .updated
            .iter()
            .map(|(path, ..)| path.as_str())
            .chain(self.removed.iter().map(String::as_str))
            .collect();
        let ngrams = self
            .updated
            .iter()
            .map(|(_, _, _, ngrams)| ngrams.capacity())
            .sum::<usize>();
        paths.len() > OVERLAY_THRESHOLD
            || ngrams.saturating_mul(std::mem::size_of::<super::ngram::NgramMaskEntry>())
                > crate::config::index_memory_budget_bytes()
    }
}

fn collect_changes(
    root: &Path,
    index_dir: &Path,
    options: IndexOptions,
    selection: Selection<'_>,
    index: &IndexReader,
    live: &AHashMap<&str, &IndexedFile>,
) -> Result<Option<Patch>> {
    let candidates = walk_index_files(
        root,
        index_dir,
        options.use_default_excludes,
        options.max_file_size,
        selection.walk(root),
    )?;
    let mut seen = AHashSet::new();
    let mut patch = Patch::default();
    for path in &candidates {
        let relative = path.strip_prefix(root)?.to_string_lossy();
        let previous = live.get(relative.as_ref()).copied();
        match inspect_source(
            path,
            options.max_file_size,
            selection.reported(path),
            previous,
        ) {
            Ok(FileRefresh::Unchanged) => {}
            Ok(FileRefresh::Excluded) => continue,
            Ok(FileRefresh::Rebuild) => return Ok(None),
            Ok(FileRefresh::Changed { size, mtime, bytes }) => {
                patch.updated.push((
                    relative.to_string(),
                    size,
                    mtime,
                    index_ngrams(&bytes, index.df_table.as_ref()),
                ));
                if patch.exceeds_budget() {
                    return Ok(None);
                }
            }
            Err(error)
                if error
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|io| io.kind() == ErrorKind::PermissionDenied) =>
            {
                // Keep any previous postings so a temporarily unreadable path
                // stays eligible for another refresh once access is restored.
                eprintln!(
                    "warning: skipping index source {}: {error:#}",
                    path.display()
                );
            }
            Err(error) => return Err(error),
        }
        seen.insert(relative);
    }

    for &path in live.keys() {
        if !seen.contains(path) && selection.contains(&root.join(path)) {
            patch.removed.push(path.to_owned());
        }
    }
    Ok((!patch.exceeds_budget()).then_some(patch))
}

enum FileRefresh {
    Unchanged,
    Excluded,
    Rebuild,
    Changed {
        size: u64,
        mtime: u64,
        bytes: Vec<u8>,
    },
}

fn inspect_source(
    path: &Path,
    max_file_size: u64,
    reported: bool,
    previous: Option<&IndexedFile>,
) -> Result<FileRefresh> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(FileRefresh::Excluded),
        Err(error) => return Err(error).with_context(|| format!("stat {}", path.display())),
    };
    let mtime = mtime_nanos(metadata.modified()?).unwrap_or(0);
    let size = metadata.len();
    if !metadata.is_file() || (max_file_size != 0 && size > max_file_size) {
        return Ok(FileRefresh::Excluded);
    }
    if !reported && previous.is_some_and(|file| file.mtime == mtime && file.size == size) {
        return Ok(FileRefresh::Unchanged);
    }

    // Read a prefix first so large excluded binaries do not cause compaction.
    let mut file = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut bytes = Vec::new();
    (&mut file)
        .take(crate::util::BINARY_CHECK_LEN as u64)
        .read_to_end(&mut bytes)?;
    if is_binary(&bytes) {
        return Ok(FileRefresh::Excluded);
    }
    if size > crate::config::index_memory_budget_bytes() as u64 {
        return Ok(FileRefresh::Rebuild);
    }
    let remaining = size.saturating_sub(bytes.len() as u64);
    file.take(remaining + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 == size,
        "{} changed while being indexed",
        path.display()
    );
    let after =
        fs::metadata(path).with_context(|| format!("stat {} after reading", path.display()))?;
    ensure!(
        after.len() == size && after.modified()? == metadata.modified()?,
        "{} changed while being indexed",
        path.display()
    );
    Ok(FileRefresh::Changed { size, mtime, bytes })
}

fn rebuild(
    root: &Path,
    index_dir: &Path,
    options: IndexOptions,
    manual: bool,
    previous: Option<&AHashMap<&str, &IndexedFile>>,
) -> Result<(IndexMetadata, RefreshReport)> {
    let publication = Publication::begin(index_dir, options)?;
    let metadata = full_rebuild(root, index_dir, options, manual)?;
    overlay::clear_overlay(index_dir)?;
    invalidate_summaries(index_dir)?;
    publication.finish(index_dir)?;
    let removed = previous.map_or(0, |previous| {
        let indexed: AHashSet<_> = metadata
            .files
            .iter()
            .map(|file| file.path.as_str())
            .collect();
        previous
            .keys()
            .filter(|path| !indexed.contains(*path))
            .count()
    });
    let report = RefreshReport {
        mode: RefreshMode::Rebuild,
        updated: metadata.files.len(),
        removed,
    };
    Ok((metadata, report))
}

fn invalidate_summaries(index_dir: &Path) -> Result<()> {
    for file in ["tree.txt", "context.md", "cooccurrence.bin"] {
        super::remove_artifact(&index_dir.join(file))?;
    }
    Ok(())
}
