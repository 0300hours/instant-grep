#!/usr/bin/env python3
"""Measure Linux watcher CPU while idle and publication latency after a save."""

import argparse
import json
import os
from pathlib import Path
from queue import Empty, Queue
import shutil
import subprocess
import tempfile
from threading import Thread
import time

from syntax_benchmark_support import benchmark_env, median_p95


COMMENT_MARKERS = {
    ".py": "#", ".pyi": "#", ".rs": "//", ".go": "//",
    ".js": "//", ".jsx": "//", ".mjs": "//", ".cjs": "//",
    ".ts": "//", ".mts": "//", ".cts": "//", ".tsx": "//",
}


def latency(samples):
    median, p95 = median_p95(samples)
    return {
        "samples": len(samples),
        "median_ms": round(median, 3),
        "p95_ms": round(p95, 3),
    }


def cpu_ms(proc):
    # Discard the name in parentheses, which can contain spaces.
    fields = Path(f"/proc/{proc.pid}/stat").read_text().rsplit(")", 1)[1].split()
    return 1000 * (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")


def peak_rss_kib(proc):
    status = Path(f"/proc/{proc.pid}/status").read_text()
    return int(next(line.split()[1] for line in status.splitlines() if line.startswith("VmHWM:")))


def watch_logs(proc, lines):
    for line in proc.stderr:
        lines.put((time.perf_counter(), line.rstrip()))
    lines.put((time.perf_counter(), None))


def wait_for(lines, prefix):
    history = []
    deadline = time.perf_counter() + 90
    while (remaining := deadline - time.perf_counter()) > 0:
        try:
            timestamp, line = lines.get(timeout=remaining)
        except Empty:
            break
        if line is None:
            break
        if line.startswith(prefix):
            return timestamp
        history.append(line)
    raise RuntimeError(f"Missing watcher log {prefix!r}: {history[-10:]}")


def idle_profile(proc, seconds):
    start = time.perf_counter()
    initial_cpu = previous_cpu = cpu_ms(proc)
    busy = []
    while (remaining := seconds - (time.perf_counter() - start)) > 0:
        time.sleep(min(1, remaining))
        current = cpu_ms(proc)
        if current > previous_cpu:
            busy.append([round(time.perf_counter() - start, 2), current - previous_cpu])
        previous_cpu = current
    return {
        "wall_s": round(time.perf_counter() - start, 2),
        "process_cpu_ms": previous_cpu - initial_cpu,
        "cpu_samples_by_elapsed_second": busy,
    }


def save_latencies(file, comment, lines, cached, saves):
    original = file.read_bytes()
    lexical, syntax, delay = [], [], []
    for sample in range(saves):
        file.write_bytes(original + f"\n{comment} ig_syntax_benchmark_save_{sample:04d}\n".encode())
        saved = time.perf_counter()
        lexical_ready = wait_for(lines, "Refreshed index (1 updated, 0 removed)")
        lexical.append((lexical_ready - saved) * 1000)
        if cached:
            syntax_ready = wait_for(lines, "Refreshed syntax cache (1 updated, 0 removed)")
            syntax.append((syntax_ready - saved) * 1000)
            delay.append((syntax_ready - lexical_ready) * 1000)
    summary = {"save_to_lexical": latency(lexical)}
    if cached:
        summary["save_to_syntax"] = latency(syntax)
        summary["lexical_to_syntax"] = latency(delay)
    return summary


def run_arm(ig, repo, relative_paths, work, cached, saves, idle_seconds):
    root = work / "project"
    shutil.copytree(repo, root, symlinks=True, ignore=shutil.ignore_patterns(".ig"))
    files = {}
    for relative in relative_paths:
        file = (root / relative).resolve(strict=True)
        if not file.is_relative_to(root) or not file.is_file():
            raise ValueError("Benchmark files must resolve inside the scratch checkout")
        files[relative] = file
    env = dict(benchmark_env(work / "config"), IG_CACHE_DIR=str(work / "cache"))
    command = [ig, "watch", "."]
    if cached:
        command.append("--syntax-cache")
    prep = subprocess.run(
        command + ["--once", "--json"],
        cwd=root,
        env=env,
        check=True,
        capture_output=True,
        text=True,
    )
    if cached and json.loads(prep.stdout)["syntax"]["updated"] == 0:
        raise RuntimeError("Expected syntax cache to warm during setup")
    before = time.perf_counter()
    proc = subprocess.Popen(
        command,
        cwd=root,
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.PIPE,
        text=True,
    )
    lines = Queue()
    reader = Thread(target=watch_logs, args=(proc, lines), daemon=True)
    reader.start()
    try:
        ready = wait_for(lines, "Watching ")
        idle = idle_profile(proc, idle_seconds)
        by_file = {
            str(relative): save_latencies(
                file, COMMENT_MARKERS[relative.suffix.lower()], lines, cached, saves,
            )
            for relative, file in files.items()
        }
        summary = {
            "warm_start_ms": round((ready - before) * 1000, 3),
            "idle": idle,
            "peak_rss_kib": peak_rss_kib(proc),
        }
        if len(files) == 1:
            summary.update(by_file[str(relative_paths[0])])
        else:
            summary["by_file"] = by_file
        return summary
    finally:
        proc.terminate()
        try:
            proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()
        reader.join()
        proc.stderr.close()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ig", type=Path, required=True)
    parser.add_argument("--saves", type=int, default=24)
    parser.add_argument("--idle-seconds", type=int, default=65)
    parser.add_argument("--cached-first", action="store_true")
    parser.add_argument("--file", type=Path, action="append", help="Repo-relative file. Repeat to time additional files.")
    parser.add_argument("repo", type=Path)
    args = parser.parse_args()
    if args.saves < 1 or args.idle_seconds < 1:
        parser.error("Use positive sample counts")
    files = args.file or [Path("django/http/request.py")]
    if any(path.is_absolute() or path.suffix.lower() not in COMMENT_MARKERS for path in files):
        parser.error("Use repo-relative files with supported syntax extensions")
    if len(set(files)) != len(files):
        parser.error("List each benchmark file once")
    repo = args.repo.resolve(strict=True)
    ig = args.ig.resolve(strict=True)
    results = {"file": str(files[0])} if len(files) == 1 else {"files": [str(file) for file in files]}
    order = [True, False] if args.cached_first else [False, True]
    for cached in order:
        with tempfile.TemporaryDirectory(prefix="ig-syntax-live-") as work:
            scratch = Path(work).resolve()
            if scratch.is_relative_to(repo):
                parser.error("Set the system temporary directory outside the checkout")
            label = "cache_enabled" if cached else "lexical_only"
            results[label] = run_arm(
                ig, repo, files, scratch, cached, args.saves, args.idle_seconds,
            )
    print(json.dumps(results, indent=2))


if __name__ == "__main__":
    main()
