use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufReader, Write};
use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use super::Syntax;
use super::grammar::Grammar;

pub(crate) struct Cache {
    directory: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Entry<T> {
    path: OsString,
    revision: [u8; 32],
    content: [u8; 32],
    syntax: T,
}

impl Cache {
    pub(crate) fn open(index_dir: &Path) -> Self {
        Self {
            directory: index_dir.join("syntax"),
        }
    }

    /// Accept ranges only for these exact source bytes and this extractor.
    pub(crate) fn load(&self, path: &Path, content: &str) -> Option<Syntax> {
        if !self.directory_exists().ok()? {
            return None;
        }
        let path = normalize(path).ok()?;
        let revision = Grammar::for_path(&path)?.revision();
        let entry: Entry<Syntax> = read_entry(&self.entry_file(&path))?;
        let content_digest: [u8; 32] = Sha256::digest(content.as_bytes()).into();
        (entry.path.as_os_str() == path.as_os_str()
            && entry.revision == revision
            && entry.content == content_digest
            && valid_spans(&entry.syntax, content))
        .then_some(entry.syntax)
    }

    pub(crate) fn store(&self, path: &Path, content: &str, syntax: &Syntax) -> io::Result<()> {
        let path = normalize(path)?;
        let grammar = Grammar::for_path(&path).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected a supported source file",
            )
        })?;
        fs::create_dir_all(&self.directory)?;
        self.directory_exists()?;
        let entry = Entry {
            path: path.as_os_str().to_owned(),
            revision: grammar.revision(),
            content: Sha256::digest(content.as_bytes()).into(),
            syntax,
        };
        let mut temp = tempfile::NamedTempFile::new_in(&self.directory)?;
        temp.write_all(&serde_json::to_vec(&entry).map_err(io::Error::other)?)?;
        // Publish by rename so readers see a complete entry. Any cache data
        // lost after a machine crash can be regenerated from the source.
        temp.into_temp_path().persist(self.entry_file(&path))?;
        Ok(())
    }

    pub(crate) fn paths(&self) -> io::Result<Vec<PathBuf>> {
        if !self.directory_exists()? {
            return Ok(Vec::new());
        }
        let mut paths = Vec::new();
        for file in fs::read_dir(&self.directory)? {
            let file = file?.path();
            if file.extension().is_some_and(|ext| ext == "json")
                && let Some(entry) = read_entry::<serde::de::IgnoredAny>(&file)
                && let Ok(path) = normalize(Path::new(&entry.path))
                && self.entry_file(&path) == file
            {
                paths.push(path);
            }
        }
        Ok(paths)
    }

    pub(crate) fn remove(&self, path: &Path) -> io::Result<bool> {
        let path = normalize(path)?;
        if !self.directory_exists()? {
            return Ok(false);
        }
        match fs::remove_file(self.entry_file(&path)) {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn entry_file(&self, path: &Path) -> PathBuf {
        let key = Sha256::digest(path.as_os_str().as_encoded_bytes());
        self.directory.join(format!("{key:x}.json"))
    }

    fn directory_exists(&self) -> io::Result<bool> {
        match fs::symlink_metadata(&self.directory) {
            Ok(metadata) if metadata.is_dir() => Ok(true),
            Ok(_) => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "syntax cache path is not a real directory",
            )),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error),
        }
    }
}

fn read_entry<T: DeserializeOwned>(path: &Path) -> Option<Entry<T>> {
    if !fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let file = File::open(path).ok()?;
    serde_json::from_reader(BufReader::new(file)).ok()
}

fn normalize(path: &Path) -> io::Result<PathBuf> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected a project-relative path",
        )
    };
    let mut normalized = PathBuf::new();
    for component in path.components() {
        let Component::Normal(name) = component else {
            return Err(invalid());
        };
        normalized.push(name);
    }
    if normalized.as_os_str().is_empty() {
        return Err(invalid());
    }
    Ok(normalized)
}

fn valid_spans(syntax: &Syntax, content: &str) -> bool {
    syntax
        .imports
        .iter()
        .all(|range| !range.is_empty() && content.get(range.clone()).is_some())
        && syntax
            .declarations
            .iter()
            .all(|declaration| declaration.spans_are_valid(content))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_stale_content_revision_and_invalid_ranges() {
        let temp = tempfile::tempdir().unwrap();
        let cache = Cache::open(temp.path());
        let path = Path::new("src/example.py");
        let content = "def f(): pass\n";
        let grammar = Grammar::for_path(path).unwrap();
        let syntax = crate::syntax::extract(grammar, content).unwrap();
        cache.store(path, content, &syntax).unwrap();
        assert!(cache.load(path, content).is_some());
        assert!(cache.load(path, "def g(): pass\n").is_none());

        let file = cache.entry_file(path);
        let mut entry: Entry<Syntax> = read_entry(&file).unwrap();
        entry.revision = [0; 32];
        fs::write(&file, serde_json::to_vec(&entry).unwrap()).unwrap();
        assert!(cache.load(path, content).is_none());

        entry.revision = grammar.revision();
        entry.syntax.declarations[0].extent.end = content.len() + 1;
        fs::write(&file, serde_json::to_vec(&entry).unwrap()).unwrap();
        assert!(cache.load(path, content).is_none());
    }

    #[test]
    fn requires_a_project_relative_file_path() {
        let temp = tempfile::tempdir().unwrap();
        let cache = Cache::open(temp.path());
        let content = "def f(): pass\n";
        let grammar = Grammar::for_path(Path::new("example.py")).unwrap();
        let syntax = crate::syntax::extract(grammar, content).unwrap();
        let absolute = temp.path().join("example.py");
        for path in [Path::new(""), Path::new("src/../../example.py"), &absolute] {
            assert_eq!(
                cache.store(path, content, &syntax).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
            assert_eq!(
                cache.remove(path).unwrap_err().kind(),
                io::ErrorKind::InvalidInput
            );
            assert!(cache.load(path, content).is_none());
        }
        assert!(cache.paths().unwrap().is_empty());
    }

    #[test]
    fn failed_publication_leaves_no_temporary_entry() {
        let temp = tempfile::tempdir().unwrap();
        let cache = Cache::open(temp.path());
        let path = Path::new("example.py");
        let content = "def example(): pass\n";
        let grammar = Grammar::for_path(path).unwrap();
        let syntax = crate::syntax::extract(grammar, content).unwrap();
        let destination = cache.entry_file(path);
        fs::create_dir_all(&destination).unwrap();

        assert!(cache.store(path, content, &syntax).is_err());
        assert!(destination.is_dir());
        assert_eq!(
            fs::read_dir(destination.parent().unwrap()).unwrap().count(),
            1
        );
        assert!(cache.load(path, content).is_none());
    }
}
