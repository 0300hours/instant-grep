use std::fs::File;
use std::io::{self, Read};
use std::ops::{ControlFlow, Range};
use std::path::Path;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use tree_sitter::{
    Language, Node, ParseOptions, ParseState, Parser, Query, QueryCursor, QueryCursorOptions,
    QueryCursorState, StreamingIterator, Tree,
};

use crate::util::is_binary;

pub(crate) use self::grammar::{Family, Grammar};

pub(crate) mod cache;
pub(crate) mod commands;
mod go;
mod grammar;
mod javascript;
mod php;
mod rust;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Syntax {
    pub(crate) declarations: Vec<Declaration>,
    pub(crate) imports: Vec<Range<usize>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum DeclarationRole {
    Signature,
    Implementation,
}

/// Half-open byte spans in the exact source parsed by Tree-sitter.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Declaration {
    pub(crate) kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) role: Option<DeclarationRole>,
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
    extract_with_deadline(grammar, content, None)
}

pub(crate) fn extract_php_matches(
    grammar: &Grammar,
    content: &str,
    names: impl Iterator<Item = (usize, Range<usize>)>,
    deadline: Option<Instant>,
) -> Option<Syntax> {
    php::extract_matches(&grammar.language(), content, names, deadline)
}

pub(crate) fn extract_with_deadline(
    grammar: &Grammar,
    content: &str,
    deadline: Option<Instant>,
) -> Option<Syntax> {
    if deadline_reached(deadline) {
        return None;
    }
    if matches!(grammar.family, Family::Php) {
        return php::extract(&grammar.language(), content, deadline);
    }
    let (language, query) = grammar.compiled()?;
    let tree = parse(language, content, None, deadline)?;
    let mut syntax = query_syntax(grammar.family, query, &tree, content, deadline)?;
    if matches!(grammar.family, Family::JavaScript)
        && tree.root_node().has_error()
        && content.contains("class")
    {
        javascript::recover_jsx_class(content, deadline, &mut syntax);
    }
    Some(syntax)
}

fn deadline_reached(deadline: Option<Instant>) -> bool {
    deadline.is_some_and(|deadline| Instant::now() >= deadline)
}

fn parse_progress(deadline: Option<Instant>) -> ControlFlow<()> {
    if deadline_reached(deadline) {
        ControlFlow::Break(())
    } else {
        ControlFlow::Continue(())
    }
}

fn parse(
    language: &Language,
    content: &str,
    previous: Option<&Tree>,
    deadline: Option<Instant>,
) -> Option<Tree> {
    if deadline_reached(deadline) {
        return None;
    }
    let mut parser = Parser::new();
    parser.set_language(language).ok()?;
    let bytes = content.as_bytes();
    let mut progress = |_: &ParseState| parse_progress(deadline);
    let options = deadline.map(|_| ParseOptions::new().progress_callback(&mut progress));
    parser.parse_with_options(
        &mut |offset, _| bytes.get(offset..).unwrap_or_default(),
        previous,
        options,
    )
}

fn query_syntax(
    family: Family,
    query: &Query,
    tree: &Tree,
    content: &str,
    deadline: Option<Instant>,
) -> Option<Syntax> {
    let mut cursor = QueryCursor::new();
    let mut query_progress = |_: &QueryCursorState| parse_progress(deadline);
    let options = if deadline.is_some() {
        QueryCursorOptions::new().progress_callback(&mut query_progress)
    } else {
        QueryCursorOptions::new()
    };
    let mut matches =
        cursor.matches_with_options(query, tree.root_node(), content.as_bytes(), options);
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
                "import" if complete(node) => imports.push(match family {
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
            let declaration = match family {
                Family::Python => python_declaration(node, kind, name, header_end),
                Family::Rust => rust::declaration(node, kind, name, header_end),
                Family::JavaScript | Family::TypeScript => {
                    javascript::declaration(content, node, kind, name, header_end)
                }
                Family::Go => go::declaration(content, node, kind, name, header_end),
                Family::Php => None,
            };
            if let Some(mut item) = declaration.filter(|item| item.spans_are_valid(content)) {
                if matches!(family, Family::TypeScript) {
                    item.role = match node.kind() {
                        "function_signature" | "method_signature" | "abstract_method_signature" => {
                            Some(DeclarationRole::Signature)
                        }
                        _ if matches!(kind, "function" | "method") && body.is_some() => {
                            Some(DeclarationRole::Implementation)
                        }
                        _ => None,
                    };
                }
                declarations.push(item);
            }
        }
    }

    declarations.sort_by_key(|declaration| declaration.extent.start);
    declarations.dedup();
    imports.sort_by_key(|range| range.start);
    imports.dedup();
    (!deadline_reached(deadline)).then_some(Syntax {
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
        role: None,
        name: name.byte_range(),
        extent: extent.byte_range(),
        header: node.start_byte()..header_end.unwrap_or(node.end_byte()),
    })
}

fn complete(node: Node<'_>) -> bool {
    !node.has_error() && !node.is_missing() && node.start_byte() < node.end_byte()
}
