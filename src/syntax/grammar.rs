use std::path::Path;
use std::sync::OnceLock;

use sha2::{Digest, Sha256};
use tree_sitter::{Language, Query};

#[derive(Clone, Copy)]
pub(crate) enum Family {
    Python,
    Rust,
    JavaScript,
    TypeScript,
    Go,
    Php,
}

pub(crate) struct Grammar {
    pub(crate) family: Family,
    extensions: &'static [&'static str],
    language: fn() -> Language,
    query_source: Option<&'static str>,
    revision_tag: &'static [u8],
    compiled: OnceLock<Option<(Language, Query)>>,
    revision: OnceLock<[u8; 32]>,
}

static TSX: Grammar = Grammar::new(
    Family::TypeScript,
    &["tsx"],
    || tree_sitter_typescript::LANGUAGE_TSX.into(),
    Some(include_str!("typescript.scm")),
    b"syntax-cache-v2/tree-sitter-typescript-0.23.2/tsx\0",
);

static GRAMMARS: [Grammar; 6] = [
    Grammar::new(
        Family::Python,
        &["py", "pyi"],
        || tree_sitter_python::LANGUAGE.into(),
        Some(include_str!("python.scm")),
        b"syntax-cache-v2/tree-sitter-python-0.25.0\0",
    ),
    Grammar::new(
        Family::Rust,
        &["rs"],
        || tree_sitter_rust::LANGUAGE.into(),
        Some(include_str!("rust.scm")),
        b"syntax-cache-v1/tree-sitter-rust-0.24.2\0",
    ),
    Grammar::new(
        Family::TypeScript,
        &["ts", "mts", "cts"],
        || tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        Some(include_str!("typescript.scm")),
        b"syntax-cache-v2/tree-sitter-typescript-0.23.2/typescript\0",
    ),
    Grammar::new(
        Family::JavaScript,
        &["js", "jsx", "mjs", "cjs"],
        || tree_sitter_javascript::LANGUAGE.into(),
        Some(include_str!("javascript.scm")),
        b"syntax-cache-v4/tree-sitter-javascript-0.25.0\0",
    ),
    Grammar::new(
        Family::Go,
        &["go"],
        || tree_sitter_go::LANGUAGE.into(),
        Some(include_str!("go.scm")),
        b"syntax-cache-v1/tree-sitter-go-0.25.0\0",
    ),
    Grammar::new(
        Family::Php,
        &["php"],
        || tree_sitter_php::LANGUAGE_PHP.into(),
        None,
        b"syntax-cache-v4/tree-sitter-php-0.25.2\0",
    ),
];

impl Grammar {
    const fn new(
        family: Family,
        extensions: &'static [&'static str],
        language: fn() -> Language,
        query_source: Option<&'static str>,
        revision_tag: &'static [u8],
    ) -> Self {
        Self {
            family,
            extensions,
            language,
            query_source,
            revision_tag,
            compiled: OnceLock::new(),
            revision: OnceLock::new(),
        }
    }

    pub(crate) fn for_path(path: &Path) -> Option<&'static Self> {
        let extension = path.extension()?.to_str()?;
        GRAMMARS.iter().chain([&TSX]).find(|grammar| {
            grammar
                .extensions
                .iter()
                .any(|suffix| extension.eq_ignore_ascii_case(suffix))
        })
    }

    pub(super) fn tsx_language() -> Language {
        (TSX.language)()
    }

    pub(super) fn language(&self) -> Language {
        (self.language)()
    }

    pub(super) fn compiled(&self) -> Option<&(Language, Query)> {
        self.compiled
            .get_or_init(|| {
                let language = self.language();
                let query = Query::new(&language, self.query_source?).ok()?;
                Some((language, query))
            })
            .as_ref()
    }

    pub(super) fn revision(&self) -> [u8; 32] {
        // Cache hits need the revision without paying for query compilation.
        *self.revision.get_or_init(|| {
            let mut hash = Sha256::new();
            hash.update(self.revision_tag);
            if let Some(source) = self.query_source {
                hash.update(source.as_bytes());
            }
            if matches!(self.family, Family::JavaScript) {
                hash.update(TSX.revision_tag);
            }
            hash.finalize().into()
        })
    }
}
