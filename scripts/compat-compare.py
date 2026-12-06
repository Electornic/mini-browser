#!/usr/bin/env python3
"""Compare two offline corpus runs for "same behaviour" (round 5.5 verification 4b).

    scripts/compat-compare.py [--base-columns] <base-label> <label>

Reads compat-cache/corpus/<label>/. Exits 0 when every site's report row is
equal outside the time columns and the per-site files are equal after the
known-noise filters below (elements.txt as a sorted line list, the same set
`compat-corpus.sh diff` reads; the rest byte for byte); prints each
difference and exits 1 otherwise. This is the judge of verification 4 —
`compat-corpus.sh diff` stays unfiltered and is shown for information.

Time columns (wall-clock, never compared): load_ms, raster_ms,
raster_unclipped_ms, style_ms, style_layout_ms, and budget_lines (counts
`[mb-budget]` lines, which fire on wall-clock time).

Known noise, filtered in every compared file (observation.txt quotes console
errors; elements.txt / element_keys.txt carry accessible names):
  - `[mb-budget]` lines (wall-clock);
  - runs of 8+ digits (cache-buster query values and timestamps, e.g. yna,
    hani's taboola view.id);
  - wall-clock times `HH:MM:SS.mmm` that page scripts log (hani "newsroom ->
    22:34:03.588 -> ...");
  - today's date `YYYY.MM.DD <Korean weekday>` that page scripts render (hani
    header "2026.12.05 토" vs "2026.12.06 일" — runs on different days).
The corpus has no pixel output — raster changes are invisible here.

--base-columns (round 6 step 0): compare only the columns the base report
has; columns only <label> has are printed for information (a probe commit
that adds columns — its old columns must still be equal). New per-site
files are outside FILES either way.
"""

import csv
import re
import sys
from pathlib import Path

TIME_COLUMNS = {
    "load_ms",
    "raster_ms",
    "raster_unclipped_ms",
    "style_ms",
    "style_layout_ms",
    "budget_lines",
}
FILES = ["elements.txt", "observation.txt", "unreachable.txt", "element_keys.txt", "console.txt"]
SORTED = {"elements.txt"}
LONG_DIGITS = re.compile(r"\d{8,}")
CLOCK = re.compile(r"\b\d{2}:\d{2}:\d{2}\.\d{3}\b")
DATE = re.compile(r"\b20\d\d\.\d\d\.\d\d [일월화수목금토]\b")

ROOT = Path(__file__).resolve().parent.parent / "compat-cache" / "corpus"


def report(label):
    path = ROOT / label / "corpus-report.tsv"
    if not path.is_file():
        sys.exit(f"no report: {path}")
    with path.open(newline="") as f:
        return {row["name"]: row for row in csv.DictReader(f, delimiter="\t", quoting=csv.QUOTE_NONE)}


def denoise(text):
    lines = [l for l in text.splitlines() if "[mb-budget]" not in l]
    return [DATE.sub("#", CLOCK.sub("#", LONG_DIGITS.sub("#", l))) for l in lines]


def main():
    args = sys.argv[1:]
    base_columns = "--base-columns" in args
    args = [a for a in args if a != "--base-columns"]
    if len(args) != 2:
        sys.exit(__doc__)
    base, label = args
    a, b = report(base), report(label)
    problems = []
    added = set()

    if set(a) != set(b):
        problems.append(f"site lists differ: -{sorted(set(a) - set(b))} +{sorted(set(b) - set(a))}")

    for name in sorted(set(a) & set(b)):
        ra, rb = a[name], b[name]
        cols = (set(ra) | set(rb)) - TIME_COLUMNS
        if base_columns:
            added |= set(rb) - set(ra)
            cols = set(ra) - TIME_COLUMNS
        for col in sorted(cols):
            if ra.get(col) != rb.get(col):
                problems.append(f"{name}: {col}: {ra.get(col)!r} -> {rb.get(col)!r}")
        for fname in FILES:
            fa, fb = ROOT / base / name / fname, ROOT / label / name / fname
            if not fa.exists() and not fb.exists():
                continue
            if fa.exists() != fb.exists():
                problems.append(f"{name}: {fname} exists only in one run")
                continue
            ta = denoise(fa.read_text(errors="replace"))
            tb = denoise(fb.read_text(errors="replace"))
            if fname in SORTED:
                ta, tb = sorted(ta), sorted(tb)
            if ta != tb:
                problems.append(f"{name}: {fname} differs")

    if added:
        print(f"columns only in {label} (not compared): {', '.join(sorted(added))}", file=sys.stderr)
    for p in problems:
        print(p)
    if problems:
        print(f"{len(problems)} difference(s) between {base} and {label}", file=sys.stderr)
        sys.exit(1)
    print(f"{base} == {label} (outside time columns)", file=sys.stderr)


if __name__ == "__main__":
    main()
