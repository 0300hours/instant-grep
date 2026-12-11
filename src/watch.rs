use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use ahash::AHashSet;
use anyhow::{Context, Result, bail, ensure};
use notify::event::{AccessKind, AccessMode, ModifyKind};
use notify::{Event, EventKind, RecursiveMode, Watcher};
use serde::Serialize;

use crate::index::publication::IndexOptions;
use crate::index::refresh::{self, RefreshMode, RefreshReport};
use crate::util::{find_root_or, ig_dir};
use crate::walk::excluded_directory;

mod syntax_cache;

use syntax_cache::SyntaxRefreshReport;

const QUIET_PERIOD: Duration = Duration::from_millis(250);
const MAX_BATCH_DELAY: Duration = Duration::from_secs(1);
const RECONCILE_INTERVAL: Duration = Duration::from_secs(30);
const SYNTAX_RETRY_DELAY: Duration = Duration::from_secs(5);
const MAX_QUEUED_EVENTS: usize = 256;
const MAX_BATCH_PATHS: usize = 512;

#[derive(Serialize)]
pub(crate) struct WatchReport {
    #[serde(flatten)]
    pub index: RefreshReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub syntax: Option<SyntaxRefreshReport>,
}

pub(crate) fn run(
    directory: &Path,
    options: IndexOptions,
    once: bool,
    syntax_cache: bool,
) -> Result<Option<WatchReport>> {
    let directory = directory
        .canonicalize()
        .context("resolve watch directory")?;
    ensure!(
        directory.is_dir(),
        "{} is not a directory",
        directory.display()
    );
    let fallback = std::env::current_dir()
        .ok()
        .and_then(|cwd| cwd.canonicalize().ok())
        .filter(|cwd| directory.starts_with(cwd));
    let root = find_root_or(&directory, fallback)
        .canonicalize()
        .context("resolve project root")?;
    crate::guard_suspicious_root(&root)?;

    if once {
        let pending = AHashSet::new();
        let selection = refresh::watch_selection(&directory, &pending, true);
        let index = refresh::refresh_selection(&root, options, selection)
            .context("refreshing watch directory")?;
        let syntax = if syntax_cache {
            Some(
                syntax_cache::refresh(&root, options, selection)
                    .context("refreshing syntax cache")?,
            )
        } else {
            None
        };
        return Ok(Some(WatchReport { index, syntax }));
    }

    let index_dir = ig_dir(&root);

    let (send, events) = mpsc::sync_channel(MAX_QUEUED_EVENTS);
    let overflow = Arc::new(AtomicBool::new(false));
    let mut watcher = {
        let directory = directory.clone();
        let root = root.clone();
        let overflow = Arc::clone(&overflow);
        notify::recommended_watcher(move |event: notify::Result<Event>| {
            let paths = match event {
                Ok(event) if event.need_rescan() => {
                    overflow.store(true, Ordering::Relaxed);
                    Vec::new()
                }
                Ok(event) if !reports_change(event.kind) => return,
                Ok(event) => event
                    .paths
                    .into_iter()
                    .filter(|path| {
                        path.starts_with(&directory)
                            && !path.starts_with(&index_dir)
                            && !excluded(path, &root, options.use_default_excludes)
                    })
                    .collect(),
                Err(error) => {
                    eprintln!("Watch event error: {error}");
                    overflow.store(true, Ordering::Relaxed);
                    Vec::new()
                }
            };
            if (!paths.is_empty() || overflow.load(Ordering::Relaxed))
                && send.try_send(paths).is_err()
            {
                overflow.store(true, Ordering::Relaxed);
            }
        })
        .context("create filesystem watcher")?
    };
    watcher
        .watch(&directory, RecursiveMode::Recursive)
        .with_context(|| format!("watch {}", directory.display()))?;

    // Register first so events that arrive during the initial scan stay queued.
    watch_loop(&root, &directory, options, &events, &overflow, syntax_cache)?;
    Ok(None)
}

fn reports_change(kind: EventKind) -> bool {
    match kind {
        EventKind::Access(access) => access == AccessKind::Close(AccessMode::Write),
        EventKind::Modify(ModifyKind::Metadata(_)) => false,
        _ => true,
    }
}

fn excluded(path: &Path, root: &Path, defaults: bool) -> bool {
    // `.git` changes can be reconciled from the working tree. The temporary
    // index files and generated directories are especially noisy on save.
    path.ancestors()
        .take_while(|ancestor| *ancestor != root)
        .any(|ancestor| {
            ancestor.file_name().is_some_and(|name| {
                name == ".git"
                    || excluded_directory(name, defaults) && (ancestor != path || path.is_dir())
            })
        })
}

fn watch_loop(
    root: &Path,
    directory: &Path,
    options: IndexOptions,
    events: &Receiver<Vec<PathBuf>>,
    overflow: &AtomicBool,
    syntax_cache: bool,
) -> Result<()> {
    let mut pending = AHashSet::new();
    let mut reconcile_at = Instant::now();
    let mut syntax_retry_at: Option<Instant> = None;
    let mut started = false;
    let mut retry = Duration::from_millis(250);

    loop {
        if started && pending.is_empty() && !overflow.load(Ordering::Relaxed) {
            let next_check = syntax_retry_at.map_or(reconcile_at, |at| reconcile_at.min(at));
            let wait = next_check.saturating_duration_since(Instant::now());
            if let Some(paths) = receive(events, wait)? {
                add_paths(&mut pending, paths, overflow);
                let deadline = Instant::now() + MAX_BATCH_DELAY;
                while Instant::now() < deadline && !overflow.load(Ordering::Relaxed) {
                    let wait = QUIET_PERIOD.min(deadline.saturating_duration_since(Instant::now()));
                    match receive(events, wait)? {
                        Some(paths) => add_paths(&mut pending, paths, overflow),
                        None => break,
                    }
                }
            }
        }

        ensure!(
            directory.is_dir(),
            "watched directory disappeared: {}",
            directory.display()
        );
        let now = Instant::now();
        let reconcile = overflow.swap(false, Ordering::Relaxed) || now >= reconcile_at;
        let index_due = reconcile || !pending.is_empty();
        let syntax_retry = syntax_retry_at.is_some_and(|at| now >= at);
        if !index_due && !syntax_retry {
            continue;
        }
        let selection = refresh::watch_selection(directory, &pending, reconcile);
        if index_due {
            match refresh::refresh_selection(root, options, selection) {
                Ok(report) => {
                    if started && report.mode != RefreshMode::Unchanged {
                        eprintln!(
                            "Refreshed index ({} updated, {} removed)",
                            report.updated, report.removed
                        );
                    }
                    if reconcile {
                        reconcile_at = Instant::now() + RECONCILE_INTERVAL;
                    }
                    retry = Duration::from_millis(250);
                }
                Err(error) => {
                    eprintln!("Watch refresh failed: {error:#}. Retrying in {retry:?}.");
                    if reconcile {
                        overflow.store(true, Ordering::Relaxed);
                    }
                    std::thread::sleep(retry);
                    retry = (retry * 2).min(Duration::from_secs(5));
                    continue;
                }
            }
        }
        if syntax_cache {
            let syntax_selection = if syntax_retry {
                refresh::watch_selection(directory, &pending, true)
            } else {
                selection
            };
            match syntax_cache::refresh(root, options, syntax_selection) {
                Ok(report) => {
                    if reconcile || syntax_retry {
                        syntax_retry_at = None;
                    }
                    if report.updated > 0 || report.removed > 0 {
                        eprintln!(
                            "Refreshed syntax cache ({} updated, {} removed)",
                            report.updated, report.removed
                        );
                    }
                }
                Err(error) => {
                    eprintln!(
                        "Syntax cache refresh failed: {error:#}. Retrying in {SYNTAX_RETRY_DELAY:?}."
                    );
                    syntax_retry_at = Some(Instant::now() + SYNTAX_RETRY_DELAY);
                }
            }
        }
        pending.clear();
        if !started {
            eprintln!("Watching {}", directory.display());
            started = true;
        }
    }
}

fn receive(events: &Receiver<Vec<PathBuf>>, timeout: Duration) -> Result<Option<Vec<PathBuf>>> {
    match events.recv_timeout(timeout) {
        Ok(paths) => Ok(Some(paths)),
        Err(RecvTimeoutError::Timeout) => Ok(None),
        Err(RecvTimeoutError::Disconnected) => bail!("filesystem watcher disconnected"),
    }
}

fn add_paths(pending: &mut AHashSet<PathBuf>, paths: Vec<PathBuf>, overflow: &AtomicBool) {
    for path in paths {
        if pending.len() == MAX_BATCH_PATHS {
            overflow.store(true, Ordering::Relaxed);
            break;
        }
        pending.insert(path);
    }
}
