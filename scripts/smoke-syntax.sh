#!/usr/bin/env bash
set -euo pipefail

binary="$(cd -- "$(dirname "$1")" && pwd)/$(basename "$1")"
notices="$(cd -- "$(dirname "$0")/.." && pwd)/THIRD_PARTY_NOTICES"
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT

export IG_CACHE_DIR="$scratch/cache" XDG_CONFIG_HOME="$scratch/config"
export IG_LOCAL_INDEX=0 IG_SEMANTIC=0 IG_TELEMETRY_DISABLED=1

mkdir -p "$scratch/project/src"
cd "$scratch/project"
"$binary" licenses > "$scratch/notices"
cmp "$notices" "$scratch/notices"
printf '{}\n' > package.json
printf 'def smokeName(): pass\nsmokeName()\n' > src/smoke.py
printf 'fn smokeName() {}\nfn caller() { smokeName(); }\n' > src/smoke.rs
printf 'function smokeName(): void {}\nsmokeName();\n' > src/smoke.ts
printf 'function smokeName() { return <span />; }\nsmokeName();\n' > src/smoke.tsx
printf 'function smokeName() {}\nsmokeName();\n' > src/smoke.js
printf 'function smokeName() { return <span />; }\nsmokeName();\n' > src/smoke.jsx
printf 'package smoke\nfunc smokeName() {}\nfunc caller() { smokeName() }\n' > src/smoke.go
printf '<?php\nfunction smokeName() {}\nsmokeName();\n' > src/smoke.php

for source in src/*; do
    "$binary" symbols "$source" --syntax --json > "../${source##*/}.jsonl"
done
"$binary" watch . --once --syntax-cache --json > ../watch.json
"$binary" search -F -w --top 8 --rank code --stats --json smokeName src/ > ../rank.jsonl

python3 - <<'PY'
import json
from pathlib import Path


def rows(path):
    return [json.loads(line) for line in Path(path).read_text().splitlines()]


sources = sorted(Path("src").iterdir())
for source in sources:
    symbols = rows(f"../{source.name}.jsonl")
    assert any(row["name"] == "smokeName" and row["kind"] == "function" for row in symbols), (source, symbols)

watch = json.loads(Path("../watch.json").read_text())
assert watch["syntax"] == {"updated": len(sources), "removed": 0, "skipped": 0}, watch

*hits, stats = rows("../rank.jsonl")
stats = stats["_stats"]["code_rank"]
assert stats["cache_hits"] == len(sources) and stats["files_parsed"] == 0, stats
for source in sources:
    definition, call = [hit for hit in hits if hit["file"] == source.as_posix()]
    metadata, = definition["definitions"]
    assert metadata["name"] == "smokeName" and metadata["kind"] == "function", definition
    assert call["line"] == definition["line"] + 1 and "definitions" not in call, call
PY
