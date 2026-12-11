use std::fs::File;
use std::io::{self, Read};
use std::ops::Range;
use std::path::Path;

use serde::{Deserialize, Serialize};
use tree_sitter::{Node, Parser, QueryCursor, StreamingIterator};

use crate::util::is_binary;

use self::grammar::Family;
pub(crate) use self::grammar::Grammar;

pub(crate) mod cache;
pub(crate) mod commands;
mod go;
mod grammar;
mod javascript;
mod rust;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Syntax {
    pub(crate) declarations: Vec<Declaration>,
    pub(crate) imports: Vec<Range<usize>>,
}

/// Half-open byte spans in the exact source parsed by Tree-sitter.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Declaration {
    pub(crate) kind: String,
    pub(crate) name: Range<usize>,
    pub(crate) extent: Range<usize>,
    /// Signature preview. The extent can start earlier to include annotations.
    pub(crate) header: Range<usize>,
}

impl Declaration {
    fn spans_are_valid(&self, content: &str) -> bool {
        let valid =
            |range: &Range<usize>| !range.is_empty() && content.get(range.clone()).is_some();
        let contains = |outer: &Range<usize>, inner: &Range<usize>| {
            outer.start <= inner.start && inner.end <= outer.end
        };
        valid(&self.extent)
            && valid(&self.header)
            && valid(&self.name)
            && contains(&self.extent, &self.header)
            && contains(&self.header, &self.name)
    }
}

pub(crate) fn read_source(path: &Path, max_file_size: u64) -> io::Result<Option<String>> {
    let result: io::Result<Option<String>> = (|| {
        let metadata = path.symlink_metadata()?;
        let limit = if max_file_size == 0 {
            u64::MAX
        } else {
            max_file_size
        };
        if !metadata.is_file() || metadata.len() > limit {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        File::open(path)?
            .take(limit.saturating_add(1))
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > limit || is_binary(&bytes) {
            return Ok(None);
        }
        Ok(String::from_utf8(bytes).ok())
    })();
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        other => other,
    }
}

/// A successful parse may yield an empty result. `None` means syntax extraction
/// is unavailable for this file.
pub(crate) fn extract(grammar: &Grammar, content: &str) -> Option<Syntax> {
    let (language, query) = grammar.compiled()?;

    let mut parser = Parser::new();
    parser.set_language(language).ok()?;
    let tree = parser.parse(content.as_bytes(), None)?;
    let mut cursor = QueryCursor::new();
    let mut matches = cursor.matches(query, tree.root_node(), content.as_bytes());
    let mut declarations = Vec::new();
    let mut imports = Vec::new();

    while let Some(matched) = matches.next() {
        let mut name = None;
        let mut body = None;
        let mut header_end = None;
        let mut definition = None;
        for capture in matched.captures() {
            let tag = query.capture_names()[capture.index as usize];
            let node = capture.node;
            match tag {
                "name" => name = Some(node),
                "body" => body = Some(node),
                "header_end" => header_end = Some(node.end_byte()),
                "import" if complete(node) => imports.push(match grammar.family {
                    Family::Rust => rust::item_extent(node),
                    _ => node.byte_range(),
                }),
                _ => {
                    if let Some(kind) = tag.strip_prefix("definition.") {
                        definition = Some((node, kind));
                    }
                }
            }
        }

        if let Some((node, kind)) = definition
            && let Some(name) = name
            && complete(node)
            && complete(name)
            && body.is_none_or(complete)
        {
            let declaration = match grammar.family {
                Family::Python => python_declaration(node, kind, name, header_end),
                Family::Rust => rust::declaration(node, kind, name, header_end),
                Family::JavaScript => {
                    javascript::declaration(content, node, kind, name, header_end)
                }
                Family::Go => go::declaration(content, node, kind, name, header_end),
            };
            declarations.extend(declaration.filter(|item| item.spans_are_valid(content)));
        }
    }

    declarations.sort_by_key(|declaration| declaration.extent.start);
    declarations.dedup();
    imports.sort_by_key(|range| range.start);
    imports.dedup();
    Some(Syntax {
        declarations,
        imports,
    })
}

fn python_declaration(
    node: Node<'_>,
    kind: &str,
    name: Node<'_>,
    header_end: Option<usize>,
) -> Option<Declaration> {
    let extent = node
        .parent()
        .filter(|parent| parent.kind() == "decorated_definition")
        .unwrap_or(node);
    if extent != node && !complete(extent) {
        return None;
    }
    let direct_class_member = extent
        .parent()
        .filter(|parent| parent.kind() == "block")
        .and_then(|block| block.parent())
        .is_some_and(|parent| parent.kind() == "class_definition");
    let kind = if kind == "function" && direct_class_member {
        "method"
    } else {
        kind
    };
    Some(Declaration {
        kind: kind.to_owned(),
        name: name.byte_range(),
        extent: extent.byte_range(),
        header: node.start_byte()..header_end.unwrap_or(node.end_byte()),
    })
}

fn complete(node: Node<'_>) -> bool {
    !node.has_error() && !node.is_missing() && node.start_byte() < node.end_byte()
}
