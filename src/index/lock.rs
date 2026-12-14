//! Inter-process build lock for an index directory.
//!
//! Writers use the same in-directory lock for lexical publication. XDG cache
//! users that write also hold a shared lease on a permanent sibling file, so
//! eviction cannot remove the writer lock inode while a writer waits on it.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

const LOCK_FILE: &str = "index.lock";
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(100);

pub struct IndexLock {
    _file: File,
    lease: CacheLease,
}

pub(crate) struct CacheLease {
    index_dir: PathBuf,
    _file: Option<File>,
}

pub(crate) struct CacheEviction {
    _entry_lock: Option<File>,
    _lease: Option<File>,
}

impl IndexLock {
    pub(crate) fn is_active(ig_dir: &Path) -> bool {
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(ig_dir.join(LOCK_FILE))
            .is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)))
    }

    pub fn acquire(ig_dir: &Path) -> Result<Self> {
        let deadline = Instant::now() + ACQUIRE_TIMEOUT;
        let lease = CacheLease::acquire_until(ig_dir, deadline)?;
        let path = ig_dir.join(LOCK_FILE);
        let file = open_lock(&path)?;
        wait_for_lock(&file, &path, deadline, File::try_lock)?;
        Ok(Self { _file: file, lease })
    }

    pub(crate) fn into_cache_lease(self) -> CacheLease {
        self.lease
    }
}

impl CacheLease {
    fn acquire_until(ig_dir: &Path, deadline: Instant) -> Result<Self> {
        let file = if let Some(path) = crate::cache::eviction_lock_path(ig_dir) {
            let file = open_lock(&path)?;
            wait_for_lock(&file, &path, deadline, File::try_lock_shared)?;
            Some(file)
        } else {
            None
        };
        Ok(Self {
            index_dir: ig_dir.to_path_buf(),
            _file: file,
        })
    }

    pub(crate) fn index_dir(&self) -> &Path {
        &self.index_dir
    }
}

impl CacheEviction {
    pub(crate) fn try_acquire(ig_dir: &Path, dry_run: bool) -> Result<Option<Self>> {
        let Some(path) = crate::cache::eviction_lock_path(ig_dir) else {
            return Ok(None);
        };
        let lease = if dry_run {
            open_existing(&path)?
        } else {
            Some(open_lock(&path)?)
        };
        if !try_exclusive(lease.as_ref())? {
            return Ok(None);
        }
        // Cooperate with active lexical writers that predate the sibling lease.
        let entry_lock = open_existing(&ig_dir.join(LOCK_FILE))?;
        if !try_exclusive(entry_lock.as_ref())? {
            return Ok(None);
        }
        Ok(Some(Self {
            _entry_lock: entry_lock,
            _lease: lease,
        }))
    }
}

fn open_lock(path: &Path) -> Result<File> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("create lock directory {}", parent.display()))?;
    }
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .with_context(|| format!("open {}", path.display()))
}

fn open_existing(path: &Path) -> Result<Option<File>> {
    match OpenOptions::new().read(true).write(true).open(path) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error).with_context(|| format!("open {}", path.display())),
    }
}

fn try_exclusive(file: Option<&File>) -> Result<bool> {
    match file.map(File::try_lock) {
        None | Some(Ok(())) => Ok(true),
        Some(Err(TryLockError::WouldBlock)) => Ok(false),
        Some(Err(TryLockError::Error(error))) => Err(error.into()),
    }
}

fn wait_for_lock(
    file: &File,
    path: &Path,
    deadline: Instant,
    try_lock: fn(&File) -> std::result::Result<(), TryLockError>,
) -> Result<()> {
    loop {
        match try_lock(file) {
            Ok(()) => return Ok(()),
            Err(TryLockError::WouldBlock) if Instant::now() < deadline => std::thread::sleep(POLL),
            Err(TryLockError::WouldBlock) => {
                bail!(
                    "index build in progress at {}. Retry later.",
                    path.display()
                )
            }
            Err(TryLockError::Error(error)) => {
                return Err(error).with_context(|| format!("lock {}", path.display()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acquire_is_exclusive_then_released_on_drop() {
        let tmp = tempfile::tempdir().unwrap();
        let lock = IndexLock::acquire(tmp.path()).unwrap();
        assert!(IndexLock::is_active(tmp.path()));

        let dir = tmp.path().to_path_buf();
        let (started, wait) = std::sync::mpsc::channel();
        let handle = std::thread::spawn(move || {
            let start = Instant::now();
            started.send(()).unwrap();
            let _second = IndexLock::acquire(&dir).unwrap();
            start.elapsed()
        });
        wait.recv().unwrap();
        std::thread::sleep(Duration::from_millis(300));
        drop(lock);
        assert!(handle.join().unwrap() >= Duration::from_millis(250));
        assert!(!IndexLock::is_active(tmp.path()));
    }

    #[test]
    fn legacy_pid_file_is_reusable() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(LOCK_FILE), format!("{}\n", i32::MAX)).unwrap();
        assert!(!IndexLock::is_active(tmp.path()));
        let _lock = IndexLock::acquire(tmp.path()).unwrap();
        assert!(IndexLock::is_active(tmp.path()));
    }
}
