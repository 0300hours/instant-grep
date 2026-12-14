use crate::search::matcher::{FileMatches, LineMatch};
use crate::syntax::Family;

pub(super) fn declaration_hint(file: &FileMatches, family: Family) -> bool {
    file.matches.iter().any(|line| {
        let content = line.line.trim_ascii_start();
        let name = match family {
            Family::Python => python_declaration_name(content),
            Family::Rust => rust_declaration_name(content),
            Family::TypeScript => return javascript_declaration_hint(line, content, false),
            Family::JavaScript => return javascript_declaration_hint(line, content, true),
            Family::Go => return go_declaration_hint(line, content),
            Family::Php => return php_declaration_hint(line, content),
        };
        name.and_then(|name| after_matched_name(line, name))
            .is_some()
    })
}

fn python_declaration_name(content: &[u8]) -> Option<&[u8]> {
    if let Some(after_async) = after_keyword(content, b"async") {
        after_keyword(after_async, b"def")
    } else {
        after_any_keyword(content, &[b"def", b"class", b"type"])
    }
}

fn rust_declaration_name(content: &[u8]) -> Option<&[u8]> {
    let mut content = content;
    if let Some(public) = content.strip_prefix(b"pub").filter(|rest| {
        rest.first()
            .is_some_and(|byte| *byte == b'(' || byte.is_ascii_whitespace())
    }) {
        content = public.trim_ascii_start();
        if let Some(restriction) = content.strip_prefix(b"(") {
            content = restriction
                .splitn(2, |byte| *byte == b')')
                .nth(1)?
                .trim_ascii_start();
        }
    }
    let item = content;
    content = after_modifiers(
        content,
        &[b"async", b"const", b"unsafe", b"safe", b"default", b"auto"],
    );
    if let Some(external) = after_keyword(content, b"extern") {
        content = if let Some(abi) = external.strip_prefix(b"\"") {
            abi.splitn(2, |byte| *byte == b'"')
                .nth(1)?
                .trim_ascii_start()
        } else {
            external
        };
    }
    after_any_keyword(
        content,
        &[
            b"fn", b"struct", b"trait", b"enum", b"union", b"type", b"mod",
        ],
    )
    .or_else(|| {
        let name = after_any_keyword(item, &[b"const", b"static"])?;
        Some(after_keyword(name, b"mut").unwrap_or(name))
    })
    .or_else(|| {
        item.strip_prefix(b"macro_rules")?
            .trim_ascii_start()
            .strip_prefix(b"!")
            .map(<[u8]>::trim_ascii_start)
    })
}

fn javascript_declaration_hint(line: &LineMatch, content: &[u8], javascript: bool) -> bool {
    let declaration = after_modifiers(
        content,
        &[
            b"export",
            b"default",
            b"declare",
            b"abstract",
            b"async",
            b"static",
            b"public",
            b"private",
            b"protected",
            b"override",
            b"readonly",
            b"get",
            b"set",
        ],
    );
    let function =
        after_keyword(declaration, b"function").or_else(|| declaration.strip_prefix(b"function*"));
    if let Some(name) = function {
        let name = name.strip_prefix(b"*").unwrap_or(name).trim_ascii_start();
        return after_matched_name(line, name).is_some();
    }
    let exported = if javascript {
        commonjs_export_name(declaration)
    } else {
        None
    };
    if exported.is_none()
        && let Some(name) = after_any_keyword(
            declaration,
            &[
                b"class",
                b"interface",
                b"type",
                b"enum",
                b"namespace",
                b"module",
                b"const enum",
            ],
        )
    {
        return after_matched_name(line, name).is_some();
    }

    let binding = after_any_keyword(declaration, &[b"const", b"let", b"var"]);
    let Some(tail) = after_matched_name(line, binding.or(exported).unwrap_or(declaration)) else {
        return false;
    };
    let tail = tail.trim_ascii_start();
    if tail.starts_with(b"=") || tail.starts_with(b":") {
        return tail
            .splitn(2, |byte| *byte == b'=')
            .nth(1)
            .is_some_and(|value| {
                let value = value.trim_ascii_start();
                let value = after_keyword(value, b"async").unwrap_or(value);
                value.starts_with(b"function")
                    || value.starts_with(b"(")
                    || value.starts_with(b"<")
                    || value.windows(2).any(|pair| pair == b"=>")
                    || (binding.is_some()
                        && value.strip_prefix(b"class").is_some_and(|rest| {
                            rest.first().is_some_and(|byte| {
                                matches!(byte, b'{' | b'<') || byte.is_ascii_whitespace()
                            })
                        }))
            });
    }
    if binding.is_some() || exported.is_some() {
        return false;
    }
    let tail = tail.strip_prefix(b"?").unwrap_or(tail).trim_ascii_start();
    let tail = if let Some(generic) = tail.strip_prefix(b"<") {
        let Some(rest) = generic.splitn(2, |byte| *byte == b'>').nth(1) else {
            return false;
        };
        rest.trim_ascii_start()
    } else {
        tail
    };
    // A colon or body after the parameters suggests a method. Modifier-led
    // methods can also place their closing parenthesis on a later line.
    tail.strip_prefix(b"(").is_some_and(|parameters| {
        parameters
            .splitn(2, |byte| *byte == b')')
            .nth(1)
            .map_or(declaration.len() != content.len(), |after| {
                matches!(after.trim_ascii_start().first(), Some(b':' | b'{'))
            })
    })
}

fn commonjs_export_name(content: &[u8]) -> Option<&[u8]> {
    fn after_dot(content: &[u8]) -> Option<&[u8]> {
        Some(
            content
                .trim_ascii_start()
                .strip_prefix(b".")?
                .trim_ascii_start(),
        )
    }
    let content = content
        .strip_prefix(b"module")
        .and_then(after_dot)
        .unwrap_or(content);
    after_dot(content.strip_prefix(b"exports")?)
}

fn go_declaration_hint(line: &LineMatch, content: &[u8]) -> bool {
    if let Some(name) = after_go_declaration_keyword(content, b"func") {
        let name = if name.starts_with(b"(") {
            let Some(after_receiver) = after_delimiters(name, b'(', b')') else {
                return false;
            };
            after_receiver
        } else {
            name
        };
        return after_matched_name(line, name)
            .is_some_and(|tail| matches!(tail.trim_ascii_start().first(), Some(b'(' | b'[')));
    }
    if let Some(name) = after_go_declaration_keyword(content, b"type") {
        let name = name.strip_prefix(b"(").unwrap_or(name).trim_ascii_start();
        return after_matched_name(line, name).is_some_and(|tail| {
            tail.first().is_some_and(|byte| {
                byte.is_ascii_whitespace() || matches!(byte, b'[' | b'=' | b'*' | b'(' | b'<')
            })
        });
    }

    let Some(tail) = after_matched_name(line, content) else {
        return false;
    };
    let tail = tail.trim_ascii_start();
    // Without the `type` keyword, a grouped scalar or alias spec can resemble
    // a field or assignment. Only prioritize distinctive composite shapes.
    let type_spec = after_delimiters(tail, b'[', b']').unwrap_or(tail);
    if [b"struct".as_slice(), b"interface"].iter().any(|keyword| {
        type_spec
            .strip_prefix(*keyword)
            .is_some_and(|rest| rest.trim_ascii_start().starts_with(b"{"))
    }) {
        return true;
    }
    // An interface method with no result can look identical to a call.
    let Some(result) = after_delimiters(tail, b'(', b')') else {
        return false;
    };
    let result = result
        .strip_prefix(b"(")
        .unwrap_or(result)
        .trim_ascii_start();
    let named = result.strip_prefix(b"*").unwrap_or(result);
    named
        .first()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || *byte == b'_' || !byte.is_ascii())
        || result.starts_with(b"[]")
        || result.starts_with(b"<-chan")
}

fn after_go_declaration_keyword<'a>(line: &'a [u8], keyword: &[u8]) -> Option<&'a [u8]> {
    after_keyword(line, keyword).or_else(|| {
        line.strip_prefix(keyword)
            .filter(|rest| rest.starts_with(b"("))
    })
}

fn php_declaration_hint(line: &LineMatch, content: &[u8]) -> bool {
    const MODIFIERS: &[&[u8]] = &[
        b"public",
        b"protected",
        b"private",
        b"static",
        b"abstract",
        b"final",
        b"readonly",
    ];
    const DECLARATIONS: &[&[u8]] = &[
        b"function",
        b"class",
        b"interface",
        b"trait",
        b"enum",
        b"case",
        b"namespace",
    ];
    let mut content = content
        .split_at_checked(b"<?php".len())
        .filter(|(tag, rest)| {
            tag.eq_ignore_ascii_case(b"<?php") && rest.first().is_some_and(u8::is_ascii_whitespace)
        })
        .map_or(content, |(_, rest)| rest.trim_ascii_start());
    while let Some(attribute) = content.strip_prefix(b"#") {
        let Some(rest) = after_delimiters(attribute, b'[', b']') else {
            return false;
        };
        content = rest;
    }

    while let Some(end) = content
        .iter()
        .position(|byte| byte.is_ascii_whitespace() || *byte == b'&')
    {
        let (keyword, rest) = content.split_at(end);
        let rest = rest.trim_ascii_start();
        if MODIFIERS
            .iter()
            .any(|word| keyword.eq_ignore_ascii_case(word))
        {
            content = rest;
            continue;
        }
        if !DECLARATIONS
            .iter()
            .any(|word| keyword.eq_ignore_ascii_case(word))
        {
            return false;
        }
        let name = if keyword.eq_ignore_ascii_case(b"function") {
            rest.strip_prefix(b"&").unwrap_or(rest).trim_ascii_start()
        } else {
            rest
        };
        return after_matched_name(line, name).is_some_and(|tail| {
            tail.first().is_none_or(|byte| {
                byte.is_ascii() && !byte.is_ascii_alphanumeric() && !matches!(byte, b'_' | b'\\')
            }) && (!keyword.eq_ignore_ascii_case(b"case")
                || matches!(tail.trim_ascii_start().first(), Some(b'=' | b';')))
        });
    }
    false
}

fn after_delimiters(line: &[u8], open: u8, close: u8) -> Option<&[u8]> {
    if line.first() != Some(&open) {
        return None;
    }
    let mut depth = 0;
    for (i, &byte) in line.iter().enumerate() {
        if byte == open {
            depth += 1;
        } else if byte == close {
            depth -= 1;
            if depth == 0 {
                return Some(line[i + 1..].trim_ascii_start());
            }
        } else if matches!(byte, b'\'' | b'"' | b'`') {
            return None;
        }
    }
    None
}

fn after_matched_name<'a>(line: &'a LineMatch, name: &[u8]) -> Option<&'a [u8]> {
    let start = line.line.len() - name.len();
    let index = line
        .match_ranges
        .binary_search_by_key(&start, |range| range.start)
        .ok()?;
    line.line.get(line.match_ranges[index].end..)
}

fn after_modifiers<'a>(mut line: &'a [u8], keywords: &[&[u8]]) -> &'a [u8] {
    while let Some(rest) = after_any_keyword(line, keywords) {
        line = rest;
    }
    line
}

fn after_any_keyword<'a>(line: &'a [u8], keywords: &[&[u8]]) -> Option<&'a [u8]> {
    keywords
        .iter()
        .find_map(|keyword| after_keyword(line, keyword))
}

fn after_keyword<'a>(line: &'a [u8], keyword: &[u8]) -> Option<&'a [u8]> {
    let rest = line.strip_prefix(keyword)?;
    rest.first()
        .is_some_and(u8::is_ascii_whitespace)
        .then(|| rest.trim_ascii_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prioritizes_likely_declarations_by_grammar() {
        for (family, text, expected) in [
            (Family::Python, "    async\tdef target(): pass", true),
            (Family::Python, "# def target(): pass", false),
            (Family::Rust, "pub(crate) const fn target() {}", true),
            (Family::Rust, "pub(in crate::api) struct target;", true),
            (Family::Rust, "unsafe extern \"C\" fn target() {}", true),
            (Family::Rust, "pub const target: usize = 1;", true),
            (
                Family::Rust,
                "pub(in crate::api) static mut target: usize = 1;",
                true,
            ),
            (Family::Rust, "macro_rules! target { () => {} }", true),
            (Family::Rust, "target!();", false),
            (Family::Rust, "let target = value;", false),
            (
                Family::TypeScript,
                "export default async function* target() {}",
                true,
            ),
            (
                Family::TypeScript,
                "export declare interface target {}",
                true,
            ),
            (
                Family::TypeScript,
                "export const target: Loader = async (path) => read(path)",
                true,
            ),
            (
                Family::TypeScript,
                "public override target<T>(key: T): T { return key }",
                true,
            ),
            (Family::TypeScript, "target(x);", false),
            (Family::TypeScript, "// export function target() {}", false),
            (Family::JavaScript, "export function target() {}", true),
            (Family::JavaScript, "const target = () => <div/>;", true),
            (Family::JavaScript, "const target = class {};", true),
            (
                Family::JavaScript,
                "module . exports . target = async (value) => value;",
                true,
            ),
            (Family::JavaScript, "exports.target = function() {};", true),
            (Family::JavaScript, "module.exports.target();", false),
            (Family::JavaScript, "obj.target = () => {};", false),
            (Family::JavaScript, "target(value);", false),
            (Family::TypeScript, "const target = class {};", true),
            (Family::TypeScript, "const target = class<T> {};", true),
            (Family::TypeScript, "const target = classroom;", false),
            (
                Family::TypeScript,
                "module.exports.target = () => {};",
                false,
            ),
            (Family::Go, "func target() {}", true),
            (Family::Go, "func target[T any](value T) T {", true),
            (Family::Go, "func (r *Reader[T]) target() error {", true),
            (Family::Go, "func(target Reader) {", false),
            (Family::Go, "func targeting() {}", false),
            (Family::Go, "type target = Existing", true),
            (Family::Go, "type (target int)", true),
            (Family::Go, "type targeting int", false),
            (Family::Go, "    target[T ~[]byte] struct {", true),
            (Family::Go, "    target interface {", true),
            (Family::Go, "    target(callback func(int)) error", true),
            (Family::Go, "    target([]byte) (int, error)", true),
            (Family::Go, "    target() *Result", true),
            (
                Family::Go,
                "    target() // ambiguous call or method",
                false,
            ),
            (
                Family::Go,
                "    target string // ambiguous field or type",
                false,
            ),
            (Family::Go, "    target = Existing", false),
            (Family::Go, "    target() * amount", false),
            (Family::Go, "    reader.target(buffer)", false),
            (Family::Go, "    target()[0]", false),
            (Family::Go, "    target(2)", false),
            (Family::Php, "<?PHP FUNCTION&target() {}", true),
            (
                Family::Php,
                "#[Hook] PUBLIC STATIC function & target() {}",
                true,
            ),
            (
                Family::Php,
                "    abstract protected function target(): int;",
                true,
            ),
            (Family::Php, "    readonly class target {}", true),
            (Family::Php, "    case target = 'value';", true),
            (Family::Php, "    case target:", false),
            (Family::Php, "    function targeting()", false),
            (Family::Php, "    namespace target\\Other;", false),
            (Family::Php, "    # function target() {}", false),
            (Family::Php, "    $reader->target();", false),
        ] {
            let match_ranges = text
                .match_indices("target")
                .map(|(start, name)| start..start + name.len())
                .collect();
            let file = FileMatches {
                path: "example".into(),
                matches: vec![LineMatch {
                    line_number: 1,
                    line: text.as_bytes().to_vec(),
                    match_ranges,
                    is_context: false,
                }],
                match_count: 1,
            };
            assert_eq!(declaration_hint(&file, family), expected, "{text}");
        }
    }
}
