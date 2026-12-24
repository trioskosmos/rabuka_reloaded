#!/usr/bin/env bash
# profile_smoke.sh -- build the engine in a throwaway tree with each low-RAM
# profile and run a few suites against it, proving the compile-time knobs
# actually produce a working engine (not just a compiling one).
#
#   usage: bash tools/profile_smoke.sh [suite-stem ...]
#   env:   PROFILE_CFLAGS  run ONE custom profile with these defines
#          PROFILE_SET     space-separated subset of the default profile names
#                          (compact tiny tight); default: all three
#
# Default profiles (each is a separate throwaway build):
#   compact  -DRB_COMPACT_STATE -DRB_FREED_EFFECT_RING=0
#            Rust's compact_state rule-log bound (60 x 128) and the UAF
#            diagnostic ring compiled out.
#   tiny     -DRB_TINY_STATE -DRB_FREED_EFFECT_RING=0
#            Rust's GBA bound: no rule log at all (LOG_BOUND_RULE = 0).
#   tight    -DRB_COMPACT_STATE -DRB_FREED_EFFECT_RING=256
#            -DRB_MODS_TRACE_TEXT=64 -DRB_SNAPSHOT_CAP_MAX=64
#            -DRB_SI16_BITS=4 -DRB_PROBE_DROPPED_CAP=0 -DRB_PROBE_KEYS_CAP=0
#            every remaining knob at a non-default value that the measured
#            peaks allow (RB_SI16 slots 16 against a peak of 12; the snapshot
#            cap is a documented drop-on-overflow policy, not a crash; the
#            decode-audit probe tables are 245 760 B of .bss and are audit
#            scratch only -- RAM_AUDIT addendum 5; the rules side-table pool
#            is one entry, since a console match owns one GameState).
#
# The host tree and its parity corpus keep the default profile; this script
# never writes to the workspace -- it copies the sources to a temp directory
# and builds there (the Makefile puts .o next to .c).
#
# Default suites: harness_self (struct/stack pins), mechanics,
# decode_bytecode_shape (C-only invariants that exercise the engine under each
# low-RAM profile; all self-contained in the temp tree). Add more as arguments,
# e.g.:
#   bash tools/profile_smoke.sh harness_self vm_decode
set -u
ROOT=$(cd "${0%/*}/.." && pwd)
cd "$ROOT" || exit 1

SUITES=("$@")
if [ "${#SUITES[@]}" -eq 0 ]; then
    SUITES=(harness_self mechanics decode_bytecode_shape)
fi

if [ -n "${PROFILE_CFLAGS:-}" ]; then
    PROFILES=("custom:$PROFILE_CFLAGS")
else
    ALL_PROFILES=(
        "compact:-DRB_COMPACT_STATE -DRB_FREED_EFFECT_RING=0"
        "tiny:-DRB_TINY_STATE -DRB_FREED_EFFECT_RING=0"
        "tight:-DRB_COMPACT_STATE -DRB_FREED_EFFECT_RING=256 -DRB_MODS_TRACE_TEXT=64 -DRB_SNAPSHOT_CAP_MAX=64 -DRB_SI16_BITS=4 -DRB_PROBE_DROPPED_CAP=0 -DRB_PROBE_KEYS_CAP=0 -DRB_RULES_STATE_POOL=1"
    )
    PROFILES=()
    for p in "${ALL_PROFILES[@]}"; do
        name=${p%%:*}
        case " ${PROFILE_SET:-compact tiny tight} " in
            *" $name "*) PROFILES+=("$p") ;;
        esac
    done
fi

if [ ! -f "$ROOT/rb_verdict.exe" ]; then
    echo "profile_smoke: rb_verdict.exe missing (build the host tree first)"
    exit 1
fi

fail=0
keep=""
for profile in "${PROFILES[@]}"; do
    name=${profile%%:*}
    flags=${profile#*:}
    pfail=0
    TMP=$(mktemp -d "${TMPDIR:-/tmp}/rb_profile.XXXXXX") || exit 1

    tar -cf - --exclude='*.o' --exclude='*.exe' --exclude='*.log' \
        --exclude='verdicts' --exclude='research' \
        src include tests tools Makefile \
        | (cd "$TMP" && tar -xf -) || { echo "profile_smoke: copy failed"; rm -rf "$TMP"; exit 1; }
    cp "$ROOT/rb_verdict.exe" "$TMP/rb_verdict.exe" || { rm -rf "$TMP"; exit 1; }

    cd "$TMP" || exit 1
    . tools/ccwrap/env.sh
    # RB_PROFILE_BUILD tells harness_self this is a profile layout: its exact
    # host pin becomes a ceiling (a profile may shrink GameState, never grow).
    CFLAGS_P="-std=c11 -O1 -Wall -Iinclude -Isrc -Isrc/core/generated -DRB_PROFILE_BUILD=1 $flags"
    echo "=== profile [$name]: $flags ==="
    if ! make -j6 all rb_verdict CFLAGS="$CFLAGS_P" > build.log 2>&1; then
        echo "BUILD RED: profile [$name] engine"
        tail -20 build.log
        keep="$keep $TMP"
        fail=1
        cd "$ROOT" || exit 1
        continue
    fi

    for t in "${SUITES[@]}"; do
        if ! make t-nogate T="$t" CFLAGS="$CFLAGS_P" > "run_$t.log" 2>&1; then
            echo "RED: [$name] $t (build or run failed)"
            tail -20 "run_$t.log"
            pfail=1
            continue
        fi
        if grep -q '^PASSED' "run_$t.log"; then
            echo "PASSED: [$name] $t"
        else
            echo "RED: [$name] $t (no verdict line)"
            tail -20 "run_$t.log"
            pfail=1
        fi
    done

    [ "$pfail" -eq 0 ] || fail=1
    if [ "$pfail" -eq 0 ]; then
        rm -rf "$TMP"
    else
        keep="$keep $TMP"
    fi
    cd "$ROOT" || exit 1
done

if [ "$fail" -eq 0 ]; then
    echo "=== profile smoke: ALL ${#PROFILES[@]} PROFILES x ${#SUITES[@]} SUITES PASSED ==="
    exit 0
fi
echo "=== profile smoke: FAILED (temp trees kept:$keep) ==="
exit 1
