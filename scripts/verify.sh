#!/usr/bin/env bash
# Round 5.5 verification protocol (docs/compat-round5.5.md "검증 프로토콜").
#
#   scripts/verify.sh <label> [--base <label>] [--corpus-base <label>] [--corpus]
#                     [--added-tests] [--base-columns]
#
# --base (default r55-base): the label whose test list and corpus run this
# one must equal. --corpus-base overrides the corpus side only (the
# baseline itself: `verify.sh r55-base --corpus-base r5-final --corpus`).
#
# 1. tests: `cargo test --workspace` passes; the multiset of test-name last
#    segments (from `-- --list`, ignored tests included) is saved to
#    compat-cache/verify/<label>-tests.txt (git-ignored, survives
#    `cargo clean`) and compared with the base's list. When label == base
#    the list is only recorded; otherwise a missing base list is an error.
#    Crate renames and module moves change test paths but never the last
#    segment, so a test silently dropped by a missing `mod` line shows up.
# 2. clippy -D warnings, fmt --check.
# 3. no compat-cache file is tracked.
# 4. with --corpus: offline corpus run <label>, then
#    scripts/compat-compare.py <base> <label> decides (columns outside time,
#    per-site files equal after the known-noise filters). The unfiltered
#    `compat-corpus.sh diff` is printed first, for information only — a page
#    that renders today's date makes it differ across days.
#
# Round 6 step 0 (docs/compat-round6.md): --added-tests lets step 1 pass
# when the label's test names are the base's plus new ones (printed) — a
# commit that adds tests and changes nothing else; --base-columns makes
# step 4 compare only the base report's columns (a probe that added
# columns — compat-compare.py --base-columns).
#
# Stops at the first failure. Never touches the network: the corpus step
# forces MB_NET_CACHE_OFFLINE=1.
set -euo pipefail
cd "$(dirname "$0")/.."

label= base=r55-base corpus_base= corpus=0 added_tests=0 base_columns=
while (($#)); do
    case $1 in
        --base) base=$2; shift 2 ;;
        --corpus-base) corpus_base=$2; shift 2 ;;
        --corpus) corpus=1; shift ;;
        --added-tests) added_tests=1; shift ;;
        --base-columns) base_columns=--base-columns; shift ;;
        -*) echo "unknown flag $1" >&2; exit 2 ;;
        *) label=$1; shift ;;
    esac
done
[[ $label =~ ^[A-Za-z0-9._-]+$ ]] || { echo "usage: $0 <label> [--base <label>] [--corpus-base <label>] [--corpus] [--added-tests] [--base-columns]" >&2; exit 2; }
corpus_base=${corpus_base:-$base}

out=compat-cache/verify
mkdir -p "$out"
step() { printf '\n== %s\n' "$*" >&2; }

step "1. cargo test --workspace"
cargo test --workspace 2>&1 | tee "$out/$label-test.log" >/dev/null || {
    grep -E "^test .* FAILED|panicked|error(\[|:)" "$out/$label-test.log" | head -40 >&2
    echo "tests failed — log: $out/$label-test.log" >&2
    exit 1
}
passed=$(grep -E "^test result: ok\." "$out/$label-test.log" | sed -E 's/.* ([0-9]+) passed.*/\1/' | paste -sd+ - | bc)
echo "passed: $passed" | tee "$out/$label-passed.txt" >&2

cargo test --workspace -- --list 2>/dev/null |
    { grep -E ': (test|bench)$' || true; } | sed -E 's/: (test|bench)$//; s/.*:://' | sort >"$out/$label-tests.txt"
[[ -s $out/$label-tests.txt ]] || { echo "empty test list from cargo test -- --list" >&2; exit 1; }
echo "test names: $(wc -l <"$out/$label-tests.txt" | tr -d ' ') ($(uniq -d "$out/$label-tests.txt" | wc -l | tr -d ' ') repeated), sha $(shasum "$out/$label-tests.txt" | cut -c1-12)" >&2
if [[ $label != "$base" ]]; then
    [[ -f $out/$base-tests.txt ]] || { echo "no recorded test list for base $base ($out/$base-tests.txt)" >&2; exit 1; }
    base_passed=$(cut -d' ' -f2 "$out/$base-passed.txt")
    if ((added_tests)); then
        # Every base name still there (multiset), the rest printed as added.
        missing=$(comm -23 "$out/$base-tests.txt" "$out/$label-tests.txt")
        [[ -z $missing ]] || { echo "tests missing from $base:" >&2; echo "$missing" >&2; exit 1; }
        comm -13 "$out/$base-tests.txt" "$out/$label-tests.txt" >"$out/$label-tests.diff"
        echo "added tests ($(grep -c . "$out/$label-tests.diff" || true)):" >&2
        sed 's/^/  + /' "$out/$label-tests.diff" >&2
        ((passed >= base_passed)) || { echo "passed $passed < $base $base_passed" >&2; exit 1; }
        echo "base tests kept; passed $base_passed -> $passed" >&2
    else
        if ! diff "$out/$base-tests.txt" "$out/$label-tests.txt" >"$out/$label-tests.diff"; then
            echo "test-name multiset differs from $base:" >&2
            cat "$out/$label-tests.diff" >&2
            exit 1
        fi
        [[ $passed == "$base_passed" ]] || { echo "passed $passed != $base $base_passed" >&2; exit 1; }
        echo "same tests as $base" >&2
    fi
fi

step "2. clippy + fmt"
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check

step "3. no tracked compat-cache files"
tracked=$(git ls-files | grep -c compat-cache || true)
[[ $tracked == 0 ]] || { echo "$tracked compat-cache file(s) tracked" >&2; exit 1; }

if ((corpus)); then
    step "4. offline corpus run $label"
    export MB_NET_CACHE=${MB_NET_CACHE:-$PWD/compat-cache/net}
    export MB_NET_CACHE_OFFLINE=1
    scripts/compat-corpus.sh run "$label" >/dev/null
    if [[ $label != "$corpus_base" ]]; then
        d=$(scripts/compat-corpus.sh diff "$corpus_base" "$label")
        [[ -z $d ]] || { echo "$d" >&2; echo "(unfiltered element diff vs $corpus_base — information only)" >&2; }
        python3 scripts/compat-compare.py $base_columns "$corpus_base" "$label"
    fi
fi

echo "verify $label: ok" >&2
