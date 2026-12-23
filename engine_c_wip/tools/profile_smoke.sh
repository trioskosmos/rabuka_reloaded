#!/usr/bin/env bash
# profile_smoke.sh -- build the engine in a throwaway tree with a low-RAM
# profile and run a few suites against it, proving the compile-time knobs
# actually produce a working engine (not just a compiling one).
#
#   usage: bash tools/profile_smoke.sh [suite-stem ...]
#   env:   PROFILE_CFLAGS  extra defines (default: compact profile below)
#
# Default profile: -DRB_COMPACT_STATE (Rust's compact_state rule-log bound,
# 60 x 128) and -DRB_FREED_EFFECT_RING=0 (the UAF diagnostic ring compiled
# out). The host tree and its parity corpus keep the default profile; this
# script never writes to the workspace -- it copies the sources to a temp
# directory and builds there (the Makefile puts .o next to .c).
#
# Default suites: harness_self (struct/stack pins), parity_char2,
# parity_small_clusters. Add more as arguments, e.g.:
#   bash tools/profile_smoke.sh harness_self parity_state_per_card
set -u
ROOT=$(cd "${0%/*}/.." && pwd)
cd "$ROOT" || exit 1

SUITES=("$@")
if [ "${#SUITES[@]}" -eq 0 ]; then
    SUITES=(harness_self parity_char2 parity_small_clusters)
fi
PROFILE=${PROFILE_CFLAGS:-"-DRB_COMPACT_STATE -DRB_FREED_EFFECT_RING=0"}

TMP=$(mktemp -d "${TMPDIR:-/tmp}/rb_profile.XXXXXX") || exit 1
cleanup() { [ "${KEEP_PROFILE_TMP:-0}" = 1 ] || rm -rf "$TMP"; }
trap cleanup EXIT

tar -cf - --exclude='*.o' --exclude='*.exe' --exclude='*.log' \
    --exclude='verdicts' --exclude='research' \
    src include tests tools Makefile \
    | (cd "$TMP" && tar -xf -) || { echo "profile_smoke: copy failed"; exit 1; }
if [ ! -f "$ROOT/rb_verdict.exe" ]; then
    echo "profile_smoke: rb_verdict.exe missing (build the host tree first)"
    exit 1
fi
cp "$ROOT/rb_verdict.exe" "$TMP/rb_verdict.exe" || exit 1

cd "$TMP" || exit 1
. tools/ccwrap/env.sh
CFLAGS_P="-std=c11 -O1 -Wall -Iinclude -Isrc -Isrc/core/generated $PROFILE"
echo "=== profile build: $PROFILE ==="
if ! make -j6 all rb_verdict CFLAGS="$CFLAGS_P" > build.log 2>&1; then
    echo "BUILD RED: profile engine"
    tail -20 build.log
    KEEP_PROFILE_TMP=1
    exit 1
fi

fail=0
for t in "${SUITES[@]}"; do
    if ! make t-nogate T="$t" CFLAGS="$CFLAGS_P" > "run_$t.log" 2>&1; then
        echo "RED: $t (build or run failed)"
        tail -20 "run_$t.log"
        fail=1
        continue
    fi
    if grep -q '^PASSED' "run_$t.log"; then
        echo "PASSED: $t"
    else
        echo "RED: $t (no verdict line)"
        tail -20 "run_$t.log"
        fail=1
    fi
done

if [ "$fail" -eq 0 ]; then
    echo "=== profile smoke: ALL ${#SUITES[@]} SUITES PASSED ==="
    exit 0
fi
echo "=== profile smoke: FAILED (temp tree kept at $TMP) ==="
KEEP_PROFILE_TMP=1
exit 1
