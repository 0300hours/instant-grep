use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};

use crate::util::find_root;

#[derive(Default)]
pub(crate) struct SearchPaths {
    pub(super) files: Vec<PathBuf>,
    directories: Vec<PathBuf>,
}

impl SearchPaths {
    pub(crate) fn resolve(paths: &[String]) -> Result<(PathBuf, Self)> {
        // A single target can select another project. A list of targets is
        // scoped to the current project.
        let start = match paths {
            [path] => PathBuf::from(path),
            _ => std::env::current_dir().context("resolve current directory")?,
        };
        let root = find_root(&start);
        let mut scope = Self::default();
        let targets: Vec<_> = paths
            .iter()
            .map(|path| {
                std::fs::canonicalize(path).with_context(|| format!("resolve search path {path:?}"))
            })
            .collect::<Result<_>>()?;
        let root = root.canonicalize().context("canonicalize project root")?;

        for (path, target) in paths.iter().zip(targets) {
            let relative = target.strip_prefix(&root).with_context(|| {
                format!(
                    "search path {path:?} is outside project root {}",
                    root.display()
                )
            })?;
            let metadata = target
                .metadata()
                .with_context(|| format!("read search path {path:?}"))?;
            if metadata.is_dir() {
                scope.directories.push(relative.to_path_buf());
            } else {
                ensure!(
                    metadata.is_file(),
                    "search path {path:?} is not a file or directory"
                );
                scope.files.push(relative.to_path_buf());
            }
        }

        Ok((root, scope))
    }

    pub(super) fn needs_walk(&self) -> bool {
        !self.directories.is_empty() || self.files.is_empty()
    }

    pub(super) fn includes_walk_path(&self, relative: &Path) -> bool {
        (self.directories.is_empty() && self.files.is_empty())
            || self.directories.iter().any(|dir| relative.starts_with(dir))
    }
}
