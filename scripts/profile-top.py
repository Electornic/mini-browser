#!/usr/bin/env python3
"""Top functions from a samply profile, locally (round 5.5 stage 6, D5).

    MB_NET_CACHE=$PWD/compat-cache/net MB_NET_CACHE_OFFLINE=1 \\
      samply record --save-only --unstable-presymbolicate \\
      -o compat-cache/prof/<name>.json.gz -- target/prof/release/examples/profile_load <url>
    scripts/profile-top.py compat-cache/prof/<name>.json.gz [--top 20] [--under REGEX]

The profile never goes to the profiler web UI: samply's `--save-only`
writes the Firefox-profiler JSON with raw addresses, and
`--unstable-presymbolicate` writes the symbols next to it
(`<name>.json.syms.json`); this script joins the two.

Counts samples of the main thread (the engine is single-threaded; workers
are font / image helpers). Self = the leaf frame's function; total = every
sample whose stack contains the function once or more. With --under, only
samples whose stack contains a function matching REGEX (e.g.
`style_tree|compute_styles`) — the breakdown inside one phase. --inline
names a frame by its innermost inlined function instead of the symbol it
was inlined into. --callers REGEX: for samples whose stack has a matching
frame, the call paths just above the outermost match (--depth frames).
"""
import argparse
import gzip
import json
import re
from collections import Counter


def load(path):
    with gzip.open(path) if path.endswith(".gz") else open(path) as f:
        profile = json.load(f)
    syms_path = re.sub(r"\.gz$", "", path) + ".syms.json"
    with open(syms_path) as f:
        syms = json.load(f)
    return profile, syms


def resolver(syms, inline):
    strings = syms["string_table"]
    by_lib = {}
    for lib in syms["data"]:
        table = lib["symbol_table"]
        known = {addr: idx for addr, idx in lib["known_addresses"]}
        by_lib[lib["debug_name"]] = (table, known)

    def name(lib_name, address):
        table, known = by_lib.get(lib_name, (None, {}))
        idx = known.get(address)
        if idx is None:
            return f"{lib_name}+0x{address:x}"
        entry = table[idx]
        if inline and entry.get("frames"):
            return strings[entry["frames"][0]["function"]]
        return strings[entry["symbol"]]

    return name


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("profile")
    ap.add_argument("--top", type=int, default=20)
    ap.add_argument("--under", metavar="REGEX")
    ap.add_argument("--inline", action="store_true")
    ap.add_argument("--width", type=int, default=110)
    ap.add_argument("--callers", metavar="REGEX")
    ap.add_argument("--depth", type=int, default=3)
    args = ap.parse_args()

    profile, syms = load(args.profile)
    name = resolver(syms, args.inline)
    libs = profile["libs"]
    thread = next(t for t in profile["threads"] if t.get("isMainThread")) if any(
        t.get("isMainThread") for t in profile["threads"]) else profile["threads"][0]
    frames, funcs = thread["frameTable"], thread["funcTable"]
    resources, stacks = thread["resourceTable"], thread["stackTable"]

    frame_name = {}

    def fname(frame):
        if frame not in frame_name:
            res = funcs["resource"][frames["func"][frame]]
            lib = libs[resources["lib"][res]]["debugName"] if res is not None else "?"
            frame_name[frame] = name(lib, frames["address"][frame])
        return frame_name[frame]

    stack_names = {}

    def chain(stack):
        if stack not in stack_names:
            out = []
            s = stack
            while s is not None:
                out.append(fname(stacks["frame"][s]))
                s = stacks["prefix"][s]
            stack_names[stack] = out  # leaf first
        return stack_names[stack]

    if args.callers:
        rx, paths, n = re.compile(args.callers), Counter(), 0
        for stack in thread["samples"]["stack"]:
            if stack is None:
                continue
            names = chain(stack)
            hits = [i for i, x in enumerate(names) if rx.search(x)]
            if not hits:
                continue
            n += 1
            top = hits[-1]  # outermost match (names are leaf first)
            above = [x for x in names[top + 1: top + 1 + args.depth]
                     if "time_block" not in x]
            paths[" <- ".join([names[top]] + above)] += 1
        print(f"{n} samples with /{args.callers}/")
        for p, c in paths.most_common(args.top):
            print(f"{c:6d} {100 * c / max(n, 1):5.1f}%  {p[:args.width * 3]}")
        return

    under = re.compile(args.under) if args.under else None
    self_c, total_c, n = Counter(), Counter(), 0
    for stack in thread["samples"]["stack"]:
        if stack is None:
            continue
        names = chain(stack)
        if under and not any(under.search(x) for x in names):
            continue
        n += 1
        self_c[names[0]] += 1
        for x in set(names):
            total_c[x] += 1

    interval = profile["meta"].get("interval", 1.0)
    print(f"{thread.get('name')}: {n} samples (~{n * interval:.0f} ms at {interval} ms/sample)"
          + (f" under /{args.under}/" if under else ""))
    w = args.width
    print(f"\n-- self (top {args.top})")
    for x, c in self_c.most_common(args.top):
        print(f"{c:6d} {100 * c / max(n, 1):5.1f}%  {x[:w]}")
    print(f"\n-- total (top {args.top}, excluding frames in every sample)")
    shown = 0
    for x, c in total_c.most_common():
        if c == n:
            continue
        print(f"{c:6d} {100 * c / max(n, 1):5.1f}%  {x[:w]}")
        shown += 1
        if shown == args.top:
            break


if __name__ == "__main__":
    main()
