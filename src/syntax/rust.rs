use std::ops::Range;

use tree_sitter::Node;

use super::{Declaration, complete};

pub(super) fn declaration(
    node: Node<'_>,
    kind: &str,
    name: Node<'_>,
    header_end: Option<usize>,
) -> Option<Declaration> {
    let kind = if kind == "function" && is_impl_or_trait_member(node) {
        "method"
    } else {
        kind
    };
    Some(Declaration {
        kind: kind.to_owned(),
        role: None,
        name: name.byte_range(),
        extent: item_extent(node),
        header: node.start_byte()..header_end?,
    })
}

fn is_impl_or_trait_member(node: Node<'_>) -> bool {
    node.parent()
        .filter(|parent| parent.kind() == "declaration_list")
        .and_then(|list| list.parent())
        .is_some_and(|parent| matches!(parent.kind(), "impl_item" | "trait_item"))
}

pub(super) fn item_extent(node: Node<'_>) -> Range<usize> {
    // Rust's grammar represents outer attributes as siblings of their item.
    let mut start = node.start_byte();
    let mut previous = node.prev_named_sibling();
    while let Some(sibling) = previous {
        match sibling.kind() {
            "attribute_item" if complete(sibling) => start = sibling.start_byte(),
            "line_comment" | "block_comment" => {}
            _ => break,
        }
        previous = sibling.prev_named_sibling();
    }
    start..node.end_byte()
}
