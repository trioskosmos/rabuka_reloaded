#!/usr/bin/env bash
# run_all_parallel.sh -- run a suite set through the same rb_verdict path as
# `make run-all-tests`, with a rolling worker pool and tiered selection.
#
# TIERS (see TESTING.md):
#   default        GATE tier: every tests/test_*.c EXCEPT the two full-match
#                  soak suites and coverage_gate, then coverage_gate LAST over
#                  the fresh verdicts. This is the pre-commit parity gate.
#   --with-soak    GATE tier + test_match_soak + test_multi_match_soak, then
#                  coverage_gate.
#   --all          every tests/test_*.c (soak included), coverage_gate last.
#   --only-soak    just the two soak suites (no coverage_gate).
#   --only <pat>   only suites whose stem contains <pat> (inner-loop helper;
#                  no coverage_gate).
#
# WHY IT EXISTS.  `make run-all-tests` is a single make recipe: one suite at a
# time, ~20 minutes for 181 suites on this machine.  Every parity unit needs a
# full-corpus gate, so that serial cost is paid dozens of times per session.
# This script resolves the SAME tests/test_*.c glob, runs every selected suite
# through the SAME rb_verdict (via tools/run_one_suite.sh), writes the SAME
# tests/<stem>.log and verdicts/<stem>.json, and reports the same RED set.
# `make run-all-tests` stays the canonical serial gate.
#
# ENGINE SHARED IMAGE: the engine objects are linked once into
# $RB_TEST_CACHE/rabuka.dll + librabuka.a before the pool starts; test
# binaries link only the small import lib (~120 KB) and stay cached across
# engine edits, so only the DLL is rebuilt when a src/*.c changes.
#
# ROLLING POOL: `wait -n` starts the next suite the moment any worker
# finishes. Workers default to 6 (12 cores on this host; 8+ trips MSYS2
# fork/resource limits, measured as cygheap/fork failures and false REDs).
#
# USAGE
#   bash tools/run_all_parallel.sh [--all|--with-soak|--only-soak|--only <pat>]
#                                  [workers] [summary-file]
# Exit status: 0 only when every selected suite PASSED.
set -u
MODE=gate
PAT=""
W=""
SUM=""
while [ $# -gt 0 ]; do
    case "$1" in
        --all) MODE=all ;;
        --with-soak) MODE=withsoak ;;
        --only-soak) MODE=onlysoak ;;
        --only) MODE=only; shift; PAT=${1:-} ;;
        -h|--help) sed -n '2,38p' "$0"; exit 0 ;;
        *) if [ -z "$W" ]; then W=$1; elif [ -z "$SUM" ]; then SUM=$1; fi ;;
    esac
    shift
done
W=${W:-6}
[ -n "$SUM" ] && : > "$SUM"
say() { if [ -n "$SUM" ]; then echo "$*" | tee -a "$SUM"; else echo "$*"; fi; }

# Wrong-card identity check (ENGINE_STRATEGY 8.3 item 9): a test file that
# stages confusable card numbers (bp2 vs pb2 are DIFFERENT cards sharing
# character + number) without pinning identity can silently test the wrong
# card. tools/check_wrong_cards.py is the C corpus's own scan (the Rust smell
# lives in cards/test_inventory.py). Cheap, source-only, so it runs before the
# sweep; --only / --only-soak are inner-loop modes and skip it.
case "$MODE" in
    gate|withsoak|all)
        if command -v py >/dev/null 2>&1; then PY="py -3";
        elif command -v python3 >/dev/null 2>&1; then PY="python3";
        elif command -v python >/dev/null 2>&1; then PY="python";
        else say "BUILD RED: no python for the wrong-card check"; exit 1; fi
        if ! $PY tools/check_wrong_cards.py > /tmp/rb_wrong_cards.out 2>&1; then
            cat /tmp/rb_wrong_cards.out
            say "WRONG-CARD CHECK FAILED"
            exit 1
        fi
        say "wrong-card check: $(tail -n 1 /tmp/rb_wrong_cards.out)"
        ;;
esac

make -j"$W" all rb_verdict >/dev/null || { say "BUILD RED: lib"; exit 1; }

CACHE_DIR=${RB_TEST_CACHE:-/tmp/rb_test_cache}
mkdir -p "$CACHE_DIR"
CACHE_WIN=$(cygpath -m "$CACHE_DIR" 2>/dev/null || echo "$CACHE_DIR")
DLL="$CACHE_DIR/rabuka.dll"
IMPLIB="$CACHE_DIR/librabuka.a"
OBJS=$(ls src/ability/*.o src/ability/condition/*.o src/ability/choice/*.o \
    src/ability/effects/*.o src/core/*.o \
    src/core/generated/*.o src/game/*.o src/turn/*.o src/*.o \
    2>/dev/null | grep -v 'src/main\.o$')

# Rebuild the shared image only when an engine object is newer than it.
need=0
if [ ! -f "$DLL" ] || [ ! -f "$IMPLIB" ]; then
    need=1
else
    for o in $OBJS; do
        if [ "$o" -nt "$DLL" ]; then need=1; break; fi
    done
fi
if [ "$need" = 1 ]; then
    cc -shared -o "$CACHE_WIN/rabuka.dll" $OBJS \
        -Wl,--out-implib,"$CACHE_WIN/librabuka.a" -Wl,--export-all-symbols \
        >/dev/null || { say "BUILD RED: shared image"; exit 1; }
fi

# Compile-flag / header stamp: a flag OR header change invalidates cached test
# binaries. Test binaries embed struct offsets from the headers, so a header
# edit without a test-source edit (e.g. removing a field from RbQueueEntry)
# MUST relink them — otherwise every cached exe disagrees with the rebuilt
# rabuka.dll about GameState's layout and the whole sweep goes RED.
FLAGS_STAMP='c11|O1|O2soak|dll1'
stale=0
if [ ! -f "$CACHE_DIR/.flags" ] || [ "$(cat "$CACHE_DIR/.flags" 2>/dev/null)" != "$FLAGS_STAMP" ]; then
    stale=1
else
    for h in include/*.h include/*/*.h tests/*.h tests/ported/*.h \
             src/core/generated/*.h src/core/generated/*.c; do
        [ -e "$h" ] || continue
        if [ "$h" -nt "$CACHE_DIR/.flags" ]; then stale=1; break; fi
    done
fi
if [ "$stale" = 1 ]; then
    rm -f "$CACHE_DIR"/*.exe
    printf '%s' "$FLAGS_STAMP" > "$CACHE_DIR/.flags"
fi

export RB_TEST_CACHE="$CACHE_DIR" RB_CACHE_WIN="$CACHE_WIN"
export RB_NO_AUTOBUILD=1 RB_TIMING=1

# Build the selection.
LIST=()
RUN_CG=0
for f in tests/test_*.c; do
    stem=${f##*/}; stem=${stem%.c}; stem=${stem#test_}
    case "$MODE" in
        gate)
            case "$stem" in
                match_soak|multi_match_soak|coverage_gate) continue ;;
            esac
            LIST+=("$f") ;;
        withsoak)
            case "$stem" in coverage_gate) continue ;; esac
            LIST+=("$f") ;;
        all)
            case "$stem" in coverage_gate) continue ;; esac
            LIST+=("$f") ;;
        onlysoak)
            case "$stem" in match_soak|multi_match_soak) LIST+=("$f") ;; esac ;;
        only)
            case "$stem" in *"$PAT"*) LIST+=("$f") ;; esac ;;
    esac
done
case "$MODE" in gate|withsoak|all) RUN_CG=1 ;; esac

# Clean up any stale .lock_* directories left behind by killed prior runs.
reclaimed=0
for ldir in "$CACHE_DIR"/.lock_*; do
    [ -d "$ldir" ] || continue
    lpid=""
    [ -f "$ldir/pid" ] && IFS= read -r lpid < "$ldir/pid" 2>/dev/null || true
    if [ -z "$lpid" ] || ! kill -0 "$lpid" 2>/dev/null; then
        rm -rf "$ldir" 2>/dev/null || true
        reclaimed=$((reclaimed + 1))
    fi
done
if [ "$reclaimed" -gt 0 ]; then
    say "reclaimed $reclaimed stale suite lock(s) in $CACHE_DIR"
fi

n_suites=${#LIST[@]}
say "=== PARALLEL SWEEP ($MODE): $n_suites suites + ${RUN_CG} coverage_gate, $W workers ==="
OUT=tests/_parallel_sweep.out
: > "$OUT"
T_START=$SECONDS
LAST_PROG=$SECONDS
LAST_DONE=0
PROG_DIR="$CACHE_DIR/.prog_$$"
mkdir -p "$PROG_DIR"
trap 'rm -rf "$PROG_DIR" 2>/dev/null' EXIT

report_progress() {
    local now=$SECONDS
    local done_n=0
    for pf in "$PROG_DIR"/*; do
        [ -e "$pf" ] && done_n=$((done_n + 1))
    done
    local red_n
    red_n=$(grep -c '^RED:\|^BUILD RED:\|^INCONCLUSIVE:' "$OUT" 2>/dev/null || true)
    [ -z "$red_n" ] && red_n=0
    local active_n
    active_n=$(jobs -rp | wc -l)
    if [ "$done_n" -ne "$LAST_DONE" ] || [ $((now - LAST_PROG)) -ge 5 ]; then
        local stall=""
        if [ "$done_n" -eq "$LAST_DONE" ] && [ $((now - LAST_PROG)) -ge 15 ]; then
            stall=" [STALL WARNING: no completions for $((now - LAST_PROG))s]"
        fi
        printf '  [%3d/%d | %d red | %d active | %ds]%s\n' \
            "$done_n" "$n_suites" "$red_n" "$active_n" "$((now - T_START))" "$stall"
        LAST_DONE=$done_n
        LAST_PROG=$now
    fi
}

for f in "${LIST[@]}"; do
    stem=${f##*/}; stem=${stem%.c}; stem=${stem#test_}
    (
        res=$(sh tools/run_one_suite.sh "$f" 2>&1)
        printf '%s\n' "$res" >> "$OUT"
        # Print failures/warnings immediately instead of hiding them until the end.
        printf '%s\n' "$res" | grep -E '^(RED:|BUILD RED:|INCONCLUSIVE:|NOTE:|WAITING:)' || true
        : > "$PROG_DIR/$stem"
    ) &
    while [ "$(jobs -rp | wc -l)" -ge "$W" ]; do
        wait -n 2>/dev/null || break
        report_progress
    done
done
while [ "$(jobs -rp | wc -l)" -gt 0 ]; do
    wait -n 2>/dev/null || break
    report_progress
done
wait
# coverage_gate is a meta-test over verdicts/*.json: it only makes sense after
# the sweep has written fresh verdicts, so it runs last and alone.
if [ "$RUN_CG" = 1 ]; then
    say "running coverage_gate..."
    sh tools/run_one_suite.sh tests/test_coverage_gate.c >> "$OUT" 2>&1
    n_suites=$((n_suites + 1))
fi
while IFS= read -r line; do
    case "$line" in TIME\ *) ;; *) say "$line" ;; esac
done < "$OUT"
echo "--- slowest suites ---"
grep '^TIME ' "$OUT" | sort -k2 -rn | head -8 | while read -r _ ms stem; do echo "  ${ms} ms  $stem"; done
reds=$(grep -c '^RED:\|^BUILD RED:\|^INCONCLUSIVE:' "$OUT" 2>/dev/null || true)
[ -z "$reds" ] && reds=0
rm -f "$OUT"
passed=$((n_suites - reds))
say "=== parallel sweep: $passed PASSED, $reds RED/INCONCLUSIVE ==="
if [ "$reds" -eq 0 ]; then say "ALL SUITES GREEN"; exit 0; fi
say "SOME SUITES RED (or inconclusive)"
exit 1
