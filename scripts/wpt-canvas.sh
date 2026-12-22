#!/usr/bin/env bash
# WPT canvas tests (docs/wpt-reftest.md "testharness 테스트").
#
#   scripts/wpt-canvas.sh fetch                 pinned WPT checkout + canvas folders
#   scripts/wpt-canvas.sh run <label> [dir…]    run, compare to expectations
#   scripts/wpt-canvas.sh update <label>        that run → expectations file
#
# The same checkout and pinned revision as scripts/wpt-reftest.sh; `run`
# writes compat-cache/wpt-runs/<label>/results.tsv.
set -euo pipefail
cd "$(dirname "$0")/.."

WPT_DIR=${WPT_DIR:-$PWD/compat-cache/wpt}
EXPECT=scripts/wpt-canvas-expectations.tsv
DEFAULT_DIRS=(html/canvas/element)
SUPPORT_DIRS=(html/canvas/resources html/canvas/tools)

usage() { echo "usage: $0 fetch | run <label> [dir…] | update <label>" >&2; exit 2; }
label_ok() { [[ ${1:-} =~ ^[A-Za-z0-9._-]+$ ]] || usage; }

case ${1:-} in
    fetch)
        scripts/wpt-reftest.sh fetch
        git -C "$WPT_DIR" sparse-checkout add "${DEFAULT_DIRS[@]}" "${SUPPORT_DIRS[@]}"
        ;;
    run)
        label_ok "${2:-}"
        label=$2
        shift 2
        dirs=("$@")
        ((${#dirs[@]})) || dirs=("${DEFAULT_DIRS[@]}")
        [[ -d $WPT_DIR/html/canvas ]] || { echo "no canvas tests in $WPT_DIR — run: $0 fetch" >&2; exit 1; }
        cargo build --release -p mb-agent --example wpt_testharness
        out=compat-cache/wpt-runs/$label
        mkdir -p "$out"
        target/release/examples/wpt_testharness "$WPT_DIR" "$out" --expect "$EXPECT" "${dirs[@]}"
        ;;
    update)
        label_ok "${2:-}"
        results=compat-cache/wpt-runs/$2/results.tsv
        [[ -f $results ]] || { echo "no run $2 ($results)" >&2; exit 1; }
        {
            echo "# WPT canvas expectations — scripts/wpt-canvas.sh update $2."
            echo "# path<TAB>status. Regenerate with update, never by hand (docs/wpt-reftest.md)."
            cut -f1,2 "$results" | grep -v '^path	'
        } >"$EXPECT"
        echo "wrote $EXPECT ($(grep -vc '^#' "$EXPECT") tests)" >&2
        ;;
    *) usage ;;
esac
