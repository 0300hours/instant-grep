use tree_sitter::Node;

use super::{Declaration, complete};

/// Build ranges for declaration shapes shared by the JavaScript and TypeScript grammars.
pub(super) fn declaration(
    source: &str,
    node: Node<'_>,
    kind: &str,
    name: Node<'_>,
    header_end: Option<usize>,
) -> Option<Declaration> {
    let mut container = node;
    let mut decorator_end = last_decorator_end(node);
    while let Some(parent) = declaration_wrapper(container) {
        decorator_end = decorator_end.or_else(|| last_decorator_end(parent));
        container = parent;
    }

    let header_end = header_end.unwrap_or_else(|| container.end_byte());
    let header_start = match decorator_end {
        Some(end) => header_end - source.get(end..header_end)?.trim_start().len(),
        None => container.start_byte(),
    };
    Some(Declaration {
        kind: kind.to_owned(),
        name: name.byte_range(),
        extent: decorated_member_start(container)..container.end_byte(),
        header: header_start..header_end,
    })
}

fn declaration_wrapper(node: Node<'_>) -> Option<Node<'_>> {
    let parent = node.parent()?;
    let applies = match parent.kind() {
        "export_statement" => parent.child_by_field_name("declaration") == Some(node),
        "ambient_declaration" => true,
        "lexical_declaration" | "variable_declaration" if node.kind() == "variable_declarator" => {
            let mut cursor = parent.walk();
            parent
                .named_children(&mut cursor)
                .filter(|child| child.kind() == "variable_declarator")
                .count()
                == 1
        }
        _ => false,
    };
    (applies && complete(parent)).then_some(parent)
}

fn last_decorator_end(node: Node<'_>) -> Option<usize> {
    let mut cursor = node.walk();
    node.children_by_field_name("decorator", &mut cursor)
        .last()
        .map(|decorator| decorator.end_byte())
}

fn decorated_member_start(node: Node<'_>) -> usize {
    let mut start = node.start_byte();
    if node.kind() == "method_definition"
        && node
            .parent()
            .is_some_and(|parent| parent.kind() == "class_body")
    {
        // The grammar places decorators for methods among the class body's children.
        let mut previous = node.prev_sibling();
        while let Some(sibling) = previous {
            if sibling.kind() == "decorator" && complete(sibling) {
                start = sibling.start_byte();
            } else if !sibling.is_extra() {
                break;
            }
            previous = sibling.prev_sibling();
        }
    }
    start
}
