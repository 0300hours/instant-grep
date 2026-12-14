use std::path::{Path, PathBuf};

use anyhow::{Context, Result, ensure};
use ignore::overrides::{Override, OverrideBuilder};
use ignore::types::{Types, TypesBuilder};

pub(crate) struct FileFilters {
    file_type: Option<FileType>,
    glob: Option<Override>,
    cache_exclusions: Vec<PathBuf>,
}

impl FileFilters {
    pub(crate) fn new(root: &Path, file_type: Option<&str>, glob: Option<&str>) -> Result<Self> {
        let file_type = file_type.map(FileType::new).transpose()?;
        let glob = glob
            .map(|pattern| {
                let mut builder = OverrideBuilder::new(root);
                builder.add(pattern)?.build()
            })
            .transpose()
            .context("invalid --glob pattern")?;
        Ok(Self {
            file_type,
            glob,
            cache_exclusions: super::project_cache_exclusions(root, None),
        })
    }

    pub(super) fn glob(&self) -> Option<&Override> {
        self.glob.as_ref()
    }

    pub(super) fn cache_paths(&self, root: &Path) -> Vec<PathBuf> {
        self.cache_exclusions
            .iter()
            .map(|path| root.join(path))
            .collect()
    }

    pub(super) fn retain_types(&self, paths: &mut Vec<PathBuf>) {
        if let Some(kind) = &self.file_type {
            paths.retain(|path| kind.matches(path));
        }
    }

    pub(crate) fn matches(&self, path: &Path) -> bool {
        !self
            .cache_exclusions
            .iter()
            .any(|dir| path.starts_with(dir))
            && self
                .file_type
                .as_ref()
                .is_none_or(|kind| kind.matches(path))
            && self.glob.as_ref().is_none_or(|glob| {
                !glob.matched(path, false).is_ignore()
                    && !path
                        .ancestors()
                        .skip(1)
                        .any(|parent| glob.matched(parent, true).is_ignore())
            })
    }
}

enum FileType {
    Suffixes(&'static [&'static str]),
    Named(Types),
    Extension(String),
}

impl FileType {
    fn new(name: &str) -> Result<Self> {
        // Preserve the extension sets used by indexed searches for common aliases.
        let suffixes: &'static [&'static str] = match name {
            "rs" | "rust" => &["rs"],
            "ts" | "typescript" => &["ts", "tsx", "mts", "cts"],
            "js" | "javascript" => &["js", "jsx", "mjs", "cjs"],
            "py" | "python" => &["py", "pyi"],
            "go" => &["go"],
            "java" => &["java"],
            "php" => &["php"],
            "rb" | "ruby" => &["rb"],
            "c" => &["c", "h"],
            "cpp" | "cxx" => &["cpp", "cxx", "cc", "hpp", "hxx"],
            "css" => &["css"],
            "html" => &["html", "htm"],
            "json" => &["json"],
            "yaml" | "yml" => &["yaml", "yml"],
            "toml" => &["toml"],
            "md" | "markdown" => &["md", "markdown"],
            "sh" | "bash" => &["sh", "bash"],
            "sql" => &["sql"],
            "vue" => &["vue"],
            "svelte" => &["svelte"],
            "swift" => &["swift"],
            "kt" | "kotlin" => &["kt", "kts"],
            "dart" => &["dart"],
            "zig" => &["zig"],
            _ => &[],
        };
        if !suffixes.is_empty() {
            return Ok(Self::Suffixes(suffixes));
        }

        let mut builder = TypesBuilder::new();
        builder.add_defaults().select(name);
        match builder.build() {
            Ok(types) => Ok(Self::Named(types)),
            Err(ignore::Error::UnrecognizedFileType(_)) => {
                ensure!(
                    !name.is_empty()
                        && name.bytes().all(|byte| byte.is_ascii_alphanumeric()
                            || matches!(byte, b'_' | b'-' | b'+')),
                    "invalid --type {name:?}: expected a file type name or extension"
                );
                Ok(Self::Extension(name.to_owned()))
            }
            Err(error) => Err(error).context("invalid --type"),
        }
    }

    fn matches(&self, path: &Path) -> bool {
        match self {
            Self::Suffixes(suffixes) => path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| suffixes.contains(&extension)),
            Self::Named(types) => types.matched(path, false).is_whitelist(),
            Self::Extension(extension) => path
                .extension()
                .is_some_and(|ext| ext == extension.as_str()),
        }
    }
}
