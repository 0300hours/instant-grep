use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Modification time in **nanoseconds** since the Unix epoch.
///
/// Stored at nanosecond resolution (not seconds) so the staleness check
/// survives APFS sub-second mtimes: two saves within the same wall-clock
/// second now produce distinct values, and a stale index is detected.
/// `as_nanos()` is u128; nanoseconds since 1970 fit in u64 until year 2554.
pub(super) fn mtime_nanos(modified: SystemTime) -> Option<u64> {
    Some(modified.duration_since(UNIX_EPOCH).ok()?.as_nanos() as u64)
}

use ahash::{AHashMap, AHashSet};
use anyhow::{Context, Result};
use rayon::prelude::*;

use crate::index::filedata::{self, FileData, FileDataIndex};
use crate::index::lock::IndexLock;
use crate::index::merge;
use crate::index::metadata::{INDEX_VERSION, IndexMetadata, IndexedFile};
use crate::index::ngram::{
    self, BigramDfTable, NgramKey, NgramMaskEntry, extract_sparse_ngrams_with_masks,
};
use crate::index::publication::IndexOptions;
use crate::index::refresh::{self, Selection};
use crate::index::spimi;
use crate::index::vbyte::PostingEntry;
use crate::util::{ig_dir, is_binary, publish_durable};
use crate::walk::{IndexWalk, walk_files, walk_index_files};

/// Build or incrementally update the index.
pub fn build_index(
    root: &Path,
    use_default_excludes: bool,
    max_file_size: u64,
) -> Result<IndexMetadata> {
    let root = root.canonicalize().context("canonicalize root")?;
    let ig = ig_dir(&root);
    let options = IndexOptions {
        use_default_excludes,
        max_file_size,
    };
    let _build_lock = IndexLock::acquire(&ig)?;
    let (metadata, _) = refresh::under_lock(
        &root,
        &ig,
        options,
        Selection::Directory(&root, &AHashSet::new()),
        true,
    )?;

    generate_tree(&root, &ig);
    crate::pack::generate_context_quiet(&root, &ig);
    if crate::config::semantic_index_enabled() {
        let _ =
            crate::semantic::cooccur::build_for_root(&root, use_default_excludes, max_file_size);
    }
    let _ = crate::cache::write_meta(&ig, &root);
    Ok(metadata)
}

pub(super) fn index_ngrams(bytes: &[u8], df_table: Option<&BigramDfTable>) -> Vec<NgramMaskEntry> {
    let mut ngrams = extract_sparse_ngrams_with_masks(bytes, df_table);
    let folded_bytes: Vec<u8> = bytes.iter().map(|byte| byte.to_ascii_lowercase()).collect();
    if folded_bytes != bytes {
        ngrams.extend(extract_sparse_ngrams_with_masks(&folded_bytes, df_table));
        merge_ngram_masks(&mut ngrams);
    }
    ngrams
}
fn merge_ngram_masks(ngrams: &mut Vec<(NgramKey, u8, u8, u32)>) {
    ngrams.sort_unstable_by_key(|(key, _, _, _)| *key);
    let mut merged: Vec<(NgramKey, u8, u8, u32)> = Vec::with_capacity(ngrams.len());
    for &(key, next_mask, loc_mask, zone_mask) in ngrams.iter() {
        if let Some(last) = merged.last_mut()
            && last.0 == key
        {
            last.1 |= next_mask;
            last.2 |= loc_mask;
            last.3 |= zone_mask;
            continue;
        }
        merged.push((key, next_mask, loc_mask, zone_mask));
    }
    *ngrams = merged;
}

/// Generate `.ig/tree.txt` — a depth-3 directory tree for AI agent onboarding.
/// Uses the same exclude list as the index walker. Runs in <1ms on typical projects.
pub(crate) fn generate_tree(root: &Path, ig: &Path) {
    use std::collections::BTreeSet;

    let tree_path = ig.join("tree.txt");

    // Collect directories up to depth 3 from walked files
    let paths = match walk_files(root, true, 0, None, None) {
        Ok(p) => p,
        Err(_) => return,
    };

    let mut dirs: BTreeSet<String> = BTreeSet::new();
    for path in &paths {
        if let Ok(rel) = path.strip_prefix(root) {
            let components: Vec<_> = rel.components().collect();
            // Add parent directories up to depth 3
            for depth in 1..=3.min(components.len()) {
                let dir: String = components[..depth]
                    .iter()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("/");
                if depth < components.len() {
                    // It's a directory (has children)
                    dirs.insert(format!("{}/ ", dir));
                } else {
                    // It's a file at this depth
                    dirs.insert(dir);
                }
            }
        }
    }

    // Write simple flat listing (fast to generate, easy for LLMs to parse)
    let mut output = String::with_capacity(dirs.len() * 40);
    for entry in &dirs {
        output.push_str(entry.trim_end());
        output.push('\n');
    }

    let _ = fs::write(&tree_path, output.as_bytes());
}

/// Streaming full rebuild: processes files in bounded batches.
/// Only one batch of ngrams is in memory at a time.
pub(super) fn full_rebuild(
    root: &Path,
    ig: &Path,
    options: IndexOptions,
    manual: bool,
) -> Result<IndexMetadata> {
    let git_commit = get_git_head(root);
    // Best-effort cleanup of `.ig-entries-*.tmp` orphans left by killed runs
    // (SIGKILL, OOM, panic). The merge step does its own sweep too — this is
    // the earliest opportunity, before the index dir grows large.
    merge::sweep_orphan_entries(ig);

    let paths = walk_index_files(
        root,
        ig,
        options.use_default_excludes,
        options.max_file_size,
        IndexWalk::Directory(root.to_path_buf()),
    )
    .context("walking files")?;
    let segment_dir = ig.join("segments");
    fs::create_dir_all(&segment_dir).context("create segment directory")?;

    let mut budget = spimi::MemoryBudget::new(crate::config::index_memory_budget_bytes());
    let mut postings_map: AHashMap<NgramKey, Vec<PostingEntry>> = AHashMap::new();
    let mut files: Vec<IndexedFile> = Vec::with_capacity(paths.len());
    let mut segments: Vec<spimi::SegmentInfo> = Vec::new();
    let mut segment_id: u32 = 0;
    let mut doc_id: u32 = 0;
    let mut bigram_df: AHashMap<u32, u32> = AHashMap::new();
    let mut filedata_entries: Vec<(String, FileData)> = Vec::with_capacity(paths.len());

    // Load previous DF table if available (bootstraps IDF weighting on rebuild)
    let prev_df_table = BigramDfTable::load(ig);

    // Process files in batches — only one batch's ngrams are in memory at once.
    let batch_size = crate::config::index_batch_size();
    for batch in paths.chunks(batch_size) {
        let batch_data: Vec<_> = batch
            .par_iter()
            .filter_map(|path| {
                let bytes = fs::read(path).ok()?;
                if is_binary(&bytes) {
                    return None;
                }
                let ngrams_with_masks = index_ngrams(&bytes, prev_df_table.as_ref());
                // Collect unique bigram hashes for this file (DF collection).
                // Cap initial capacity at 8192: even very large source files
                // exhaust the bigram space well before saturating; using
                // `bytes.len()` over-allocated by 10–100× on every worker.
                let cap = bytes.len().min(8192);
                let mut bigram_hashes: AHashSet<u32> = AHashSet::with_capacity(cap);
                for window in bytes.windows(2) {
                    bigram_hashes.insert(ngram::hash_bigram(window[0], window[1]));
                }
                let mtime = mtime_nanos(fs::metadata(path).and_then(|m| m.modified()).ok()?)?;
                let rel_path = path.strip_prefix(root).ok()?.to_string_lossy().to_string();

                // Extract pre-computed filedata (line offsets, symbols, summaries)
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                let line_offsets = filedata::compute_line_offsets(&bytes);
                let text = std::str::from_utf8(&bytes).ok();
                let symbols = text
                    .map(|t| filedata::extract_symbols_with_boundaries(t, ext))
                    .unwrap_or_default();
                let role = text
                    .map(|t| filedata::extract_simple_role(t, ext))
                    .unwrap_or_default();
                let public_api = text
                    .map(|t| filedata::extract_simple_api(t, ext))
                    .unwrap_or_default();
                let fd = FileData {
                    line_offsets,
                    symbols,
                    role,
                    public_api,
                };

                Some((
                    rel_path,
                    bytes.len() as u64,
                    mtime,
                    ngrams_with_masks,
                    bigram_hashes,
                    fd,
                ))
            })
            .collect();

        // Feed batch into SPIMI accumulator, then drop batch (ngrams freed)
        for (rel_path, size, mtime, ngrams_with_masks, bigram_hashes, fd) in batch_data {
            filedata_entries.push((rel_path.clone(), fd));
            files.push(IndexedFile {
                path: rel_path,
                mtime,
                size,
            });

            for &(key, bloom, loc, zone) in &ngrams_with_masks {
                let is_new = !postings_map.contains_key(&key);
                postings_map.entry(key).or_default().push(PostingEntry {
                    doc_id,
                    next_mask: bloom,
                    loc_mask: loc,
                    zone_mask: zone,
                });
                budget.track_posting(is_new);
            }
            // Accumulate bigram document frequencies
            for h in bigram_hashes {
                *bigram_df.entry(h).or_default() += 1;
            }
            doc_id += 1;
            // ngrams_with_masks Vec dropped here — not stored

            if budget.should_flush() && !postings_map.is_empty() {
                let info = spimi::flush_segment(&mut postings_map, &segment_dir, segment_id)?;
                segments.push(info);
                segment_id += 1;
                budget.reset();
            }
        }
        // entire batch_data dropped here — RAM freed
    }

    // Flush remaining postings
    if !postings_map.is_empty() {
        let info = spimi::flush_segment(&mut postings_map, &segment_dir, segment_id)?;
        segments.push(info);
    }
    drop(postings_map); // free AHashMap

    let file_count = files.len() as u32;

    eprintln!(
        "Built {} segment(s) from {} files",
        segments.len(),
        file_count
    );

    // K-way merge segments into postings.bin (streaming: entries go to temp file, not RAM)
    let postings_path = ig.join("postings.bin");
    let merge_result =
        merge::merge_segments_streaming(&segments, &postings_path).context("merge segments")?;

    let ngram_count = merge_result.entry_count as u32;

    // Build lexicon via mmap from the entries temp file (no heap allocation)
    let lexicon_path = ig.join("lexicon.bin");
    merge::build_lexicon_mmap_from_file(
        &merge_result.entries_path,
        merge_result.entry_count,
        &lexicon_path,
    )
    .context("write lexicon.bin")?;

    drop(merge_result); // entries temp file cleaned up

    // Cleanup segments
    merge::cleanup_segments(&segments);

    // Serialize bigram document frequencies to .ig/bigram_df.bin
    let bigram_df_path_rel = {
        let mut df_pairs: Vec<(u32, u32)> = bigram_df.into_iter().collect();
        df_pairs.sort_unstable_by_key(|&(h, _)| h);
        let df_bytes = bincode::serialize(&df_pairs).context("serialize bigram_df")?;
        let tmp = ig.join("bigram_df.bin.tmp");
        fs::write(&tmp, &df_bytes).context("write bigram_df.bin")?;
        publish_durable(&tmp, &ig.join("bigram_df.bin"))?;
        if let Some(weights) = prev_df_table.as_ref() {
            weights.save_index_weights(ig)?;
        }
        eprintln!(
            "Wrote bigram_df.bin ({} entries, {} bytes)",
            df_pairs.len(),
            df_bytes.len()
        );
        Some("bigram_df.bin".to_string())
    };

    // Build and save pre-computed filedata index
    filedata_entries.sort_by(|a, b| a.0.cmp(&b.0));
    let filedata_index = FileDataIndex {
        version: 1,
        entries: filedata_entries,
    };
    let fd_count = filedata_index.entries.len();
    filedata_index.save(ig).context("write filedata.bin")?;
    eprintln!("Wrote filedata.bin ({} files)", fd_count);

    // Write metadata
    let metadata = IndexMetadata {
        version: INDEX_VERSION,
        created_at: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs(),
        root: root.to_string_lossy().to_string(),
        file_count,
        ngram_count,
        files,
        git_commit,
        bigram_df_path: bigram_df_path_rel,
        built_with_idf: prev_df_table.is_some(),
    };

    metadata.write_to(ig).context("write metadata")?;

    // Auto-add .ig/ to .gitignore
    let gitignore = root.join(".gitignore");
    if manual
        && gitignore.exists()
        && let Ok(content) = fs::read_to_string(&gitignore)
        && !content
            .lines()
            .any(|l| l.trim() == ".ig" || l.trim() == ".ig/")
    {
        let mut f = fs::OpenOptions::new().append(true).open(&gitignore)?;
        writeln!(f, "\n# instant-grep index\n.ig/")?;
    }

    Ok(metadata)
}

fn get_git_head(root: &Path) -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root)
        .output()
        .ok()?;
    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn test_bigram_df_bin_generated() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();

        // Pre-create <root>/.ig/ to keep the index local — avoids races with
        // the shared XDG cache when tests run in parallel.
        fs::create_dir_all(root.join(".ig")).unwrap();

        // Create a few source files with known content
        let src = root.join("src");
        fs::create_dir_all(&src).unwrap();

        let mut f1 = fs::File::create(src.join("a.rs")).unwrap();
        writeln!(f1, "fn main() {{ println!(\"hello\"); }}").unwrap();

        let mut f2 = fs::File::create(src.join("b.rs")).unwrap();
        writeln!(f2, "fn helper() {{ let x = 42; }}").unwrap();

        let mut f3 = fs::File::create(root.join("readme.txt")).unwrap();
        writeln!(f3, "This is a readme file with some text.").unwrap();

        // Build index
        let meta = build_index(root, false, 10_000_000).unwrap();

        // Verify bigram_df.bin exists (resolve via ig_dir so the test works
        // whether the index lives under <root>/.ig/ or in the XDG cache).
        let ig = ig_dir(root);
        let df_path = ig.join("bigram_df.bin");
        assert!(df_path.exists(), "bigram_df.bin should be created");

        // Verify metadata records the path
        assert_eq!(meta.bigram_df_path.as_deref(), Some("bigram_df.bin"));

        // Deserialize and check contents
        let data = fs::read(&df_path).unwrap();
        let pairs: Vec<(u32, u32)> = bincode::deserialize(&data).unwrap();

        // Should have entries (3 text files with bigrams)
        assert!(!pairs.is_empty(), "bigram_df should have entries");

        // All doc frequencies should be between 1 and file_count
        for &(hash, df) in &pairs {
            assert!(df >= 1, "df must be >= 1 for hash {}", hash);
            assert!(
                df <= meta.file_count,
                "df must be <= file_count for hash {}",
                hash
            );
        }

        // Pairs should be sorted by hash
        for w in pairs.windows(2) {
            assert!(
                w[0].0 < w[1].0,
                "pairs must be sorted by hash: {} >= {}",
                w[0].0,
                w[1].0
            );
        }
    }
}
