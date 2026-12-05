#!/usr/bin/env python3
"""Per-site, per-span time table from MB_PROFILE corpus runs (round 5.5 stage 6).

    MB_PROFILE=1 MB_NET_CACHE=$PWD/compat-cache/net scripts/compat-corpus.sh run r55-prof-1
    ... (repeat for -2 … -5, quiet machine)
    scripts/profile-corpus.py r55-prof-1 r55-prof-2 r55-prof-3 r55-prof-4 r55-prof-5

Reads compat-cache/corpus/<LABEL>/<site>/stderr.txt. Only the lines up to
`probe::navigate` count (the page load the probe times as `load_ms`; what the
probe does after — snapshots, what-ifs — is not the page's cost). A span seen
several times in one load (a frame, a taffy pass, one line per script) is
summed. Per site and span the table shows the median over the runs (min in
--min mode). Spans nest — see NESTED below; columns are not additive.

Output: a TSV on stdout (one row per site, slowest load first) and, with
--scripts N, the N slowest scripts per site (`js::eval` detail = URL without
query — the profile line never carries the query).
"""
import argparse
import os
import re
import statistics
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CORPUS = os.path.join(ROOT, "compat-cache", "corpus")
LINE = re.compile(r"^\[mb-profile\] ([^:]+(?:::[^:]+)*): ([0-9.]+)ms(?: (.*))?$")
END = "probe::navigate"

# Columns in display order; a span missing from a load counts as 0.
COLUMNS = [
    "probe::navigate",
    "navigation::load_remote_document",
    "navigation::fetch_html",
    "navigation::parse_html",
    "navigation::load_stylesheets",
    "navigation::load_scripts",
    "navigation::load_images",
    "navigation::load_fonts",
    "js::run_scripts",
    "js::eval",
    "js::drain_jobs",
    "js::dispatch_event",
    "view::style_tree",
    "view::layout_tree",
    "taffy::compute_layout",
    "view::compute_clips",
    "view::build_display_list",
    "frame::total",
    "frame::rasterize_into",
]
NESTED = {
    "navigation::fetch_html": "load_remote_document",
    "navigation::parse_html": "load_remote_document",
    "navigation::load_stylesheets": "load_remote_document",
    "navigation::load_scripts": "load_remote_document",
    "navigation::load_images": "load_remote_document",
    "navigation::load_fonts": "load_remote_document",
    "js::eval": "run_scripts (and drain_jobs for dynamic scripts)",
    "js::drain_jobs": "run_scripts / eval / dispatch_event",
    "js::dispatch_event": "run_scripts (DOMContentLoaded, load) or input",
    "taffy::compute_layout": "layout_tree",
    "frame::rasterize_into": "frame::total",
}


def load(label, site):
    """(span -> summed ms, [(ms, script)]) for one site's load, or None."""
    path = os.path.join(CORPUS, label, site, "stderr.txt")
    if not os.path.exists(path):
        return None
    sums, scripts, ended = {}, [], False
    with open(path, encoding="utf-8", errors="replace") as f:
        for raw in f:
            m = LINE.match(raw.rstrip("\n"))
            if not m:
                continue
            name, ms, detail = m.group(1), float(m.group(2)), m.group(3)
            sums[name] = sums.get(name, 0.0) + ms
            if name == "js::eval" and detail:
                scripts.append((ms, detail))
            if name == END:
                ended = True
                break
    return (sums, scripts) if ended else None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("labels", nargs="+")
    ap.add_argument("--min", action="store_true", help="min over runs instead of median")
    ap.add_argument("--scripts", type=int, default=0, metavar="N")
    args = ap.parse_args()
    pick = min if args.min else statistics.median

    sites = sorted({s for l in args.labels for s in os.listdir(os.path.join(CORPUS, l))
                    if os.path.isdir(os.path.join(CORPUS, l, s))})
    rows, top_scripts = [], {}
    for site in sites:
        loads = [x for x in (load(l, site) for l in args.labels) if x]
        if not loads:
            continue
        row = {c: pick([s.get(c, 0.0) for s, _ in loads]) for c in COLUMNS}
        row["runs"] = len(loads)
        rows.append((site, row))
        per_script = {}
        for _, scripts in loads:
            for ms, url in scripts:
                per_script.setdefault(url, []).append(ms)
        top_scripts[site] = sorted(
            ((pick(v), len(v), u) for u, v in per_script.items()), reverse=True
        )[: args.scripts]

    rows.sort(key=lambda r: -r[1]["probe::navigate"])
    print("\t".join(["site", "runs"] + COLUMNS))
    for site, row in rows:
        print("\t".join([site, str(row["runs"])] + [f"{row[c]:.1f}" for c in COLUMNS]))
    if args.scripts:
        print()
        for site, _ in rows:
            for ms, n, url in top_scripts[site]:
                print(f"{site}\t{ms:.1f}\t{n}\t{url}")
    print("nested: " + "; ".join(f"{k} in {v}" for k, v in NESTED.items()), file=sys.stderr)


if __name__ == "__main__":
    main()
