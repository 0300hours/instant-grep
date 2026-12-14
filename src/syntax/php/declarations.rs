use std::ops::Range;
use std::time::Instant;

use tree_sitter::{Node, Point, Tree};

use super::super::{Declaration, DeclarationRole, Syntax, complete, deadline_reached};

pub(super) fn extract(tree: &Tree, content: &str, deadline: Option<Instant>) -> Option<Syntax> {
    let mut syntax = Syntax {
        declarations: Vec::new(),
        imports: Vec::new(),
    };
    let mut cursor = tree.walk();
    loop {
        if deadline_reached(deadline) {
            return None;
        }
        let node = cursor.node();
        match node.kind() {
            "namespace_use_declaration" if complete(node) => syntax.imports.push(node.byte_range()),
            kind => {
                if let Some(declaration) = capture(node, kind, content, |_| true)
                    .filter(|declaration| declaration.spans_are_valid(content))
                {
                    syntax.declarations.push(declaration);
                }
            }
        }

        // Visit descendants of malformed ancestors to keep complete declarations.
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                return finish(syntax, deadline);
            }
        }
    }
}

pub(super) fn extract_matches(
    tree: &Tree,
    content: &str,
    names: impl Iterator<Item = (usize, Range<usize>)>,
    deadline: Option<Instant>,
) -> Option<Syntax> {
    let mut syntax = Syntax {
        declarations: Vec::new(),
        imports: Vec::new(),
    };
    let root = tree.root_node();
    let mut cursor = root.walk();
    for (line, span) in names {
        let Some(row) = line.checked_sub(1) else {
            continue;
        };
        let start = Point::new(row, span.start);
        cursor.reset(root);
        loop {
            if deadline_reached(deadline) {
                return None;
            }
            let node = cursor.node();
            if node.start_position() > start || node.end_position() <= start {
                break;
            }
            // Every declaration that owns the matched name is on this path.
            // Compare byte lengths to support names that span multiple lines.
            let matches_name = |name: &Node<'_>| {
                name.start_position() == start && name.byte_range().len() == span.len()
            };
            if let Some(declaration) = capture(node, node.kind(), content, matches_name)
                .filter(|declaration| declaration.spans_are_valid(content))
            {
                syntax.declarations.push(declaration);
            }
            if cursor.goto_first_child_for_point(start).is_none() {
                break;
            }
        }
    }
    finish(syntax, deadline)
}

fn finish(mut syntax: Syntax, deadline: Option<Instant>) -> Option<Syntax> {
    // Grouped properties and constants share an extent.
    syntax
        .declarations
        .sort_by_key(|declaration| (declaration.extent.start, declaration.name.start));
    syntax.declarations.dedup();
    (!deadline_reached(deadline)).then_some(syntax)
}

fn capture<'tree>(
    node: Node<'tree>,
    node_kind: &str,
    content: &str,
    matches_name: impl Fn(&Node<'tree>) -> bool,
) -> Option<Declaration> {
    let (kind, body_kind) = match node_kind {
        "function_definition" => ("function", Some("compound_statement")),
        "method_declaration" => ("method", Some("compound_statement")),
        "namespace_definition" => ("namespace", Some("compound_statement")),
        "class_declaration" => ("class", Some("declaration_list")),
        "interface_declaration" => ("interface", Some("declaration_list")),
        "trait_declaration" => ("trait", Some("declaration_list")),
        "enum_declaration" => ("enum", Some("enum_declaration_list")),
        "enum_case" => ("enum_case", None),
        "const_element" => {
            let group = node
                .parent()
                .filter(|node| node.kind() == "const_declaration")?;
            let name = node
                .named_child(0)
                .filter(|name| name.kind() == "name" && matches_name(name))?;
            return declaration(group, "const", name, group.end_byte(), None);
        }
        "property_element" => {
            let group = node
                .parent()
                .filter(|node| node.kind() == "property_declaration")?;
            let name = property_name(node).filter(matches_name)?;
            return declaration(group, "property", name, group.end_byte(), None);
        }
        "property_promotion_parameter" => {
            let name = property_name(node).filter(matches_name)?;
            // The grammar also accepts visibility modifiers on other parameter lists.
            let constructor = node
                .parent()
                .filter(|parent| parent.kind() == "formal_parameters")?
                .parent()
                .filter(|parent| parent.kind() == "method_declaration")?;
            let method_name = constructor.child_by_field_name("name")?;
            if constructor.child_by_field_name("body").is_none()
                || !content
                    .get(method_name.byte_range())?
                    .eq_ignore_ascii_case("__construct")
            {
                return None;
            }
            return declaration(node, "property", name, node.end_byte(), None);
        }
        _ => return None,
    };

    let name_kind = if kind == "namespace" {
        "namespace_name"
    } else {
        "name"
    };
    let name = node
        .child_by_field_name("name")
        .filter(|name| name.kind() == name_kind && matches_name(name))?;
    let body = node.child_by_field_name("body");
    let header_end = match body {
        Some(body) if Some(body.kind()) == body_kind && complete(body) => {
            child_of_kind(body, "{")?.end_byte()
        }
        None if matches!(kind, "namespace" | "method" | "enum_case") => node.end_byte(),
        _ => return None,
    };
    let role = match (kind, body) {
        ("method", Some(_)) => Some(DeclarationRole::Implementation),
        ("method", None) => Some(DeclarationRole::Signature),
        _ => None,
    };
    declaration(node, kind, name, header_end, role)
}

fn property_name(node: Node<'_>) -> Option<Node<'_>> {
    let variable = node.child_by_field_name("name")?;
    let variable = match variable.kind() {
        "variable_name" => variable,
        "by_ref" => child_of_kind(variable, "variable_name")?,
        _ => return None,
    };
    child_of_kind(variable, "name")
}

fn declaration(
    node: Node<'_>,
    kind: &str,
    name: Node<'_>,
    header_end: usize,
    role: Option<DeclarationRole>,
) -> Option<Declaration> {
    (complete(node) && complete(name)).then(|| Declaration {
        kind: kind.to_owned(),
        role,
        name: name.byte_range(),
        extent: node.byte_range(),
        header: node.start_byte()..header_end,
    })
}

fn child_of_kind<'tree>(node: Node<'tree>, kind: &str) -> Option<Node<'tree>> {
    let mut cursor = node.walk();
    node.children(&mut cursor)
        .find(|child| child.kind() == kind)
}
