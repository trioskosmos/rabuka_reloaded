#!/bin/bash
# POSIX twin of run_parity.ps1: run one parity script through BOTH engines and
# diff the normalized dumps. Contract: docs/PARITY_HARNESS_DESIGN.md.
#
#   tools/parity/run_parity.sh [SCRIPT] [DECK1] [DECK2]
#       (default 01_ceremony_pass, mirror, mirror)
#
# Needs a C toolchain + make for engine_c_wip and cargo for engine. The MSYS
# bash on Windows is the verified environment; a Linux CI runner also needs a
# linker that accepts the Makefile's stack flag.
set -e
here="$(cd "$(dirname "$0")" && pwd)"
repo="$(cd "$here/../.." && pwd)"
script="${1:-01_ceremony_pass}"
deck="${2:-mirror}"
deck2_name="${3:-$deck}"
out="${TMPDIR:-/tmp}/rb_parity"
mkdir -p "$out"

deck1="$here/decks/$deck.txt"
deck2="$here/decks/$deck2_name.txt"
script="$here/scripts/$script.txt"

( cd "$repo/engine_c_wip" && make parity-dump >/dev/null && \
  ./rb_engine_parity_dump --deck1 "$deck1" --deck2 "$deck2" \
      --script "$script" --out "$out/c.jsonl" >/dev/null )

# MSYS bash may not see cargo on PATH; CARGO can point at the exe.
cargo_bin="${CARGO:-cargo}"
( cd "$repo/engine" && CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-${TMPDIR:-/tmp}/rabuka_target}" \
  "$cargo_bin" run --quiet --bin parity_dump -- --deck1 "$deck1" --deck2 "$deck2" \
      --script "$script" --out "$out/rust.jsonl" )

py -3 "$repo/tools/parity_harness.py" --diff "$out/rust.jsonl" "$out/c.jsonl" 2>/dev/null \
  || python3 "$repo/tools/parity_harness.py" --diff "$out/rust.jsonl" "$out/c.jsonl"
