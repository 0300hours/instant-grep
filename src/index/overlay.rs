use std::fs::{self, File};
use std::io::{BufWriter, ErrorKind, Write as IoWrite};
use std::path::Path;

use ahash::AHashSet;
use anyhow::{Context, Result, ensure};
use memmap2::Mmap;
use serde::{Deserialize, Serialize};

use super::merge;
use super::metadata::{INDEX_VERSION, IndexMetadata, IndexedFile};
use super::ngram::{NgramKey, NgramMaskEntry};
use super::postings::DocId;
use super::vbyte::{self, PostingEntry};

/// `(rel_path, size, mtime, ngrams_with_masks)` for a single changed file.
pub type ChangedFileEntry = (String, u64, u64, Vec<NgramMaskEntry>);

/// Metadata for an overlay index (small incremental layer on top of base).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OverlayMetadata {
    pub version: u32,
    pub base_file_count: u32,
    pub base_git_commit: Option<String>,
    pub overlay_git_commit: Option<String>,
    pub added_files: Vec<IndexedFile>,
    pub tombstone_doc_ids: Vec<DocId>,
    pub overlay_file_count: u32,
    pub overlay_ngram_count: u32,
}

impl OverlayMetadata {
    pub(super) fn load(index_dir: &Path) -> Result<Option<Self>> {
        let data = match fs::read(index_dir.join("overlay_meta.bin")) {
            Ok(data) => data,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error).context("read overlay_meta.bin"),
        };
        let metadata: Self = bincode::deserialize(&data).context("deserialize overlay_meta.bin")?;
        ensure!(
            metadata.version == INDEX_VERSION
                && metadata.overlay_file_count as usize == metadata.added_files.len()
                && metadata
                    .tombstone_doc_ids
                    .windows(2)
                    .all(|pair| pair[0] < pair[1])
                && metadata
                    .tombstone_doc_ids
                    .iter()
                    .all(|&id| id < metadata.base_file_count),
            "invalid overlay metadata"
        );
        Ok(Some(metadata))
    }
}

/// Reader for overlay index files.
pub struct OverlayReader {
    pub metadata: OverlayMetadata,
    lexicon: Mmap,
    postings: Mmap,
    table_size: usize,
    tombstone_bits: Vec<u8>,
}

const LEXICON_ENTRY_SIZE: usize = 18;

impl OverlayReader {
    /// Open an overlay index from .ig/ directory. Returns None if no overlay exists.
    pub fn open(ig_dir: &Path) -> Result<Option<Self>> {
        let Some(metadata) = OverlayMetadata::load(ig_dir)? else {
            return Ok(None);
        };

        let lex_path = ig_dir.join("overlay_lex.bin");
        let post_path = ig_dir.join("overlay.bin");
        let tomb_path = ig_dir.join("tombstones.bin");

        // SAFETY: overlay artifacts are only ever replaced via tmp+rename
        // (new inode), never truncated in place; the decode layer bounds-
        // checks every access, so corrupt data degrades instead of UB.
        let lex_file = File::open(&lex_path).context("open overlay_lex.bin")?;
        let lexicon = unsafe { Mmap::map(&lex_file).context("mmap overlay_lex.bin")? };

        let post_file = File::open(&post_path).context("open overlay.bin")?;
        let postings = unsafe { Mmap::map(&post_file).context("mmap overlay.bin")? };

        let table_size = lexicon.len() / LEXICON_ENTRY_SIZE;
        let ngrams = metadata.overlay_ngram_count as usize;
        ensure!(
            lexicon.len().is_multiple_of(LEXICON_ENTRY_SIZE)
                && (if ngrams == 0 {
                    table_size == 0 && postings.is_empty()
                } else {
                    table_size > ngrams && !postings.is_empty()
                }),
            "invalid overlay artifacts"
        );
        let tombstone_bits = fs::read(&tomb_path).context("read tombstones.bin")?;
        ensure!(
            metadata.tombstone_doc_ids.len()
                == tombstone_bits
                    .iter()
                    .map(|byte| byte.count_ones() as usize)
                    .sum::<usize>()
                && metadata.tombstone_doc_ids.iter().all(|&id| {
                    tombstone_bits
                        .get(id as usize / 8)
                        .is_some_and(|byte| byte & (1 << (id % 8)) != 0)
                }),
            "invalid overlay tombstones"
        );

        Ok(Some(Self {
            metadata,
            lexicon,
            postings,
            table_size,
            tombstone_bits,
        }))
    }

    /// Check if a base DocId is tombstoned (invalidated by overlay).
    #[inline]
    pub fn is_tombstoned(&self, doc_id: DocId) -> bool {
        let byte_idx = (doc_id / 8) as usize;
        let bit_idx = doc_id % 8;
        if byte_idx < self.tombstone_bits.len() {
            (self.tombstone_bits[byte_idx] >> bit_idx) & 1 == 1
        } else {
            false
        }
    }

    /// Look up a single n-gram key in the overlay hash table.
    #[allow(dead_code)]
    pub fn lookup_ngram(&self, key: NgramKey) -> Vec<DocId> {
        self.lookup_entries(key)
            .into_iter()
            .map(|entry| entry.doc_id)
            .collect()
    }

    pub fn lookup_entries(&self, key: NgramKey) -> Vec<PostingEntry> {
        if self.table_size == 0 {
            return Vec::new();
        }

        let stored_key = key + 1;
        let mut slot = (stored_key as usize) % self.table_size;

        for _ in 0..self.table_size {
            let base = slot * LEXICON_ENTRY_SIZE;
            let entry = &self.lexicon[base..base + LEXICON_ENTRY_SIZE];
            let entry_key = u64::from_le_bytes(entry[..8].try_into().unwrap());
            if entry_key == 0 {
                break;
            }
            if entry_key == stored_key {
                return self.decode_slot(entry);
            }
            slot = (slot + 1) % self.table_size;
        }
        Vec::new()
    }

    fn decode_slot(&self, entry: &[u8]) -> Vec<PostingEntry> {
        let offset = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let len = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        if offset
            .checked_add(len)
            .is_none_or(|end| end > self.postings.len())
        {
            return Vec::new();
        }
        vbyte::decode_posting_entries(&self.postings, offset, len)
    }

    /// Carry over postings for untouched files using the cached overlay alone.
    pub(super) fn retain_files(&self, changed: &AHashSet<&str>) -> Result<Vec<ChangedFileEntry>> {
        let mut files: Vec<_> = self
            .metadata
            .added_files
            .iter()
            .map(|file| {
                (!changed.contains(file.path.as_str()))
                    .then(|| (file.path.clone(), file.size, file.mtime, Vec::new()))
            })
            .collect();

        let (entries, _) = self.lexicon.as_chunks::<LEXICON_ENTRY_SIZE>();
        for entry in entries {
            let stored_key = u64::from_le_bytes(entry[..8].try_into().unwrap());
            let Some(key) = stored_key.checked_sub(1) else {
                continue;
            };
            let postings = self.decode_slot(entry);
            ensure!(!postings.is_empty(), "invalid overlay posting list");
            for posting in postings {
                let file = posting
                    .doc_id
                    .checked_sub(self.metadata.base_file_count)
                    .and_then(|idx| files.get_mut(idx as usize))
                    .context("invalid overlay document ID")?;
                if let Some((_, _, _, ngrams)) = file {
                    ngrams.push((key, posting.next_mask, posting.loc_mask, posting.zone_mask));
                }
            }
        }
        Ok(files.into_iter().flatten().collect())
    }

    /// Total file count including overlay additions.
    pub fn total_file_count(&self) -> u32 {
        self.metadata.base_file_count - self.metadata.tombstone_doc_ids.len() as u32
            + self.metadata.overlay_file_count
    }
}

/// Build an overlay index for a set of changed files.
///
/// `changed_file_data`: (rel_path, size, mtime, ngrams with masks) for new/modified files.
/// `deleted_paths`: relative paths of files deleted since base index.
pub fn build_overlay(
    ig_dir: &Path,
    base: &IndexMetadata,
    changed_file_data: &[ChangedFileEntry],
    deleted_paths: &[String],
) -> Result<OverlayMetadata> {
    let base_file_count = base.file_count;
    // Find tombstone DocIds: base files that were modified or deleted
    let changed_paths: std::collections::HashSet<&str> = changed_file_data
        .iter()
        .map(|(p, _, _, _)| p.as_str())
        .chain(deleted_paths.iter().map(|s| s.as_str()))
        .collect();

    let mut tombstone_doc_ids: Vec<DocId> = Vec::new();
    for (doc_id, file) in base.files.iter().enumerate() {
        if changed_paths.contains(file.path.as_str()) {
            tombstone_doc_ids.push(doc_id as DocId);
        }
    }

    // Build tombstone bitmap
    let tombstone_bytes = if !tombstone_doc_ids.is_empty() {
        let max_id = *tombstone_doc_ids.iter().max().unwrap();
        let byte_count = (max_id / 8 + 1) as usize;
        let mut bits = vec![0u8; byte_count];
        for &id in &tombstone_doc_ids {
            let byte_idx = (id / 8) as usize;
            let bit_idx = id % 8;
            bits[byte_idx] |= 1 << bit_idx;
        }
        bits
    } else {
        Vec::new()
    };

    // Build postings for overlay files with DocIds starting at base_file_count
    let mut postings_map: ahash::AHashMap<NgramKey, Vec<PostingEntry>> = ahash::AHashMap::new();
    let mut added_files: Vec<IndexedFile> = Vec::new();

    for (idx, (rel_path, size, mtime, ngrams)) in changed_file_data.iter().enumerate() {
        let doc_id = base_file_count + idx as u32;
        added_files.push(IndexedFile {
            path: rel_path.clone(),
            mtime: *mtime,
            size: *size,
        });
        for &(key, bloom, loc, zone) in ngrams {
            postings_map.entry(key).or_default().push(PostingEntry {
                doc_id,
                next_mask: bloom,
                loc_mask: loc,
                zone_mask: zone,
            });
        }
    }

    // Sort and dedup posting lists
    for list in postings_map.values_mut() {
        list.sort_unstable_by_key(|p| p.doc_id);
        list.dedup_by_key(|p| p.doc_id);
    }

    // Sort by key and build postings + lexicon
    let mut sorted_entries: Vec<(NgramKey, &Vec<PostingEntry>)> = postings_map
        .iter()
        .map(|(&key, list)| (key, list))
        .collect();
    sorted_entries.sort_unstable_by_key(|(key, _)| *key);

    let postings_path = ig_dir.join("overlay.bin.tmp");
    let mut postings_writer =
        BufWriter::new(File::create(&postings_path).context("create overlay.bin")?);
    let mut merged_entries: Vec<merge::MergedEntry> = Vec::new();
    let mut current_offset: u32 = 0;

    for (key, postings) in &sorted_entries {
        let encoded = vbyte::encode_posting_entries(postings);
        let byte_len = encoded.len() as u32;
        let bloom_mask = postings.iter().fold(0u8, |acc, p| acc | p.next_mask);
        let loc_mask = postings.iter().fold(0u8, |acc, p| acc | p.loc_mask);
        postings_writer.write_all(&encoded)?;
        merged_entries.push(merge::MergedEntry {
            key: *key,
            byte_offset: current_offset,
            byte_length: byte_len,
            bloom_mask,
            loc_mask,
        });
        current_offset += byte_len;
    }
    postings_writer.flush()?;

    // Build and write overlay lexicon
    let lexicon_data = merge::build_lexicon(&merged_entries);
    fs::write(ig_dir.join("overlay_lex.bin.tmp"), &lexicon_data)
        .context("write overlay_lex.bin")?;

    // Write tombstones
    fs::write(ig_dir.join("tombstones.bin.tmp"), &tombstone_bytes)
        .context("write tombstones.bin")?;

    // Write overlay metadata
    let overlay_meta = OverlayMetadata {
        version: super::metadata::INDEX_VERSION,
        base_file_count,
        base_git_commit: base.git_commit.clone(),
        overlay_git_commit: None,
        added_files,
        tombstone_doc_ids,
        overlay_file_count: changed_file_data.len() as u32,
        overlay_ngram_count: sorted_entries.len() as u32,
    };

    let encoded = bincode::serialize(&overlay_meta).context("serialize overlay_meta")?;
    fs::write(ig_dir.join("overlay_meta.bin.tmp"), &encoded).context("write overlay_meta.bin")?;

    // Publish atomically + durably. `overlay_meta.bin` is renamed last because
    // readers use its mtime as the reload signal.
    crate::util::publish_durable(&ig_dir.join("overlay.bin.tmp"), &ig_dir.join("overlay.bin"))?;
    crate::util::publish_durable(
        &ig_dir.join("overlay_lex.bin.tmp"),
        &ig_dir.join("overlay_lex.bin"),
    )?;
    crate::util::publish_durable(
        &ig_dir.join("tombstones.bin.tmp"),
        &ig_dir.join("tombstones.bin"),
    )?;
    crate::util::publish_durable(
        &ig_dir.join("overlay_meta.bin.tmp"),
        &ig_dir.join("overlay_meta.bin"),
    )?;

    Ok(overlay_meta)
}

/// Remove overlay files from .ig/ directory.
pub(super) fn clear_overlay(ig_dir: &Path) -> Result<()> {
    for name in [
        "overlay_meta.bin",
        "overlay.bin",
        "overlay_lex.bin",
        "tombstones.bin",
    ] {
        super::remove_artifact(&ig_dir.join(name))?;
        super::remove_artifact(&ig_dir.join(format!("{name}.tmp")))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regression: corrupt `overlay_meta.bin` must surface as `Err`, not as
    /// silent `Ok(None)`. The daemon previously masked these errors with
    /// `unwrap_or(None)` in `IndexReader::open`, leaving stale overlay state
    /// invisible until the daemon was restarted (see fix(v1.17.2)).
    #[test]
    fn corrupt_overlay_meta_returns_err_not_ok_none() {
        let tmp = tempfile::tempdir().unwrap();
        let ig = tmp.path();

        fs::write(ig.join("overlay_meta.bin"), b"\xff\xff garbage \xfe").unwrap();
        fs::write(ig.join("overlay_lex.bin"), b"").unwrap();
        fs::write(ig.join("overlay.bin"), b"").unwrap();

        let result = OverlayReader::open(ig);
        assert!(
            result.is_err(),
            "corrupt overlay_meta.bin must error, got {:?}",
            result.map(|o| o.is_some())
        );
    }

    /// Sanity: missing `overlay_meta.bin` is the legitimate "no overlay" case
    /// and must still return `Ok(None)` so callers can serve base-only.
    #[test]
    fn missing_overlay_meta_returns_ok_none() {
        let tmp = tempfile::tempdir().unwrap();
        let result = OverlayReader::open(tmp.path()).unwrap();
        assert!(result.is_none());
    }
}
