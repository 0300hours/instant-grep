#!/usr/bin/env python3
"""Compare definition ranking with BM25 on a pinned source checkout."""

import argparse
import ast
import hashlib
import itertools
import json
from pathlib import Path
import platform
import random
import re
import shutil
import subprocess
import tempfile
import time
import tokenize

from syntax_benchmark_support import benchmark_env, median_p95


MODES = ("plain", "code_cold", "code_warm")
ORDERS = tuple(itertools.permutations(MODES))
PAIRS = {
    "code_cold_minus_plain": ("code_cold", "plain"),
    "code_warm_minus_plain": ("code_warm", "plain"),
    "code_warm_minus_cold": ("code_warm", "code_cold"),
}
SEED = 521
CORPUS = Path(__file__).with_name("django_code_rank_cases.json")
EXTENSIONS = {
    "python": {".py", ".pyi"},
    "rust": {".rs"},
    "typescript": {".ts", ".tsx", ".mts", ".cts"},
    "javascript": {".js", ".jsx", ".mjs", ".cjs"},
    "go": {".go"},
    "php": {".php"},
}


def run(args, repo, env=None, allowed=(0,)):
    start = time.perf_counter_ns()
    result = subprocess.run(args, cwd=repo, env=env, capture_output=True)
    elapsed = time.perf_counter_ns() - start
    if result.returncode not in allowed:
        raise ValueError(f"{args!r} exited {result.returncode}: {result.stderr.decode(errors='replace')}")
    return elapsed, result.stdout


def locator(label):
    return label["file"], label["name_line"]


def python_declarations(file):
    with tokenize.open(file) as source:
        tree = ast.parse(source.read(), filename=str(file))
    return {
        (
            node.name,
            node.lineno,
            min([node.lineno, *(item.lineno for item in node.decorator_list)]),
            node.end_lineno,
        )
        for node in ast.walk(tree)
        if isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef))
    }


def load_corpus(path, repo):
    corpus = json.loads(path.read_bytes())
    commit = run(["git", "rev-parse", "HEAD"], repo)[1].decode().strip()
    if commit != corpus["commit"]:
        raise ValueError(f"Expected {corpus['repo']} at {corpus['commit']}, found {commit}")
    git_root = Path(run(["git", "rev-parse", "--show-toplevel"], repo)[1].decode().strip())
    status = run(["git", "status", "--porcelain"], repo)[1]
    local = repo / ".ig"
    if git_root.resolve() != repo or status or local.exists() or local.is_symlink():
        raise ValueError("Use the clean pinned checkout root without a local .ig index")

    scope = Path(corpus["scope"])
    if (
        scope.is_absolute()
        or ".." in scope.parts
        or (repo / scope).resolve() != repo / scope
        or not (repo / scope).is_dir()
        or not corpus["cases"]
    ):
        raise ValueError("Expected a nonempty declaration corpus scoped to a checkout directory")
    language = corpus.get("language", "python")
    if language not in EXTENSIONS:
        raise ValueError(f"Unsupported corpus language: {language}")
    definitions = {}
    source_lines = {}
    queries = set()
    for case in corpus["cases"]:
        query = case["query"]
        if query in queries:
            raise ValueError(f"Duplicate corpus query: {query}")
        queries.add(query)
        word = re.compile(rf"\b{re.escape(query)}\b", re.ASCII)
        for label in (case, *case["alternatives"]):
            relative = Path(label["file"])
            file = (repo / relative).resolve(strict=True)
            if not relative.is_relative_to(scope) or file != repo / relative:
                raise ValueError(f"Expected a checkout file inside {scope}: {relative}")
            if file.suffix.lower() not in EXTENSIONS[language]:
                raise ValueError(f"Unexpected file extension for {language}: {relative}")
            extent = label["definition_range"]
            line, start, end = label["name_line"], extent["start_line"], extent["end_line"]
            if language == "python":
                if file not in definitions:
                    definitions[file] = python_declarations(file)
                if (query, line, start, end) not in definitions[file]:
                    raise ValueError(f"Corpus range does not match the Python AST: {label}")
            else:
                if file not in source_lines:
                    source_lines[file] = file.read_text(encoding="utf-8").splitlines()
                lines = source_lines[file]
                if not (1 <= start <= line <= end <= len(lines) and word.search(lines[line - 1])):
                    raise ValueError(f"Corpus name or range does not match the pinned source: {label}")
    return corpus


def summarize(samples_ns):
    p50, p95 = median_p95(samples_ns)
    return {"count": len(samples_ns), "p50_ms": p50 / 1_000_000, "p95_ms": p95 / 1_000_000}


def observe(ig, repo, env, mode, case, scope, file_type):
    args = [ig, "search", "-F", "-w", "--top", "5", "--json", "--stats"]
    if file_type:
        args += ["--type", file_type]
    if mode != "plain":
        args += ["--rank", "code"]
    elapsed, output = run([*args, case["query"], scope], repo, env, allowed=(0, 1))
    *lines, stats_line = output.splitlines()
    stats = json.loads(stats_line)["_stats"]
    rows = [json.loads(line) for line in lines]
    positions = [(row["file"], row["line"]) for row in rows]
    target = locator(case)
    declarations = {target, *(locator(item) for item in case["alternatives"])}
    first = positions[0] if positions else None
    ranking = stats.get("code_rank")
    if mode != "plain" and ranking is None:
        raise ValueError(f"Missing code-rank statistics for {case['query']}")
    if mode == "code_cold" and ranking["cache_hits"]:
        raise ValueError(f"Unexpected syntax cache hit in the cold arm for {case['query']}")
    return {
        "elapsed_ns": elapsed,
        "first_hit": first,
        "target_top1": first == target,
        "any_definition_top1": first in declarations,
        "first_hit_verified": bool(rows and rows[0].get("definitions")),
        "target_row_rank": next((rank for rank, hit in enumerate(positions, 1) if hit == target), None),
        "first_definition_row_rank": next(
            (rank for rank, hit in enumerate(positions, 1) if hit in declarations), None
        ),
        "returned_files": list(dict.fromkeys(file for file, _ in positions)),
        "rows_sha256": hashlib.sha256(b"\n".join(lines)).hexdigest(),
        "used_index": stats["used_index"],
        "code_rank": ranking,
    }


def summarize_cases(cases):
    modes = {}
    for mode in MODES:
        groups = [case[mode] for case in cases]
        samples = list(itertools.chain.from_iterable(groups))
        counters = {
            key: sum(sample["code_rank"][key] for sample in samples if sample["code_rank"] is not None)
            for key in ("cache_hits", "files_parsed", "budget_exhausted")
        }
        modes[mode] = {
            **summarize([sample["elapsed_ns"] for sample in samples]),
            "target_top1": sum(sample["target_top1"] for sample in samples),
            "any_definition_top1": sum(sample["any_definition_top1"] for sample in samples),
            "verified_target_top1": sum(
                sample["target_top1"] and sample["first_hit_verified"] for sample in samples
            ),
            "cases_with_consistent_top1": sum(len({item["first_hit"] for item in group}) == 1 for group in groups),
            "cases_with_target_top1_every_round": sum(all(item["target_top1"] for item in group) for group in groups),
            "used_index": sum(sample["used_index"] for sample in samples),
            **counters,
        }
    return {
        "query_count": len(cases),
        "modes": modes,
        "paired_deltas_ms": {
            name: summarize([
                a["elapsed_ns"] - b["elapsed_ns"]
                for case in cases
                for a, b in zip(case[left], case[right], strict=True)
            ])
            for name, (left, right) in PAIRS.items()
        },
        "cold_warm_output_parity": {
            "equal": sum(
                cold["rows_sha256"] == warm["rows_sha256"]
                for case in cases
                for cold, warm in zip(case["code_cold"], case["code_warm"], strict=True)
            ),
            "compared": modes["code_cold"]["count"],
        },
    }


def benchmark(ig, repo, state, corpus, rounds):
    config = state / "config"
    marker = config / "ig" / "last_update_check"
    marker.parent.mkdir(parents=True)
    marker.write_text(f"{int(time.time())}\n", encoding="utf-8")
    env = benchmark_env(config)
    env.pop("HOME", None)
    cold, warm = state / "cold", state / "warm"
    environments = {
        mode: dict(env, IG_CACHE_DIR=str(directory), XDG_CACHE_HOME=str(directory))
        for mode, directory in (("plain", cold), ("code_cold", cold), ("code_warm", warm))
    }
    version = run([ig, "--version"], repo, environments["plain"])[1].decode().strip()
    watch = [ig, "watch", ".", "--once", "--json"]
    lexical_ns, output = run(watch, repo, environments["plain"])
    lexical = json.loads(output)
    if lexical.get("mode") != "rebuild" or lexical.get("updated", 0) == 0:
        raise ValueError(f"Expected a fresh lexical index, got {lexical}")
    shutil.copytree(cold, warm, symlinks=True)
    warm_ns, output = run([*watch, "--syntax-cache"], repo, environments["code_warm"])
    ready = json.loads(output)
    syntax = ready.get("syntax", {})
    records = list(warm.glob("projects/*/syntax/*.json"))
    if ready.get("mode") != "unchanged" or not records or len(records) != syntax.get("updated"):
        raise ValueError(f"Expected syntax population over the copied lexical index, got {ready}")
    if any(cold.glob("projects/*/syntax")):
        raise ValueError("The cold project already has a syntax cache")

    cases, scope = corpus["cases"], corpus["scope"]
    file_type = corpus.get("file_type")

    def check(mode, case):
        return observe(ig, repo, environments[mode], mode, case, scope, file_type)

    preflight = []
    for case in cases:
        results = {mode: check(mode, case) for mode in MODES}
        plain_warm = observe(ig, repo, environments["code_warm"], "plain", case, scope, file_type)
        if results["plain"]["rows_sha256"] != plain_warm["rows_sha256"]:
            raise ValueError(f"Plain search changed between indexes for {case['query']}")
        preflight.append(results)
    if not any(result["code_warm"]["code_rank"]["cache_hits"] for result in preflight):
        raise ValueError("Warm preflight did not reuse any cached syntax entries")

    measurements = [{mode: [] for mode in MODES} for _ in cases]
    rng = random.Random(SEED)
    for round_index in range(rounds):
        case_order = list(range(len(cases)))
        rng.shuffle(case_order)
        for index in case_order:
            for mode in ORDERS[(round_index + index) % len(ORDERS)]:
                measurements[index][mode].append(check(mode, cases[index]))
    if any(cold.glob("projects/*/syntax")):
        raise ValueError("Searching populated a syntax cache in the cold arm")

    def summarize_groups(key):
        groups = {}
        for case, measured in zip(cases, measurements, strict=True):
            groups.setdefault(key(case), []).append(measured)
        return {group: summarize_cases(group_cases) for group, group_cases in sorted(groups.items())}

    return {
        "ig": version,
        "ig_sha256": hashlib.sha256(ig.read_bytes()).hexdigest(),
        "repository_commit": corpus["commit"],
        **({"django_commit": corpus["commit"]} if corpus["repo"] == "django/django" else {}),
        "repository": corpus["repo"],
        "language": corpus.get("language", "python"),
        "platform": platform.platform(),
        "scope": scope,
        **({"file_type": file_type} if file_type else {}),
        "rounds": rounds,
        "seed": SEED,
        "top_files": 5,
        "setup": {
            "lexical": {"elapsed_ns": lexical_ns, "report": lexical},
            "warm": {"elapsed_ns": warm_ns, "report": ready, "records": len(records)},
        },
        "overall": summarize_cases(measurements),
        "by_group": summarize_groups(lambda case: case["group"]),
        "by_extension": summarize_groups(lambda case: Path(case["file"]).suffix.lower()),
        "cases": [
            {**case, "preflight": checked, **summarize_cases([measured]), "observations": measured}
            for case, checked, measured in zip(cases, preflight, measurements, strict=True)
        ],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ig", type=Path, required=True, help="release executable")
    parser.add_argument("--repo", "--django", type=Path, required=True, help="pinned source checkout")
    parser.add_argument("--corpus", type=Path, default=CORPUS, help="query corpus (default Django)")
    parser.add_argument("--rounds", type=int, default=12, help="samples per query and mode (default 12)")
    parser.add_argument("--output", type=Path, required=True, help="JSON results file outside the checkout")
    args = parser.parse_args()
    if args.rounds < 1:
        parser.error("--rounds must be positive")
    try:
        ig = args.ig.resolve(strict=True)
        repo = args.repo.resolve(strict=True)
        output = args.output.resolve()
        if output.is_relative_to(repo):
            raise ValueError("Write the results outside the source checkout")
        corpus = load_corpus(args.corpus, repo)
        with tempfile.TemporaryDirectory(prefix="ig-code-rank-") as scratch:
            state = Path(scratch).resolve()
            if state.is_relative_to(repo):
                raise ValueError("Set the system temporary directory outside the checkout")
            report = benchmark(ig, repo, state, corpus, args.rounds)
        output.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    except (OSError, ValueError) as error:
        parser.exit(1, f"{parser.prog}: {error}\n")


if __name__ == "__main__":
    main()
