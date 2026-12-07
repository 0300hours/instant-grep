//! Inter-process build lock for an index directory.
//!
//! All index writers lock the same file. Keep it on disk to preserve the
//! inode across handoffs. The OS releases the lock when a writer exits.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};

const LOCK_FILE: &str = "index.lock";
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(100);

pub struct IndexLock {
    _file: File,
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
        fs::create_dir_all(ig_dir)
            .with_context(|| format!("create index dir {}", ig_dir.display()))?;
        let path = ig_dir.join(LOCK_FILE);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .with_context(|| format!("open {}", path.display()))?;
        let deadline = Instant::now() + ACQUIRE_TIMEOUT;

        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { _file: file }),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(POLL)
                }
                Err(TryLockError::WouldBlock) => bail!(
                    "index build in progress at {}. Retry later.",
                    ig_dir.display()
                ),
                Err(TryLockError::Error(error)) => {
                    return Err(error).with_context(|| format!("lock {}", path.display()));
                }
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
