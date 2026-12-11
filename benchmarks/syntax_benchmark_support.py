"""Shared environment and timing statistics for the syntax benchmarks."""

from math import ceil
import os
from statistics import median


def benchmark_env(config):
    return {
        **{key: value for key, value in os.environ.items() if not key.startswith("IG_")},
        "IG_AUTO_GC": "0",
        "IG_SEMANTIC": "0",
        "IG_TELEMETRY_DISABLED": "1",
        "XDG_CONFIG_HOME": str(config),
    }


def median_p95(samples):
    ordered = sorted(samples)
    return median(ordered), ordered[ceil(len(ordered) * 0.95) - 1]
