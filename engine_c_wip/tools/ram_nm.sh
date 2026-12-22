#!/bin/sh
# RAM audit: rank .bss/.data objects of a binary. Usage: ram_nm.sh <binary> [out]
set -u
BIN=$1
nm --size-sort -S "$BIN" 2>/dev/null | grep -E ' [bBdD] ' | tail -60
