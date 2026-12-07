use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

use crate::util::publish_durable;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct IndexOptions {
    pub use_default_excludes: bool,
    pub max_file_size: u64,
}

const STATE_FILE: &str = "index-state.json";

/// Readers check the generation before and after opening artifacts. A writer
/// killed between renames leaves a publishing state that forces a rebuild.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(super) struct Publication {
    generation: u128,
    ready: bool,
    pub options: IndexOptions,
}

impl Publication {
    pub fn read_ready(index_dir: &Path) -> Result<Option<Self>> {
        let state = Self::read(index_dir)?;
        ensure!(
            state.is_none_or(|state| state.ready),
            "index publication is incomplete"
        );
        Ok(state)
    }

    pub fn begin(index_dir: &Path, options: IndexOptions) -> Result<Self> {
        let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let previous = Self::read(index_dir).ok().flatten();
        let state = Self {
            generation: previous.map_or(time, |state| time.max(state.generation.saturating_add(1))),
            ready: false,
            options,
        };
        state.write(index_dir)?;
        Ok(state)
    }

    pub fn finish(mut self, index_dir: &Path) -> Result<()> {
        self.ready = true;
        self.write(index_dir)
    }

    fn read(index_dir: &Path) -> Result<Option<Self>> {
        match fs::read(index_dir.join(STATE_FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map(Some)
                .context("read index state"),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error).context("open index state"),
        }
    }

    fn write(self, index_dir: &Path) -> Result<()> {
        let tmp = index_dir.join("index-state.json.tmp");
        fs::write(&tmp, serde_json::to_vec(&self)?).context("write index state")?;
        publish_durable(&tmp, &index_dir.join(STATE_FILE))
    }
}
