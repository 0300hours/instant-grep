#!/usr/bin/env python3
"""Compare cached and on-demand syntax reads in a source checkout.

Build ig in release mode, then run:
    python3 benchmarks/python_syntax_reads.py --ig target/release/ig --django /path/to/django
    python3 benchmarks/python_syntax_reads.py --ig target/release/ig --repo /path/to/ripgrep \
        --fixture crates/core/main.rs:main --fixture crates/core/search.rs:SearchWorker

Read timings exclude watch setup and parity checks. They include the CLI
process and stdout/stderr capture, with warm filesystem caches in both modes.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile
import time

from syntax_benchmark_support import benchmark_env, median_p95


FIXTURES = (
    ("django/core/exceptions.py", "ImproperlyConfigured"),
    ("django/http/request.py", "split_domain_port"),
    ("django/db/models/query.py", "select_related"),
    ("django/db/models/sql/query.py", "add_q"),
)


def parse_fixture(value):
    relative, separator, name = value.rpartition(":")
    path = Path(relative)
    if not separator or not name or not path.parts or path.anchor or ".." in path.parts:
        raise argparse.ArgumentTypeError("expected a repo-relative PATH:NAME")
    return path.as_posix(), name


def summarize(samples_ns):
    median, p95 = median_p95(samples_ns)
    return {
        "samples": len(samples_ns),
        "median_ms": median / 1_000_000,
        "p95_ms": p95 / 1_000_000,
    }


def verify_entry(cache, relative, source_digest):
    key = hashlib.sha256(os.fsencode(Path(relative))).hexdigest()
    entries = list(cache.glob(f"projects/*/syntax/{key}.json"))
    if len(entries) != 1 or bytes(json.loads(entries[0].read_bytes())["content"]) != source_digest:
        raise ValueError(f"No verified syntax cache entry for {relative}")


def benchmark(binary, root, rounds, temp, fixtures=FIXTURES):
    if temp.is_relative_to(root):
        raise ValueError("Set TMPDIR outside the source checkout")

    sources = {}
    for relative in dict.fromkeys(path for path, _ in fixtures):
        file = (root / relative).resolve(strict=True)
        if file != root / relative or not file.is_file():
            raise ValueError(f"Expected a regular checkout file at {relative}")
        for parent in file.parents:
            local = parent / ".ig"
            if local.exists() or local.is_symlink():
                raise ValueError(f"{local} overrides IG_CACHE_DIR; use a checkout without it")
        sources[relative] = file.read_bytes()

    cache_dirs = {mode: temp / mode for mode in ("on_demand", "cached")}
    config = temp / "config"
    update_marker = config / "ig" / "last_update_check"
    update_marker.parent.mkdir(parents=True)
    update_marker.write_text(f"{int(time.time())}\n", encoding="utf-8")
    base_env = benchmark_env(config)
    # ig's usage log is under HOME, outside IG_CACHE_DIR.
    base_env.pop("HOME", None)
    environments = {
        mode: dict(base_env, IG_CACHE_DIR=str(cache), XDG_CACHE_HOME=str(cache))
        for mode, cache in cache_dirs.items()
    }

    def ig(mode, *args):
        start = time.perf_counter_ns()
        result = subprocess.run(
            [binary, *args], cwd=root, env=environments[mode], capture_output=True
        )
        elapsed = time.perf_counter_ns() - start
        if result.returncode:
            diagnostic = result.stderr.decode(errors="replace").strip()
            raise ValueError(f"ig {' '.join(args)} exited {result.returncode}: {diagnostic}")
        return elapsed, result.stdout

    version = ig("on_demand", "--version")[1].decode().strip()
    watch = ("watch", ".", "--once", "--json")
    setup = {}
    for mode, flags in (("on_demand", ()), ("cached", ("--syntax-cache",))):
        elapsed, stdout = ig(mode, *watch, *flags)
        setup[mode] = {"elapsed_ms": elapsed / 1_000_000, "report": json.loads(stdout)}
    _, stdout = ig("cached", *watch, "--syntax-cache")
    recheck = json.loads(stdout)["syntax"]
    if recheck["updated"] or recheck["removed"] or recheck["skipped"] < len(sources):
        raise ValueError(f"Warm watch did not reuse the unchanged syntax cache: {recheck}")

    def verify_parity(args):
        stdout = ig("on_demand", *args)[1]
        if not stdout or stdout != ig("cached", *args)[1]:
            raise ValueError(f"Output parity failed for ig {' '.join(args)}")
        return stdout

    # Preflight every case before timing, and use a known declaration to pick context.
    cases = []
    for relative, name in fixtures:
        source = sources[relative]
        source_digest = hashlib.sha256(source).digest()
        verify_entry(cache_dirs["cached"], relative, source_digest)
        symbols = ("symbols", relative, "--syntax", "--json")
        stdout = verify_parity(symbols)
        records = [json.loads(line) for line in stdout.splitlines()]
        matching = [row for row in records if row.get("name") == name and "definition_range" in row]
        if len(matching) != 1:
            raise ValueError(f"Expected exactly one syntax declaration for {name} in {relative}")
        line = matching[0]["line"]
        signature = ("read", relative, "-s", "--syntax", "--json")
        context = ("context", relative, str(line), "--syntax", "--json")
        case_outputs = (
            (symbols, stdout),
            (signature, verify_parity(signature)),
            (context, verify_parity(context)),
        )
        for args, stdout in case_outputs:
            cases.append((args, stdout, {
                "args": args,
                "source_bytes": len(source),
                "source_sha256": source_digest.hex(),
                "stdout_bytes": len(stdout),
                "stdout_sha256": hashlib.sha256(stdout).hexdigest(),
            }))

    samples = [{mode: [] for mode in environments} for _ in cases]
    for round_idx in range(rounds):
        for case_idx, (args, expected, _) in enumerate(cases):
            order = tuple(environments)
            if (round_idx + case_idx) % 2:
                order = order[::-1]
            for mode in order:
                elapsed, stdout = ig(mode, *args)
                if stdout != expected:
                    raise ValueError(f"Output changed for {mode}: ig {' '.join(args)}")
                samples[case_idx][mode].append(elapsed)

    for relative, source in sources.items():
        if (root / relative).read_bytes() != source:
            raise ValueError(f"Source changed during benchmark: {relative}")
    if any(cache_dirs["on_demand"].glob("projects/*/syntax")):
        raise ValueError("On-demand reads unexpectedly populated the syntax cache")

    git = shutil.which("git")
    commit = subprocess.run([git, "rev-parse", "HEAD"], cwd=root, capture_output=True) if git else None
    return {
        "ig_version": version,
        "ig_sha256": hashlib.sha256(binary.read_bytes()).hexdigest(),
        "platform": platform.platform(),
        "repo_commit": commit.stdout.decode().strip() if commit and not commit.returncode else None,
        "rounds": rounds,
        "setup": setup,
        "cached_recheck": recheck,
        "cases": [
            dict(info, **{mode: summarize(timings) for mode, timings in durations.items()})
            for (_, _, info), durations in zip(cases, samples)
        ],
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--ig", required=True, type=Path, help="ig release executable")
    repo = parser.add_mutually_exclusive_group(required=True)
    repo.add_argument("--repo", type=Path, help="source checkout root")
    repo.add_argument("--django", type=Path, help="Django checkout root")
    parser.add_argument(
        "--fixture", action="append", type=parse_fixture, metavar="PATH:NAME",
        help="declaration fixture, repeatable (defaults to the Django fixtures)",
    )
    parser.add_argument("--rounds", default=40, type=int, help="samples per case and mode (default 40)")
    args = parser.parse_args()
    if args.rounds < 30:
        parser.error("--rounds must be at least 30")
    try:
        binary = args.ig.resolve(strict=True)
        root = (args.repo or args.django).resolve(strict=True)
        with tempfile.TemporaryDirectory(prefix="ig-python-syntax-") as temp:
            report = benchmark(binary, root, args.rounds, Path(temp).resolve(), args.fixture or FIXTURES)
        if args.django is not None:
            report["django_commit"] = report["repo_commit"]
    except (OSError, ValueError) as error:
        parser.exit(1, f"{parser.prog}: {error}\n")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
