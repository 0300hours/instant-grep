#!/usr/bin/env python3
r"""Time `ig watch --once` on a clean Git checkout with a ready lexical index.

    python3 benchmarks/python_syntax_watch_once.py --ig target/release/ig \
        --runs 10 /path/to/django

Cold means no persisted syntax entries. The OS page cache is left alone.
"""

import argparse
import json
import os
import platform
import shutil
import subprocess
import tempfile
import time
from pathlib import Path

from syntax_benchmark_support import benchmark_env, median_p95


def command(args, cwd, env=None):
    started = time.perf_counter_ns()
    result = subprocess.run(args, cwd=cwd, env=env, capture_output=True, text=True)
    elapsed = (time.perf_counter_ns() - started) / 1_000_000
    if result.returncode:
        raise RuntimeError(f"{args!r} exited with {result.returncode}: {result.stderr.strip()}")
    return elapsed, result.stdout.strip()


def watch(ig, repo, env, syntax=False):
    args = [ig, "watch", ".", "--once", "--json"]
    if syntax:
        args.append("--syntax-cache")
    elapsed, output = command(args, repo, env)
    return elapsed, json.loads(output)


def check_report(report, syntax=None):
    expected = {"mode": "unchanged", "updated": 0, "removed": 0}
    if syntax is not None:
        expected["syntax"] = syntax
    if report != expected:
        raise RuntimeError(f"Expected {expected!r}, got {report!r}")


def summary(samples):
    median, p95 = median_p95(samples)
    return {
        "count": len(samples),
        "median_ms": median,
        "p95_ms": p95,
        "samples_ms": samples,
    }


def compare(ig, repo, envs, syntax_dir, expected, runs, cold):
    samples = {"baseline": [], "syntax_cache": []}
    for run in range(runs):
        if cold:
            shutil.rmtree(syntax_dir)
        # Alternate the execution order of paired samples.
        order = (False, True) if run % 2 == 0 else (True, False)
        for enabled in order:
            elapsed, report = watch(ig, repo, envs[enabled], enabled)
            check_report(report, expected if enabled else None)
            samples["syntax_cache" if enabled else "baseline"].append(elapsed)
    differences = [b - a for a, b in zip(samples["baseline"], samples["syntax_cache"])]
    return {
        **{arm: summary(values) for arm, values in samples.items()},
        "paired_overhead": summary(differences),
        "syntax_report": expected,
    }


def benchmark(ig, repo, state, runs, cold_runs):
    clean_env = benchmark_env(state / "config")
    baseline, enabled = state / "baseline", state / "enabled"
    envs = (
        dict(clean_env, IG_CACHE_DIR=str(baseline)),
        dict(clean_env, IG_CACHE_DIR=str(enabled)),
    )
    version = command([ig, "--version"], repo, envs[False])[1]
    _, indexed = watch(ig, repo, envs[False])
    if indexed.get("mode") != "rebuild" or indexed.get("updated", 0) == 0:
        raise RuntimeError(f"Expected a newly built lexical index, got {indexed!r}")
    (project,) = (entry for entry in (baseline / "projects").iterdir() if entry.is_dir())
    # Both arms start with the same completed lexical publication and cache layout.
    shutil.copytree(baseline, enabled, symlinks=True)
    syntax_dir = enabled / "projects" / project.name / "syntax"
    _, populated = watch(ig, repo, envs[True], syntax=True)
    cold = populated.get("syntax")
    if not cold or cold["updated"] == 0 or cold["removed"] != 0:
        raise RuntimeError(f"Expected the initial syntax population, got {populated!r}")
    check_report(populated, cold)
    warm = {"updated": 0, "removed": 0, "skipped": cold["updated"] + cold["skipped"]}

    cold_results = compare(ig, repo, envs, syntax_dir, cold, cold_runs, cold=True)
    warm_results = compare(ig, repo, envs, syntax_dir, warm, runs, cold=False)
    records = [path.stat() for path in syntax_dir.glob("*.json")]
    if len(records) != cold["updated"]:
        raise RuntimeError(f"Expected {cold['updated']} syntax records, found {len(records)}")
    footprint = {
        "records": len(records),
        "apparent_bytes": sum(record.st_size for record in records),
    }
    if hasattr(records[0], "st_blocks"):
        footprint["allocated_file_bytes"] = sum(record.st_blocks * 512 for record in records)
    return {
        "ig": version,
        "lexically_indexed_files": indexed["updated"],
        "cold_syntax_cache": cold_results,
        "warm_unchanged_syntax_cache": warm_results,
        "syntax_footprint": footprint,
    }


def main():
    parser = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    parser.add_argument("repo", type=Path, help="Clean Git checkout without a local .ig index")
    parser.add_argument("--ig", required=True, type=Path, help="Path to the release executable")
    parser.add_argument("--runs", type=int, default=10, help="Warm reconciliation pairs (default 10)")
    parser.add_argument("--cold-runs", type=int, default=5, help="Cold population pairs (default 5)")
    args = parser.parse_args()
    if args.runs < 1 or args.cold_runs < 1:
        parser.error("Sample counts must be positive")
    repo = args.repo.resolve(strict=True)
    ig = args.ig.resolve(strict=True)
    top = Path(command(["git", "rev-parse", "--show-toplevel"], repo)[1]).resolve()
    if repo != top or os.path.lexists(repo / ".ig"):
        parser.error("Pass a Git checkout root without a local .ig directory")
    commit = command(["git", "rev-parse", "HEAD"], repo)[1]
    with tempfile.TemporaryDirectory(prefix="ig-syntax-watch-") as scratch:
        state = Path(scratch).resolve()
        if state.is_relative_to(repo):
            parser.error("Set the system temporary directory outside the checkout")
        results = benchmark(ig, repo, state, args.runs, args.cold_runs)
    print(json.dumps({"commit": commit, "platform": platform.platform(), **results}, indent=2))


if __name__ == "__main__":
    main()
