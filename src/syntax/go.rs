use tree_sitter::Node;

use super::Declaration;

pub(super) fn declaration(
    source: &str,
    node: Node<'_>,
    kind: &str,
    name: Node<'_>,
    header_end: Option<usize>,
) -> Option<Declaration> {
    if source.get(name.byte_range())? == "_" {
        return None;
    }
    if node.kind() == "method_elem" && !belongs_to_named_interface(node) {
        return None;
    }

    let mut kind = kind;
    let mut start = node.start_byte();
    let mut end = header_end.unwrap_or(node.end_byte());
    if matches!(kind, "type" | "type_alias") {
        // In a group, each spec owns only its own lines, even in a broken group.
        if let Some(parent) = node.parent()
            && parent.kind() == "type_declaration"
            && child_of_kind(parent, "(").is_none()
        {
            start = parent.start_byte();
        }

        let mut target = node.child_by_field_name("type")?;
        while target.kind() == "parenthesized_type" {
            let mut cursor = target.walk();
            target = target
                .named_children(&mut cursor)
                .find(|child| child.kind() != "comment")?;
        }
        let composite = match target.kind() {
            "struct_type" => Some(("struct", child_of_kind(target, "field_declaration_list")?)),
            "interface_type" => Some(("interface", target)),
            _ => None,
        };
        if let Some((type_kind, container)) = composite {
            if kind == "type" {
                kind = type_kind;
            }
            end = child_of_kind(container, "{")?.end_byte();
        }
    }

    Some(Declaration {
        kind: kind.to_owned(),
        role: None,
        name: name.byte_range(),
        extent: start..node.end_byte(),
        header: start..end,
    })
}

fn child_of_kind<'tree>(node: Node<'tree>, kind: &str) -> Option<Node<'tree>> {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .find(|child| child.kind() == kind)
}

fn belongs_to_named_interface(node: Node<'_>) -> bool {
    let Some(mut parent) = node.parent().and_then(|interface| interface.parent()) else {
        return false;
    };
    while parent.kind() == "parenthesized_type" {
        let Some(next) = parent.parent() else {
            return false;
        };
        parent = next;
    }
    matches!(parent.kind(), "type_spec" | "type_alias")
}
