use std::collections::HashSet;
use std::time::Instant;

use tree_sitter::Node;

use super::{Declaration, Grammar, Syntax, complete, deadline_reached, parse};

/// The JavaScript grammar rejects `class` as a JSX attribute. Recover missing
/// declarations that are complete in a TSX parse of the original bytes.
pub(super) fn recover_jsx_class(content: &str, deadline: Option<Instant>, syntax: &mut Syntax) {
    let Some(tree) = parse(&Grammar::tsx_language(), content, None, deadline) else {
        return;
    };
    let root = tree.root_node();
    let mut names: HashSet<_> = syntax
        .declarations
        .iter()
        .map(|declaration| declaration.name.clone())
        .collect();
    let mut visited = HashSet::new();
    let mut recovered = Vec::new();
    for (start, text) in content.match_indices("class") {
        if deadline_reached(deadline) {
            return;
        }
        let span = start..start + text.len();
        let Some(name) = root.descendant_for_byte_range(span.start, span.end) else {
            continue;
        };
        let Some(attribute) = name.parent().filter(|attribute| {
            name.byte_range() == span
                && attribute.kind() == "jsx_attribute"
                && attribute.named_child(0) == Some(name)
                && complete(*attribute)
        }) else {
            continue;
        };
        // The enclosing nodes identify the affected declarations without
        // compiling a second query in a cold search.
        for node in std::iter::successors(attribute.parent(), Node::parent)
            .take_while(|node| visited.insert(node.id()))
        {
            if let Some(item) = enclosing_declaration(content, node)
                && item.spans_are_valid(content)
                && names.insert(item.name.clone())
            {
                recovered.push(item);
            }
        }
    }
    if !recovered.is_empty() {
        syntax.declarations.extend(recovered);
        syntax.declarations.sort_by_key(|item| item.extent.start);
    }
}

fn enclosing_declaration(source: &str, node: Node<'_>) -> Option<Declaration> {
    if !complete(node) {
        return None;
    }
    let name = if node.kind() == "assignment_expression" {
        commonjs_export_name(source, node)?
    } else {
        node.child_by_field_name("name")?
    };
    if !matches!(
        name.kind(),
        "identifier" | "type_identifier" | "property_identifier" | "private_property_identifier"
    ) {
        return None;
    }
    let (kind, boundary) = match node.kind() {
        "class_declaration" => ("class", body_opener(node)?),
        "function_declaration" | "generator_function_declaration" => {
            ("function", body_opener(node)?)
        }
        "method_definition" => ("method", body_opener(node)?),
        "assignment_expression" => (
            "function",
            callable_opener(node.child_by_field_name("right")?)?,
        ),
        "variable_declarator" | "public_field_definition" => {
            let field = node.kind() == "public_field_definition";
            let value = node.child_by_field_name("value")?;
            if value.kind() == "class" && !field {
                ("class", body_opener(value)?)
            } else {
                let kind = if field { "method" } else { "function" };
                (kind, callable_opener(value)?)
            }
        }
        _ => return None,
    };
    declaration(source, node, kind, name, Some(boundary.end_byte()))
}

fn commonjs_export_name<'tree>(source: &str, node: Node<'tree>) -> Option<Node<'tree>> {
    let statement = node.parent()?;
    if statement.kind() != "expression_statement" || statement.parent()?.kind() != "program" {
        return None;
    }
    let target = node.child_by_field_name("left")?;
    if target.kind() != "member_expression"
        || target.child_by_field_name("optional_chain").is_some()
    {
        return None;
    }
    let object = target.child_by_field_name("object")?;
    let qualifier = source.get(object.byte_range())?;
    // Match the same static CommonJS qualifiers as the JavaScript query.
    let is_exports = qualifier == "exports"
        || qualifier.split_once('.').is_some_and(|(module, exports)| {
            module.trim_end() == "module" && exports.trim_start() == "exports"
        });
    if !is_exports {
        return None;
    }
    target
        .child_by_field_name("property")
        .filter(|name| name.kind() == "property_identifier")
}

fn callable_opener(node: Node<'_>) -> Option<Node<'_>> {
    match node.kind() {
        "arrow_function" => {
            let mut cursor = node.walk();
            node.children(&mut cursor)
                .find(|token| token.kind() == "=>")
        }
        "function_expression" | "generator_function" => body_opener(node),
        _ => None,
    }
}

fn body_opener(node: Node<'_>) -> Option<Node<'_>> {
    node.child_by_field_name("body")?
        .child(0)
        .filter(|child| child.kind() == "{")
}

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
        role: None,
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
