#!/usr/bin/env python3
"""Time Mako Client from process start to the first drawn menu frame, stage by stage.

The client prints "startup <ms> ms: <stage>" lines while it starts. This script starts the
client several times, stops it after the first frame and prints the median time of every
stage. Pass several --exe LABEL=PATH to compare builds: the runs are interleaved, so both
builds see the same machine load.

  python3 tools/startup-time.py --exe target/release/mako-client --runs 9
  python3 tools/startup-time.py --exe base=old/mako-client --exe head=new/mako-client

Needs a client built with --features mako-client/dev (it starts without a launcher sign-in)
and a Minecraft 1.8.9 folder (MAKO_MINECRAFT_DIR, or the default one). Settings, cache and
data go to a temporary folder unless --real-config is given.
"""

import argparse
import os
import re
import statistics
import subprocess
import sys
import tempfile
import threading
import time

STAGE = re.compile(r"startup ([0-9.]+) ms: (.+?)\s*$")
RENDERER = re.compile(r"renderer: adapter ([0-9.]+) ms, device ([0-9.]+) ms, pipelines and buffers ([0-9.]+) ms")
ADAPTER = re.compile(r"graphics adapter: (.+?)\s*$")
LAST_STAGE = "first frame drawn"


def run_once(exe, env, extra_args, timeout):
    started = time.monotonic()
    proc = subprocess.Popen(
        [exe, *extra_args],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        env=env,
        text=True,
        errors="replace",
    )
    timer = threading.Timer(timeout, proc.kill)
    timer.start()
    stages = []
    renderer = None
    adapter = None
    wall = None
    try:
        for line in proc.stdout:
            match = STAGE.search(line)
            if match:
                stages.append((match.group(2), float(match.group(1))))
                if match.group(2) == LAST_STAGE:
                    wall = (time.monotonic() - started) * 1000.0
                    break
                continue
            match = RENDERER.search(line)
            if match:
                renderer = tuple(float(part) for part in match.groups())
                continue
            match = ADAPTER.search(line)
            if match:
                adapter = match.group(1)
    finally:
        timer.cancel()
        proc.kill()
        proc.wait()
    if not stages or stages[-1][0] != LAST_STAGE:
        return None
    return {"stages": stages, "renderer": renderer, "adapter": adapter, "wall": wall}


def median(values):
    return statistics.median(values) if values else float("nan")


def summarize(label, results):
    at = {}
    for result in results:
        for name, ms in result["stages"]:
            at.setdefault(name, []).append(ms)
    ordered = sorted(at.items(), key=lambda item: median(item[1]))
    rows = []
    previous = 0.0
    for name, values in ordered:
        here = median(values)
        rows.append((name, here - previous, here, min(values), max(values)))
        previous = here
    wall = [r["wall"] for r in results]
    renderers = [r["renderer"] for r in results if r["renderer"]]
    return {
        "label": label,
        "rows": rows,
        "wall": (median(wall), min(wall), max(wall)),
        "renderer": [median([r[i] for r in renderers]) for i in range(3)] if renderers else None,
        "adapter": next((r["adapter"] for r in results if r["adapter"]), None),
        "runs": len(results),
    }


def print_report(summaries):
    for s in summaries:
        print(f"### {s['label']} ({s['runs']} runs)")
        if s["adapter"]:
            print(f"Graphics: {s['adapter']}")
        print()
        print("| stage (sorted by time) | since previous (ms) | at (ms) | min at | max at |")
        print("|---|---:|---:|---:|---:|")
        for name, step, at, low, high in s["rows"]:
            print(f"| {name} | {step:.1f} | {at:.1f} | {low:.1f} | {high:.1f} |")
        if s["renderer"]:
            adapter, device, build = s["renderer"]
            print()
            print(f"Renderer: adapter {adapter:.1f} ms, device {device:.1f} ms, pipelines and buffers {build:.1f} ms")
        wall, low, high = s["wall"]
        print()
        print(f"Process start to first frame (wall clock): median {wall:.0f} ms, min {low:.0f}, max {high:.0f}")
        print()
    if len(summaries) == 2:
        a, b = summaries
        print(f"### {b['label']} against {a['label']}")
        print()
        print("| stage | " + a["label"] + " at (ms) | " + b["label"] + " at (ms) |")
        print("|---|---:|---:|")
        ours = {name: at for name, _, at, _, _ in a["rows"]}
        for name, _, at, _, _ in b["rows"]:
            before = ours.get(name)
            print(f"| {name} | {'' if before is None else f'{before:.1f}'} | {at:.1f} |")
        print(f"| process start to first frame (wall) | {a['wall'][0]:.0f} | {b['wall'][0]:.0f} |")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--exe", action="append", required=True, help="client binary, or LABEL=PATH (repeatable)")
    parser.add_argument("--runs", type=int, default=9, help="measured runs per binary")
    parser.add_argument("--warmup", type=int, default=1, help="unmeasured runs per binary first")
    parser.add_argument("--timeout", type=float, default=60.0, help="seconds before a run is stopped")
    parser.add_argument("--real-config", action="store_true", help="use the real settings instead of a temporary folder")
    parser.add_argument("client_args", nargs="*", help="extra client arguments after --")
    args = parser.parse_args()

    builds = []
    for spec in args.exe:
        label, _, path = spec.rpartition("=")
        builds.append((label or os.path.basename(os.path.dirname(os.path.abspath(path))) or "client", path))

    env = os.environ.copy()
    for name in [n for n in env if n.startswith("MAKO_") and n != "MAKO_MINECRAFT_DIR"]:
        del env[name]
    scratch = tempfile.TemporaryDirectory(prefix="mako-startup-")
    if not args.real_config:
        for key, folder in (("XDG_CONFIG_HOME", "config"), ("XDG_CACHE_HOME", "cache"), ("XDG_DATA_HOME", "data")):
            path = os.path.join(scratch.name, folder)
            os.makedirs(path, exist_ok=True)
            env[key] = path
        env["APPDATA"] = env["LOCALAPPDATA"] = scratch.name

    results = {label: [] for label, _ in builds}
    for _ in range(args.warmup):
        for label, path in builds:
            run_once(path, env, args.client_args, args.timeout)
    failures = 0
    for index in range(args.runs):
        for label, path in builds:
            result = run_once(path, env, args.client_args, args.timeout)
            if result is None:
                failures += 1
                print(f"run {index + 1} of {label}: no first frame", file=sys.stderr)
            else:
                results[label].append(result)
    scratch.cleanup()

    summaries = [summarize(label, results[label]) for label, _ in builds if results[label]]
    if not summaries:
        print("no run reached the first frame", file=sys.stderr)
        return 1
    print_report(summaries)
    return 0 if not failures else 2


if __name__ == "__main__":
    sys.exit(main())
