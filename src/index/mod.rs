pub mod filedata;
pub mod lock;
pub mod merge;
pub mod metadata;
pub mod ngram;
pub mod overlay;
pub mod postings;
pub(crate) mod publication;
pub mod reader;
pub(crate) mod refresh;
pub mod spimi;
pub mod vbyte;
pub mod writer;

fn remove_artifact(path: &std::path::Path) -> anyhow::Result<()> {
    use anyhow::Context;

    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("remove {}", path.display())),
    }
}
