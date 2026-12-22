#!/bin/sh
# run_all_parallel.sh -- the same resolved suite set as `make run-all-tests`,
# built and run with a worker pool instead of one at a time.
#
# WHY IT EXISTS.  `make run-all-tests` is a single make recipe: one suite at a
# time, ~20 minutes for 181 suites on this machine.  Every parity unit needs a
# full-corpus gate, so that serial cost is paid dozens of times per session.
# This script is the measurement shortcut, NOT a replacement gate: it resolves
# the SAME tests/test_*.c glob, runs every suite through the SAME rb_verdict
# (via tools/run_one_suite.sh), writes the SAME tests/<stem>.log and
# verdicts/<stem>.json, and reports the same RED set.  `make run-all-tests`
# stays the canonical gate (it also runs check-suite-names and the data guard).
#
# PARALLEL SAFETY (measured, not assumed):
#   * each suite links its own binary rb_engine_t_<stem> and writes its own
#     tests/<stem>.log + verdicts/<stem>.json -- no shared output names;
#   * the only suites that write files at all are harness_self (fixed probe TU
#     names in cwd) and deck_parser (its own fixture path); no suite is run
#     twice, so nothing collides;
#   * every suite is a separate PROCESS with its own GameState and copy pool;
#   * the data blobs are opened read-only.
# The OBJ_LIB build is done first, with -j, before any suite links.
#
# USAGE
#   bash tools/run_all_parallel.sh [workers] [summary-file]
#     workers  default 4. Higher values (8+) have been measured to trip the
#              MSYS2 toolchain's per-process resource limits during the link
#              step (spurious "out of memory allocating" / CreateFileMapping
#              BUILD REDs); run_one_suite.sh retries those, but 4 is the safe
#              default on this host.
# Exit status: 0 only when every suite PASSED (same as run-all-tests).
set -u
W=${1:-4}
SUM=${2:-}
[ -n "$SUM" ] && : > "$SUM"
say() { if [ -n "$SUM" ]; then echo "$*" | tee -a "$SUM"; else echo "$*"; fi; }

make -j"$W" all rb_verdict >/dev/null || { say "BUILD RED: lib"; exit 1; }

n_suites=$(ls tests/test_*.c | wc -l)
say "=== PARALLEL SWEEP: $n_suites suites, $W workers ==="
OUT=tests/_parallel_sweep.out
: > "$OUT"
# POSIX worker pool (no xargs -P: MSYS2's xargs aborts on long arg_max here).
active=0
for f in tests/test_*.c; do
    RB_NO_AUTOBUILD=1 sh tools/run_one_suite.sh "$f" >> "$OUT" 2>&1 &
    active=$((active + 1))
    if [ "$active" -ge "$W" ]; then wait; active=0; fi
done
wait
while IFS= read -r line; do say "$line"; done < "$OUT"
reds=$(grep -c '^RED:\|^BUILD RED:\|^INCONCLUSIVE:' "$OUT" 2>/dev/null || true)
[ -z "$reds" ] && reds=0
rm -f "$OUT"
passed=$((n_suites - reds))
say "=== parallel sweep: $passed PASSED, $reds RED/INCONCLUSIVE ==="
if [ "$reds" -eq 0 ]; then say "ALL SUITES GREEN"; exit 0; fi
say "SOME SUITES RED (or inconclusive)"
exit 1
