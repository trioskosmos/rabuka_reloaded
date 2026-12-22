#!/bin/sh
# run_one_suite.sh -- build + run ONE suite exactly the way `make run-all-tests`
# does (same cc flags, same rb_verdict, same tests/<stem>.log), for the
# parallel driver tools/run_all_parallel.sh.
#
#   usage: tools/run_one_suite.sh tests/test_<stem>.c
#
# Prints one of:
#   RED: <stem> (tests/<stem>.log)
#   BUILD RED: <stem>
#   INCONCLUSIVE: <stem> -- NO VERDICT LINE (died on a signal?)
# and prints nothing on a green suite (the driver counts the rest as passed).
#
# STALE OBJECTS: the link uses the prebuilt src/**/*.o. Before linking this
# script checks `make -q all rb_verdict` and rebuilds when any source/header is
# newer than its object (a single writer at a time via tools/.build.lock), so
# editing a .c and re-running one suite no longer links the old object.
# Set RB_NO_AUTOBUILD=1 to skip that check when the caller already built.
set -u
ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT" || exit 1
f=$1
stem=$(basename "$f" .c); stem=${stem#test_}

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

# The linked test binary lives on the LOCAL temp disk, not in the workspace:
# the workspace is under OneDrive, and launching a freshly written 4 MB exe
# from there measured 0.75 s wall (mostly sys) per suite versus 0.07 s from
# %TEMP% -- plus every binary written into the repo triggers a sync scan.
# The log still lands at tests/<stem>.log (small text, read by the sweep).
BIN_DIR=${RB_TEST_TMP:-/tmp/rb_tests}
mkdir -p "$BIN_DIR"
# The MSYS2 gcc does not share Git Bash's /tmp mount, so hand it the Windows
# path (C:/Users/.../Temp/...); a POSIX /tmp/... path fails with "cannot open
# output file".
BIN_DIR=$(cygpath -m "$BIN_DIR" 2>/dev/null || echo "$BIN_DIR")
BIN="$BIN_DIR/rb_engine_t_$stem"

rm -f "$BIN"
try=0
while :; do
    if cc -std=c11 -O2 -Wall -Iinclude -Isrc -Isrc/core/generated \
            -Wl,--stack,33554432 -o "$BIN" \
            $(ls src/ability/*.o src/ability/effects/*.o src/core/*.o \
                 src/core/generated/*.o src/game/*.o src/turn/*.o src/*.o \
                 2>/dev/null | grep -v 'src/main\.o$') "$f" \
            > "tests/$stem.log" 2>&1; then
        break
    fi
    # MSYS2/cygwin toolchain transient resource failures under a worker pool
    # ("out of memory allocating", "Resource temporarily unavailable",
    # "can't create .ccwrap_*.o", "CreateFileMapping"): retry, do not report
    # a false BUILD RED.
    if [ "$try" -lt 2 ] && grep -qE "out of memory|Resource temporarily unavailable|can't create|CreateFileMapping|fatal error - " "tests/$stem.log"; then
        try=$((try + 1))
        sleep 1
        continue
    fi
    echo "BUILD RED: $stem"
    rm -f "$BIN"
    exit 1
done
./rb_verdict "$BIN" "$stem" 2>&1 | head -c 67108864 > "tests/$stem.log"
if grep -q '^PASSED' "tests/$stem.log"; then
    :
elif grep -q '^FAILED' "tests/$stem.log"; then
    echo "RED: $stem (tests/$stem.log)"
else
    echo "INCONCLUSIVE: $stem -- NO VERDICT LINE (died on a signal?)"
fi
rm -f "$BIN"
exit 0
