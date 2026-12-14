use std::fs;

use serde_json::{Value, json};
use tempfile::TempDir;

#[path = "support/syntax.rs"]
mod syntax;

use syntax::{
    command, ig_syntax as ig, ig_syntax_with_local_state, json_value, names_and_kinds,
    numbered_lines,
};

#[test]
fn php_syntax_handles_templates_imports_and_precise_declaration_ranges() {
    let root = TempDir::new().unwrap();
    let source = r#"<div>function HtmlDecoy() {}</div>
<?php
namespace App\Jobs;
use Vendor\Tools\{
    Loader as Worker,
    Helper
};
interface Handler {
    public function process(string $job): void;
}
trait Shared {
    public function log(): void {}
}
enum Mode: string {
    case Ready = 'ready';
}
#[Task]
final class Récord implements Handler {
    use Shared;
    #[Route('/queue')]
    public function process(
        string $job,
    ): void {
        handle($job);
    }
}
function &handle(string $input): string { return $input; }
?>
<div>class FooterDecoy {}</div>
"#;
    fs::write(
        root.path().join("template.php"),
        source.replace('\n', "\r\n"),
    )
    .unwrap();

    let symbols = ig(root.path(), &["symbols", "template.php"]);
    assert_eq!(
        names_and_kinds(&symbols),
        [
            ("App\\Jobs", "namespace"),
            ("Handler", "interface"),
            ("process", "method"),
            ("Shared", "trait"),
            ("log", "method"),
            ("Mode", "enum"),
            ("Ready", "enum_case"),
            ("Récord", "class"),
            ("process", "method"),
            ("handle", "function"),
        ]
    );
    assert_eq!(
        symbols[7]["name_range"],
        json!({"line": 18, "start_byte_column": 13, "end_byte_column": 20})
    );
    assert_eq!(
        symbols[7]["definition_range"],
        json!({"start_line": 17, "end_line": 26})
    );
    assert_eq!(
        symbols[8]["definition_range"],
        json!({"start_line": 20, "end_line": 25})
    );
    assert_eq!(
        symbols[8]["symbol"],
        "#[Route('/queue')] public function process( string $job, ): void {"
    );
    assert_eq!(
        symbols[9]["symbol"],
        "function &handle(string $input): string {"
    );

    let signatures = ig(root.path(), &["read", "template.php", "-s"]);
    assert_eq!(
        numbered_lines(&signatures),
        [
            (3, "namespace App\\Jobs;"),
            (4, "use Vendor\\Tools\\{"),
            (5, "    Loader as Worker,"),
            (6, "    Helper"),
            (7, "};"),
            (8, "interface Handler {"),
            (9, "    public function process(string $job): void;"),
            (11, "trait Shared {"),
            (12, "    public function log(): void {"),
            (14, "enum Mode: string {"),
            (15, "    case Ready = 'ready';"),
            (17, "#[Task]"),
            (18, "final class Récord implements Handler {"),
            (20, "    #[Route('/queue')]"),
            (21, "    public function process("),
            (22, "        string $job,"),
            (23, "    ): void {"),
            (27, "function &handle(string $input): string {"),
        ]
    );

    let context = ig(root.path(), &["context", "template.php", "24"]);
    assert_eq!(context[0]["start"], 20);
    assert_eq!(context[0]["end"], 25);
    assert_eq!(
        numbered_lines(context[0]["lines"].as_array().unwrap()),
        [
            (20, "    #[Route('/queue')]"),
            (21, "    public function process("),
            (22, "        string $job,"),
            (23, "    ): void {"),
            (24, "        handle($job);"),
            (25, "    }"),
        ]
    );
}

#[test]
fn php_syntax_preserves_grouped_imports_with_trailing_commas_across_cache_refresh() {
    const PREVIOUS_REVISION: [u8; 32] = [
        105, 201, 198, 16, 235, 87, 136, 208, 171, 188, 100, 154, 93, 31, 244, 144, 119, 195, 37,
        98, 113, 73, 193, 74, 1, 214, 213, 100, 50, 75, 68, 122,
    ];
    let project = TempDir::new().unwrap();
    let root = project.path();
    let source = r#"<?php
namespace App\Jobs {
    use Vendor\Simple;
    use Vendor\One\{Single,};
    use Vendor\Types\{Alpha, Beta as B,};
    use Vendor\Tools\{
        Loader as Worker,
        Helper, // Keep this comment.
    };
    use Vendor\Mixed\{Thing, function helper, const DEFAULT_LIMIT,};
    function run(): void {}
}
namespace App\Broken {
    use Vendor\Broken\{Bad,,};
    use Vendor\MissingAlias\{Bad as,};
    function kept(): void {}
}
"#;
    fs::write(root.join("composer.json"), "{}").unwrap();
    fs::write(root.join("imports.php"), source).unwrap();

    let read = || ig_syntax_with_local_state(root, &["read", "imports.php", "-s"]);
    let watch_once = || {
        json_value(
            command(root, ".ig")
                .env("IG_LOCAL_INDEX", "1")
                .env("IG_SEMANTIC", "0")
                .args(["watch", ".", "--once", "--syntax-cache", "--json"]),
        )
    };
    let expected = [
        (2, r"namespace App\Jobs {"),
        (3, r"    use Vendor\Simple;"),
        (4, r"    use Vendor\One\{Single,};"),
        (5, r"    use Vendor\Types\{Alpha, Beta as B,};"),
        (6, r"    use Vendor\Tools\{"),
        (7, "        Loader as Worker,"),
        (8, "        Helper, // Keep this comment."),
        (9, "    };"),
        (
            10,
            r"    use Vendor\Mixed\{Thing, function helper, const DEFAULT_LIMIT,};",
        ),
        (11, "    function run(): void {"),
        (16, "    function kept(): void {"),
    ];
    assert_eq!(numbered_lines(&read()), expected);
    let symbols = ig_syntax_with_local_state(root, &["symbols", "imports.php"]);
    assert_eq!(symbols[0]["name"], r"App\Jobs");
    assert_eq!(
        symbols[0]["definition_range"],
        json!({"start_line":2,"end_line":12})
    );
    assert_eq!(watch_once()["syntax"]["updated"], 1);
    assert_eq!(numbered_lines(&read()), expected);

    let entry = fs::read_dir(root.join(".ig/syntax"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let current = fs::read(&entry).unwrap();
    let mut stale: Value = serde_json::from_slice(&current).unwrap();
    assert_ne!(stale["revision"], json!(PREVIOUS_REVISION));
    stale["revision"] = json!(PREVIOUS_REVISION);
    // The previous extractor omitted the grouped imports and their namespace.
    stale["syntax"]["imports"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    stale["syntax"]["declarations"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    let stale = serde_json::to_vec(&stale).unwrap();
    fs::write(&entry, &stale).unwrap();

    assert_eq!(numbered_lines(&read()), expected);
    assert_eq!(fs::read(&entry).unwrap(), stale);
    let refreshed = watch_once();
    assert_eq!(refreshed["mode"], "unchanged");
    assert_eq!(
        refreshed["syntax"],
        json!({"updated":1,"removed":0,"skipped":0})
    );
    assert_eq!(fs::read(&entry).unwrap(), current);
}

#[test]
fn php_syntax_shares_grouped_declaration_ranges_without_repeating_headers() {
    let root = TempDir::new().unwrap();
    let source = r#"<?php
namespace App\Config {
    final class Settings {
        public const int DEFAULT_PORT = FALLBACK_PORT, TLS_PORT = 443;
        private string $host = 'localhost', $scheme = 'https';
    }
}
"#;
    fs::write(root.path().join("settings.php"), source).unwrap();

    let symbols = ig(root.path(), &["symbols", "settings.php"]);
    assert_eq!(
        names_and_kinds(&symbols),
        [
            ("App\\Config", "namespace"),
            ("Settings", "class"),
            ("DEFAULT_PORT", "const"),
            ("TLS_PORT", "const"),
            ("host", "property"),
            ("scheme", "property"),
        ]
    );
    assert_eq!(
        symbols[0]["definition_range"],
        json!({"start_line": 2, "end_line": 7})
    );
    assert_eq!(
        symbols[5]["name_range"],
        json!({"line": 5, "start_byte_column": 46, "end_byte_column": 52})
    );
    assert_eq!(
        numbered_lines(&ig(root.path(), &["read", "settings.php", "-s"])),
        [
            (2, "namespace App\\Config {"),
            (3, "    final class Settings {"),
            (
                4,
                "        public const int DEFAULT_PORT = FALLBACK_PORT, TLS_PORT = 443;"
            ),
            (
                5,
                "        private string $host = 'localhost', $scheme = 'https';"
            ),
        ]
    );
}

#[test]
fn php_syntax_identifies_promoted_constructor_properties() {
    let root = TempDir::new().unwrap();
    let source = r#"<?php
class Document {
    public function __CONSTRUCT(
        #[Marked]
        public readonly string $headline,
        protected string &$label,
        string $parameter,
    ) {}
    public function decoy(public string $invalid) {}
}
function __construct(public string $invalidFunction) {}
"#;
    fs::write(root.path().join("document.php"), source).unwrap();

    let symbols = ig(root.path(), &["symbols", "document.php"]);
    let properties: Vec<_> = symbols
        .iter()
        .filter(|symbol| symbol["kind"] == "property")
        .collect();
    assert_eq!(properties.len(), 2, "{symbols:?}");
    assert_eq!(properties[0]["name"], "headline");
    assert_eq!(
        properties[0]["name_range"],
        json!({"line":5,"start_byte_column":33,"end_byte_column":41})
    );
    assert_eq!(
        properties[0]["definition_range"],
        json!({"start_line":4,"end_line":5})
    );
    assert_eq!(properties[1]["name"], "label");
    assert_eq!(
        properties[1]["name_range"],
        json!({"line":6,"start_byte_column":28,"end_byte_column":33})
    );

    let context = ig(root.path(), &["context", "document.php", "5"]);
    let lines = numbered_lines(context[0]["lines"].as_array().unwrap());
    assert_eq!(
        lines,
        [
            (4, "        #[Marked]"),
            (5, "        public readonly string $headline,")
        ]
    );
    let signatures = ig(root.path(), &["read", "document.php", "-s"]);
    assert_eq!(
        numbered_lines(&signatures)
            .into_iter()
            .filter(|(line, _)| *line == 5)
            .collect::<Vec<_>>(),
        [(5, "        public readonly string $headline,")]
    );
}

#[test]
fn php_syntax_keeps_complete_declarations_in_an_incomplete_file() {
    let root = TempDir::new().unwrap();
    let source = r#"<?php
namespace Scoped {
    function kept() {}
    // function CommentDecoy() {}
    $code = 'class StringDecoy {}';
    $fn = function () {};
    function broken() {
        $unfinished = ;
    }
    function alsoKept() {}
}
function unfinished(
"#;
    fs::write(root.path().join("broken.PHP"), source).unwrap();

    let symbols = ig(root.path(), &["symbols", "broken.PHP"]);
    assert_eq!(
        names_and_kinds(&symbols),
        [("kept", "function"), ("alsoKept", "function")]
    );
    assert_eq!(
        symbols[1]["definition_range"],
        json!({"start_line": 10, "end_line": 10})
    );
    assert_eq!(
        numbered_lines(&ig(root.path(), &["read", "broken.PHP", "-s"])),
        [
            (3, "    function kept() {"),
            (10, "    function alsoKept() {")
        ]
    );
}
