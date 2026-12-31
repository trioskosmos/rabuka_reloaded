#!/usr/bin/env bash
# run_one_suite.sh -- build + run ONE suite the same way `make run-all-tests`
# does (same verdict tool, same tests/<stem>.log), for the parallel driver
# tools/run_all_parallel.sh.
#
#   usage: tools/run_one_suite.sh tests/test_<stem>.c
#
# Prints one of:
#   RED: <stem> (tests/<stem>.log)
#   BUILD RED: <stem>
#   INCONCLUSIVE: <stem> -- NO VERDICT LINE (died on a signal?)
# and prints nothing on a green suite (the driver counts the rest as passed).
# With RB_TIMING=1 also prints "TIME <ms> <stem>".
#
# FAST PATH (why this is not a `gcc *.o` per suite):
#   * The engine is linked ONCE as rabuka.dll + librabuka.a in $RB_TEST_CACHE
#     (the driver builds it). A test binary only links the small import lib,
#     so it is ~120 KB instead of 1.7 MB and does not need relinking when an
#     engine .c changes -- only the DLL is rebuilt.
#   * Linked test binaries are cached at $RB_TEST_CACHE/<stem>.exe and reused
#     while the test source is older than the binary (bash -nt, no fork).
#   * The script uses bash builtins instead of Cygwin forks (basename/dirname/
#     ls/cksum/date): each fork on Windows costs ~0.2-0.5 s and there were
#     ~12 per suite.
set -u
ROOT=$(cd "${0%/*}/.." && pwd)
cd "$ROOT" || exit 1
f=$1
stem=${f##*/}; stem=${stem%.c}; stem=${stem#test_}
T0=${EPOCHREALTIME:-0}

if [ "${RB_NO_AUTOBUILD:-0}" != "1" ]; then
    if ! make -q all rb_verdict >/dev/null 2>&1; then
        lock="$ROOT/tools/.build.lock"
        n=0
        while ! mkdir "$lock" 2>/dev/null; do
            n=$((n + 1))
            [ "$n" -gt 240 ] && break
            sleep 1
        done
        make -j"${RB_BUILD_JOBS:-4}" all rb_verdict >/dev/null 2>&1 || true
        rmdir "$lock" 2>/dev/null || true
    fi
fi

CACHE_DIR=${RB_TEST_CACHE:-/tmp/rb_test_cache}
if [ -z "${RB_CACHE_WIN:-}" ]; then
    mkdir -p "$CACHE_DIR"
    RB_CACHE_WIN=$(cygpath -m "$CACHE_DIR" 2>/dev/null || echo "$CACHE_DIR")
fi
CACHE_WIN=$RB_CACHE_WIN
BIN="$CACHE_DIR/${stem}.exe"

# ONE RUNNER PER SUITE, with PID-verified stale-lock reclamation so a killed
# previous run can NEVER leave behind a lock that silently stalls for 10 min.
SUITE_LOCK="$CACHE_DIR/.lock_$stem"
n_lock=0
while ! mkdir "$SUITE_LOCK" 2>/dev/null; do
    owner_pid=""
    [ -f "$SUITE_LOCK/pid" ] && IFS= read -r owner_pid < "$SUITE_LOCK/pid" 2>/dev/null || true
    if [ -n "$owner_pid" ]; then
        if ! kill -0 "$owner_pid" 2>/dev/null; then
            echo "NOTE: reclaimed stale lock for $stem (dead pid=$owner_pid)" >&2
            rm -rf "$SUITE_LOCK" 2>/dev/null || true
            continue
        fi
    elif [ "$n_lock" -ge 2 ]; then
        echo "NOTE: reclaimed orphan lock for $stem (no pid file)" >&2
        rm -rf "$SUITE_LOCK" 2>/dev/null || true
        continue
    fi
    n_lock=$((n_lock + 1))
    if [ $((n_lock % 10)) -eq 0 ]; then
        echo "WAITING: $stem lock held by pid=${owner_pid:-?} (${n_lock}s)" >&2
    fi
    if [ "$n_lock" -ge 60 ]; then
        echo "NOTE: force-breaking $stem lock after ${n_lock}s (pid=${owner_pid:-?})" >&2
        rm -rf "$SUITE_LOCK" 2>/dev/null || true
        continue
    fi
    sleep 1
done
printf '%s\n' "$$" > "$SUITE_LOCK/pid" 2>/dev/null || true
trap 'rm -rf "$SUITE_LOCK" 2>/dev/null' EXIT

# Heavy compute suites get -O2; everything else -O1 (test TU parse/codegen
# dominates a fresh sweep and -O1 compiles ~2x faster than -O2).
case "$stem" in
    match_soak|multi_match_soak|harness_self) OPT=-O2 ;;
    *) OPT=-O1 ;;
esac
CFLAGS_T="-std=c11 $OPT -Wall -Iinclude -Isrc -Isrc/core/generated"

run_verdict() {
    local tlim=${RB_SUITE_TIMEOUT:-60}
    case "$stem" in
        match_soak|multi_match_soak) tlim=${RB_SOAK_TIMEOUT:-300} ;;
    esac
    local rc=0
    if command -v timeout >/dev/null 2>&1; then
        timeout --kill-after=5 "$tlim" ./rb_verdict "$BIN" "$stem" > "tests/$stem.log" 2>&1 || rc=$?
    else
        ./rb_verdict "$BIN" "$stem" > "tests/$stem.log" 2>&1 || rc=$?
    fi
    if [ "$rc" -eq 124 ] || [ "$rc" -eq 137 ]; then
        echo "RED: $stem (TIMEOUT after ${tlim}s -- tests/$stem.log)"
    elif grep -q '^PASSED' "tests/$stem.log"; then
        :
    elif grep -q '^FAILED' "tests/$stem.log"; then
        echo "RED: $stem (tests/$stem.log)"
    else
        echo "INCONCLUSIVE: $stem -- NO VERDICT LINE (rc=$rc, died on a signal?)"
    fi
    if [ -n "${RB_TIMING:-}" ]; then
        local a=${T0/./} b=${EPOCHREALTIME:-$T0}
        b=${b/./}
        echo "TIME $(( (10#$b - 10#$a) / 1000 )) $stem"
    fi
}

if [ -f "$BIN" ] && [ ! "$f" -nt "$BIN" ]; then
    run_verdict
    exit 0
fi

# The engine shared image must exist (direct invocation without the driver).
# Serialise its creation: parallel workers all observe a fresh cache as empty
# and would otherwise run `cc -shared` concurrently on the same DLL/import lib.
if [ ! -f "$CACHE_DIR/librabuka.a" ] || [ ! -f "$CACHE_DIR/rabuka.dll" ]; then
    liblock="$CACHE_DIR/.lib.lock"
    n=0
    while ! mkdir "$liblock" 2>/dev/null; do
        n=$((n + 1))
        [ "$n" -gt 240 ] && break
        sleep 1
    done
    if [ ! -f "$CACHE_DIR/librabuka.a" ] || [ ! -f "$CACHE_DIR/rabuka.dll" ]; then
        OBJS=$(ls src/ability/*.o src/ability/condition/*.o src/ability/choice/*.o src/ability/effects/*.o src/core/*.o \
            src/core/generated/*.o src/game/*.o src/turn/*.o src/*.o \
            2>/dev/null | grep -v 'src/main\.o$')
        mkdir -p "$CACHE_DIR"
        cc -shared -o "$CACHE_WIN/rabuka.dll" $OBJS \
            -Wl,--out-implib,"$CACHE_WIN/librabuka.a" -Wl,--export-all-symbols \
            >/dev/null 2>&1 || { rmdir "$liblock" 2>/dev/null || true; echo "BUILD RED: $stem"; exit 1; }
    fi
    rmdir "$liblock" 2>/dev/null || true
fi

TMPO="$CACHE_WIN/${stem}_$$.o"
TMPBIN="$CACHE_WIN/${stem}_$$.exe"
rm -f "$TMPO" "$TMPBIN"
try=0
while :; do
    if cc $CFLAGS_T -c "$f" -o "$TMPO" > "tests/$stem.log" 2>&1 \
       && cc -Wl,--stack,33554432 -o "$TMPBIN" "$TMPO" "$CACHE_WIN/librabuka.a" \
            >> "tests/$stem.log" 2>&1; then
        break
    fi
    # MSYS2/cygwin transient resource failures under a worker pool: retry.
    if [ "$try" -lt 2 ] && grep -qE "out of memory|Resource temporarily unavailable|can't create|CreateFileMapping|fatal error - " "tests/$stem.log"; then
        try=$((try + 1))
        sleep 1
        continue
    fi
    echo "BUILD RED: $stem"
    rm -f "$TMPO" "$TMPBIN"
    exit 1
done
rm -f "$TMPO"
mv -f "$TMPBIN" "$BIN" 2>/dev/null || BIN="$TMPBIN"
run_verdict
[ "$BIN" = "$TMPBIN" ] || rm -f "$TMPBIN"
exit 0
