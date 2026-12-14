use std::ops::Range;
use std::path::Path;

use crate::context::BlockResult;
use crate::read::ReadResult;
use crate::symbols::{DefinitionRange, NameRange, SymbolMatch, SyntaxLocation, signature_preview};
use crate::util::ig_dir;

use super::{Declaration, Grammar, Syntax, cache, extract, read_source};

pub(crate) struct Source {
    content: String,
    syntax: Syntax,
    line_offsets: Vec<usize>,
}

impl Source {
    pub(crate) fn load(path: &Path, max_file_size: u64) -> Option<Self> {
        let grammar = Grammar::for_path(path)?;
        let file = path.canonicalize().ok()?;
        let content = read_source(&file, max_file_size).ok()??;
        let syntax = cached(&file, grammar, &content).or_else(|| extract(grammar, &content))?;
        Some(Self::new(content, syntax))
    }

    pub(crate) fn new(content: String, syntax: Syntax) -> Self {
        let line_offsets = std::iter::once(0)
            .chain(content.match_indices('\n').map(|(offset, _)| offset + 1))
            .collect();
        Self {
            content,
            syntax,
            line_offsets,
        }
    }

    pub(crate) fn declarations(&self) -> &[Declaration] {
        &self.syntax.declarations
    }

    pub(crate) fn verified_line_start(&self, line: usize, expected: &[u8]) -> Option<usize> {
        let start = *self.line_offsets.get(line.checked_sub(1)?)?;
        // Match search's line bytes, including CR in CRLF files.
        let end = self
            .line_offsets
            .get(line)
            .map_or(self.content.len(), |next| next - 1);
        (self.content.as_bytes().get(start..end) == Some(expected)).then_some(start)
    }

    pub(crate) fn declaration_details(
        &self,
        declaration: &Declaration,
    ) -> (String, SyntaxLocation) {
        let name = &declaration.name;
        let line = self.line_at(name.start);
        let line_start = self.line_offsets[line - 1];
        let signature = self.content[declaration.header.clone()]
            .lines()
            .map(str::trim)
            .collect::<Vec<_>>()
            .join(" ");
        let location = SyntaxLocation {
            name: self.content[name.clone()].to_owned(),
            name_range: NameRange {
                line,
                start_byte_column: name.start - line_start + 1,
                end_byte_column: name.end - line_start + 1,
            },
            definition_range: self.definition_range(declaration),
        };
        (signature_preview(signature), location)
    }

    pub(crate) fn symbols(&self, file: &Path) -> Vec<SymbolMatch> {
        let file = file.to_string_lossy();
        self.syntax
            .declarations
            .iter()
            .map(|declaration| {
                let (signature, location) = self.declaration_details(declaration);
                SymbolMatch {
                    file: file.clone().into_owned(),
                    line: location.name_range.line,
                    kind: declaration.kind.clone(),
                    signature,
                    location: Some(location),
                }
            })
            .collect()
    }

    pub(crate) fn signatures(&self, file: &Path) -> ReadResult {
        let mut slices: Vec<_> = self
            .syntax
            .imports
            .iter()
            .cloned()
            .chain(
                self.syntax
                    .declarations
                    .iter()
                    .map(|d| d.extent.start..d.header.end),
            )
            .collect();
        slices.sort_by_key(|range| (range.start, range.end));
        let mut merged: Vec<Range<usize>> = Vec::new();
        for range in slices {
            if let Some(previous) = merged.last_mut()
                && range.start < previous.end
            {
                previous.end = previous.end.max(range.end);
            } else {
                merged.push(range);
            }
        }
        let mut lines = Vec::new();
        for range in merged {
            let line = self.line_at(range.start);
            let line_start = self.line_offsets[line - 1];
            // Preserve indentation without including another statement on this line.
            let start = if self.content[line_start..range.start].trim().is_empty() {
                line_start
            } else {
                range.start
            };
            lines.extend(numbered_lines(&self.content[start..range.end], line));
        }
        ReadResult {
            file: file.to_string_lossy().into_owned(),
            lines,
        }
    }

    pub(crate) fn context(&self, file: &Path, line: usize) -> anyhow::Result<BlockResult> {
        let enclosing = self
            .syntax
            .declarations
            .iter()
            .map(|item| (item, self.definition_range(item)))
            .filter(|(_, range)| range.start_line <= line && line <= range.end_line)
            .min_by_key(|(item, _)| (item.extent.len(), item.extent.start));
        let Some((
            _,
            DefinitionRange {
                start_line: start,
                end_line: end,
            },
        )) = enclosing
        else {
            return crate::context::extract_block_from(file, line, &self.content);
        };
        let lines = numbered_lines(&self.content[self.line_offsets[start - 1]..], start)
            .take(end - start + 1)
            .collect();
        Ok(BlockResult {
            file: file.to_string_lossy().into_owned(),
            start,
            end,
            lines,
        })
    }

    fn definition_range(&self, item: &Declaration) -> DefinitionRange {
        DefinitionRange {
            start_line: self.line_at(item.extent.start),
            end_line: self.line_at(item.extent.end - 1),
        }
    }

    pub(crate) fn line_at(&self, byte: usize) -> usize {
        self.line_offsets.partition_point(|offset| *offset <= byte)
    }
}

fn numbered_lines(text: &str, start: usize) -> impl Iterator<Item = (usize, String)> {
    text.lines()
        .enumerate()
        .map(move |(offset, line)| (start + offset, line.to_owned()))
}

pub(crate) fn cached(file: &Path, grammar: &Grammar, content: &str) -> Option<Syntax> {
    // A symlink can request a different grammar from the one cached for its target.
    if !std::ptr::eq(Grammar::for_path(file)?, grammar) {
        return None;
    }
    // Watch roots can depend on where the watcher was started when there are
    // no project markers. Any ancestor's entry can be verified against the file.
    let home = dirs::home_dir();
    file.ancestors()
        .skip(1)
        .take_while(|dir| dir.parent().is_some() && home.as_deref() != Some(*dir))
        .find_map(|root| {
            let relative = file.strip_prefix(root).ok()?;
            cache::Cache::open(&ig_dir(root)).load(relative, content)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_syntax_cache_in_unmarked_parent_directory() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let relative = Path::new("src/example.py");
        let file = root.join(relative);
        let source = "def example(): pass\n";
        std::fs::create_dir(root.join("src")).unwrap();
        std::fs::write(&file, source).unwrap();
        let grammar = Grammar::for_path(&file).unwrap();
        let syntax = extract(grammar, source).unwrap();
        cache::Cache::open(&root.join(".ig"))
            .store(relative, source, &syntax)
            .unwrap();

        assert_eq!(cached(&file, grammar, source), Some(syntax));
        assert!(cached(&file, grammar, "def changed(): pass\n").is_none());
    }
}
