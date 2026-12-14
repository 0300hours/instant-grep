param(
    [switch]$Full
)

$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path

$setup = @'
set -eu
cp -R /workspace/Cargo.toml /workspace/Cargo.lock /workspace/build.rs /workspace/README.md /workspace/THIRD_PARTY_NOTICES /workspace/src /workspace/tests /workspace/filters /workspace/hooks .
'@

$tests = if ($Full) {
    @'
apt-get update -qq
if ! apt-get install -y -qq --no-install-recommends git curl >/tmp/test-tools.log 2>&1; then
    cat /tmp/test-tools.log
    exit 1
fi
# Restore the LF line endings used by the checked-in golden text fixtures.
find tests/fixtures tests/filter_goldens -type f \
    \( -name '*.txt' -o -name '*.raw' -o -name '*.expected' \) \
    -exec sed -i 's/\r$//' {} +
cargo test --locked --quiet
'@
} else {
    @'
cargo test --locked --bin ig syntax::
cargo test --locked --bin ig search::code_rank
cargo test --locked --test python_syntax --test rust_syntax --test typescript_syntax --test javascript_syntax --test go_syntax --test php_syntax --test syntax_watch --test python_code_rank --test php_code_rank --test code_rank_languages --test typescript_type_search --test search_scope --test search_words
'@
}

$containerScript = ($setup + "`n" + $tests).Replace("`r`n", "`n")
docker run --rm `
    --mount "type=bind,source=$repo,target=/workspace,readonly" `
    --mount 'type=volume,source=instant-grep-test-registry,target=/usr/local/cargo/registry' `
    --mount 'type=volume,source=instant-grep-test-target-rust-1-96,target=/test-target' `
    --env CARGO_TARGET_DIR=/test-target `
    --workdir /test rust:1.96.0-slim-bookworm sh -c $containerScript
exit $LASTEXITCODE
