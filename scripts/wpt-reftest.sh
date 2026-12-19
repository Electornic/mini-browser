#!/usr/bin/env bash
# WPT reftest runner driver (docs/wpt-reftest.md).
#
#   scripts/wpt-reftest.sh fetch                 pinned WPT sparse checkout
#   scripts/wpt-reftest.sh run <label> [dir…]    run, compare to expectations
#   scripts/wpt-reftest.sh update <label>        that run → expectations file
#
# The checkout lives in compat-cache/wpt (git-ignored; WPT_DIR overrides).
# WPT files are never committed here: the pinned revision below plus the
# sparse folder list is what makes a run reproducible. Change WPT_REV only
# together with a fresh `update` (the expectations name test paths of that
# revision).
#
# `run` builds the release example, renders every reftest under the
# folders (default: DEFAULT_DIRS) at 800×600 and writes
# compat-cache/wpt-runs/<label>/{results.tsv,summary.tsv}; with the
# expectations file it prints what newly passes / newly fails. Never
# touches the network except `fetch`.
set -euo pipefail
cd "$(dirname "$0")/.."

WPT_REV=74846a081d792ea143b2ec6861b4f4e2abed79ca # main, 2026-12-19
WPT_URL=https://github.com/web-platform-tests/wpt
WPT_DIR=${WPT_DIR:-$PWD/compat-cache/wpt}
EXPECT=scripts/wpt-expectations.tsv
DEFAULT_DIRS=(css/css-flexbox css/CSS2/box-display css/CSS2/floats css/CSS2/normal-flow)
# What the tests load besides their own folders: shared references and
# support files, Ahem, reftest-wait helpers, images.
SUPPORT_DIRS=(css/reference css/support css/CSS2/reference css/CSS2/support css/CSS2/positioning
    css/CSS2/tables/reference fonts common images resources)

usage() { echo "usage: $0 fetch | run <label> [dir…] | update <label>" >&2; exit 2; }
label_ok() { [[ ${1:-} =~ ^[A-Za-z0-9._-]+$ ]] || usage; }

case ${1:-} in
    fetch)
        if [[ ! -d $WPT_DIR/.git ]]; then
            git clone --filter=blob:none --no-checkout --sparse "$WPT_URL" "$WPT_DIR"
        fi
        git -C "$WPT_DIR" sparse-checkout set "${DEFAULT_DIRS[@]}" "${SUPPORT_DIRS[@]}"
        git -C "$WPT_DIR" fetch --depth 1 origin "$WPT_REV"
        git -C "$WPT_DIR" -c advice.detachedHead=false checkout "$WPT_REV"
        echo "WPT $WPT_REV at $WPT_DIR" >&2
        ;;
    run)
        label_ok "${2:-}"
        label=$2
        shift 2
        dirs=("$@")
        ((${#dirs[@]})) || dirs=("${DEFAULT_DIRS[@]}")
        [[ -d $WPT_DIR/.git ]] || { echo "no WPT checkout at $WPT_DIR — run: $0 fetch" >&2; exit 1; }
        have=$(git -C "$WPT_DIR" rev-parse HEAD)
        [[ $have == "$WPT_REV" ]] || echo "warning: WPT checkout is $have, pinned $WPT_REV" >&2
        cargo build --release -p mb-agent --example wpt_reftest
        out=compat-cache/wpt-runs/$label
        mkdir -p "$out"
        target/release/examples/wpt_reftest "$WPT_DIR" "$out" --expect "$EXPECT" "${dirs[@]}"
        ;;
    update)
        label_ok "${2:-}"
        results=compat-cache/wpt-runs/$2/results.tsv
        [[ -f $results ]] || { echo "no run $2 ($results)" >&2; exit 1; }
        {
            echo "# WPT reftest expectations — scripts/wpt-reftest.sh update $2 (WPT $WPT_REV)."
            echo "# path<TAB>status. Regenerate with update, never by hand (docs/wpt-reftest.md)."
            cut -f1,2 "$results" | grep -v '^path	'
        } >"$EXPECT"
        echo "wrote $EXPECT ($(grep -vc '^#' "$EXPECT") tests)" >&2
        ;;
    *) usage ;;
esac
