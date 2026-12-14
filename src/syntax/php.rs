use std::ops::Range;
use std::time::Instant;

use tree_sitter::{InputEdit, Language, Node, Tree};

use super::{Syntax, complete, deadline_reached, parse};

mod declarations;

pub(super) fn extract(
    language: &Language,
    content: &str,
    deadline: Option<Instant>,
) -> Option<Syntax> {
    declarations::extract(&parse_php(language, content, deadline)?, content, deadline)
}

pub(super) fn extract_matches(
    language: &Language,
    content: &str,
    names: impl Iterator<Item = (usize, Range<usize>)>,
    deadline: Option<Instant>,
) -> Option<Syntax> {
    declarations::extract_matches(
        &parse_php(language, content, deadline)?,
        content,
        names,
        deadline,
    )
}

fn parse_php(language: &Language, content: &str, deadline: Option<Instant>) -> Option<Tree> {
    let mut tree = parse(language, content, None, deadline)?;
    if let Some((masked, edits)) = mask_grouped_import_commas(tree.root_node(), content, deadline) {
        for edit in edits {
            tree.edit(&edit);
        }
        tree = parse(language, &masked, Some(&tree), deadline)?;
    }
    Some(tree)
}

fn mask_grouped_import_commas(
    root: Node<'_>,
    content: &str,
    deadline: Option<Instant>,
) -> Option<(String, Vec<InputEdit>)> {
    if !root.has_error() {
        return None;
    }
    let mut pending = vec![root];
    let mut repair = None;
    while let Some(node) = pending.pop() {
        if deadline_reached(deadline) {
            return None;
        }
        if node.kind() == "namespace_use_declaration" {
            if let Some(comma) = trailing_comma(node, content) {
                let (masked, edits) =
                    repair.get_or_insert_with(|| (content.to_owned(), Vec::new()));
                masked.replace_range(comma.byte_range(), " ");
                edits.push(InputEdit {
                    start_byte: comma.start_byte(),
                    old_end_byte: comma.end_byte(),
                    new_end_byte: comma.end_byte(),
                    start_position: comma.start_position(),
                    old_end_position: comma.end_position(),
                    new_end_position: comma.end_position(),
                });
            }
            continue;
        }
        let mut cursor = node.walk();
        pending.extend(node.children(&mut cursor).filter(Node::has_error));
    }
    repair
}

fn trailing_comma<'tree>(import: Node<'tree>, content: &str) -> Option<Node<'tree>> {
    let group = import.child_by_field_name("body")?;
    let close = group.child(group.child_count().checked_sub(1)?)?;
    if close.kind() != "}" || !complete(close) {
        return None;
    }
    let defect = previous_non_comment(close)?;
    let previous = previous_non_comment(defect)?;
    // The PHP grammar either flags the comma or inserts an empty final clause.
    let comma = match (defect.kind(), previous.kind()) {
        ("ERROR", "namespace_use_clause") => defect,
        ("namespace_use_clause", ",")
            if defect.byte_range().is_empty()
                && defect.child_count() == 1
                && defect
                    .child(0)
                    .is_some_and(|name| name.is_missing() && name.kind() == "name") =>
        {
            previous
        }
        _ => return None,
    };
    let (mut import_cursor, mut group_cursor) = (import.walk(), group.walk());
    (content.get(comma.byte_range()) == Some(",")
        && import
            .children(&mut import_cursor)
            .all(|child| child == group || complete_import_child(child))
        && group
            .children(&mut group_cursor)
            .all(|child| child == defect || complete_import_child(child)))
    .then_some(comma)
}

fn previous_non_comment(node: Node<'_>) -> Option<Node<'_>> {
    std::iter::successors(node.prev_sibling(), Node::prev_sibling)
        .find(|sibling| sibling.kind() != "comment")
}

fn complete_import_child(node: Node<'_>) -> bool {
    complete(node) && (!node.is_extra() || node.kind() == "comment")
}
