use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::symbols::SyntaxLocation;
use crate::syntax::{self, DeclarationRole, Family, Grammar, commands::Source};

use super::{matcher::FileMatches, rank::order_bm25};

mod hints;
mod php;
use hints::declaration_hint;

const MAX_FILES: usize = 16;
const MAX_BYTES: u64 = 512 * 1024;
const TIME_BUDGET: Duration = Duration::from_millis(50);

pub(crate) type FileDefinitions = BTreeMap<usize, Vec<DefinitionHit>>;

#[derive(Serialize)]
pub(crate) struct DefinitionHit {
    pub kind: String,
    pub signature: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<DeclarationRole>,
    #[serde(flatten)]
    pub location: SyntaxLocation,
}

#[derive(Default, Serialize)]
pub(crate) struct CodeRankStats {
    pub cache_hits: usize,
    pub files_parsed: usize,
    pub budget_exhausted: bool,
}

#[derive(Default)]
pub(crate) struct CodeRank {
    pub definitions: BTreeMap<String, FileDefinitions>,
    pub stats: CodeRankStats,
}

pub(crate) fn rank_code(
    results: &mut Vec<FileMatches>,
    root: &Path,
    top: usize,
    max_file_size: u64,
) -> CodeRank {
    let mut ranking = CodeRank::default();
    if top == 0 {
        results.clear();
        return ranking;
    }
    order_bm25(results, root, |a, b| a.path.cmp(&b.path));

    // Hints only prioritize the files we inspect. Tree-sitter must verify promotion.
    let (hinted, remaining): (Vec<_>, Vec<_>) = results
        .iter()
        .filter_map(|file| Grammar::for_path(Path::new(&file.path)).map(|grammar| (file, grammar)))
        .partition(|(file, grammar)| declaration_hint(file, grammar.family));
    let deadline = Instant::now() + TIME_BUDGET;
    let mut bytes_left = MAX_BYTES;
    for (index, (candidate, grammar)) in hinted.into_iter().chain(remaining).enumerate() {
        if index == MAX_FILES || Instant::now() >= deadline {
            ranking.stats.budget_exhausted = true;
            break;
        }
        let Ok(file) = root.join(&candidate.path).canonicalize() else {
            continue;
        };
        let Ok(size) = file.metadata().map(|metadata| metadata.len()) else {
            continue;
        };
        if size == 0 || (max_file_size != 0 && size > max_file_size) {
            continue;
        }
        // Reserve the extra byte read_source may read if a file grows during the read.
        let reserved = size.saturating_add(1);
        if reserved > bytes_left {
            ranking.stats.budget_exhausted = true;
            continue;
        }
        bytes_left -= reserved;
        let Ok(Some(content)) = syntax::read_source(&file, size) else {
            continue;
        };
        let parsed = if let Some(cached) = syntax::commands::cached(&file, grammar, &content) {
            ranking.stats.cache_hits += 1;
            Some(cached)
        } else if matches!(grammar.family, Family::Php) {
            let mut names = php::possible_names(candidate).peekable();
            if names.peek().is_none() {
                continue;
            }
            ranking.stats.files_parsed += 1;
            syntax::extract_php_matches(grammar, &content, names, Some(deadline))
        } else {
            ranking.stats.files_parsed += 1;
            syntax::extract_with_deadline(grammar, &content, Some(deadline))
        };
        if Instant::now() >= deadline {
            ranking.stats.budget_exhausted = true;
            break;
        }
        let Some(parsed) = parsed.filter(|syntax| !syntax.declarations.is_empty()) else {
            continue;
        };
        let definitions = verified_definitions(candidate, &Source::new(content, parsed));
        if !definitions.is_empty() {
            ranking
                .definitions
                .insert(candidate.path.clone(), definitions);
        }
    }

    // Stable partition preserves BM25 ordering within each group.
    results.sort_by_key(|file| !ranking.definitions.contains_key(&file.path));
    results.truncate(top);
    ranking
        .definitions
        .retain(|path, _| results.iter().any(|file| &file.path == path));
    for file in results {
        if let Some(definitions) = ranking.definitions.get(&file.path) {
            file.matches
                .sort_by_key(|line| match definitions.get(&line.line_number) {
                    Some(hits)
                        if hits
                            .iter()
                            .any(|hit| hit.role != Some(DeclarationRole::Signature)) =>
                    {
                        0
                    }
                    Some(_) => 1,
                    None => 2,
                });
        }
    }
    ranking
}

fn verified_definitions(file: &FileMatches, source: &Source) -> FileDefinitions {
    let mut definitions = FileDefinitions::new();
    for declaration in source.declarations() {
        let line_number = source.line_at(declaration.name.start);
        let Ok(index) = file
            .matches
            .binary_search_by_key(&line_number, |line| line.line_number)
        else {
            continue;
        };
        let line = &file.matches[index];
        let Some(line_start) = source.verified_line_start(line_number, &line.line) else {
            continue;
        };
        let name = (declaration.name.start - line_start)..(declaration.name.end - line_start);
        if !line.match_ranges.contains(&name) {
            continue;
        }
        let (signature, location) = source.declaration_details(declaration);
        definitions
            .entry(line_number)
            .or_default()
            .push(DefinitionHit {
                kind: declaration.kind.clone(),
                signature,
                role: declaration.role,
                location,
            });
    }
    for hits in definitions.values_mut() {
        hits.sort_by_key(|hit| hit.role == Some(DeclarationRole::Signature));
    }
    definitions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::matcher::LineMatch;

    #[test]
    fn verifies_only_the_declaration_on_an_unchanged_crlf_line() {
        let original = "def load(): return 'load'\r\n";
        let reference = original.rfind("load").unwrap();
        let file = FileMatches {
            path: "example.py".into(),
            matches: vec![LineMatch {
                line_number: 1,
                line: original.strip_suffix('\n').unwrap().as_bytes().to_vec(),
                match_ranges: vec![4..8, reference..reference + 4],
                is_context: false,
            }],
            match_count: 2,
        };
        let grammar = Grammar::for_path(Path::new(&file.path)).unwrap();
        let source = Source::new(original.into(), syntax::extract(grammar, original).unwrap());
        let hits = verified_definitions(&file, &source);
        assert_eq!(hits[&1].len(), 1);
        assert_eq!(hits[&1][0].location.name_range.start_byte_column, 5);

        let changed = "def load(): return 'else'\r\n";
        let source = Source::new(changed.into(), syntax::extract(grammar, changed).unwrap());
        assert!(verified_definitions(&file, &source).is_empty());
    }
}
