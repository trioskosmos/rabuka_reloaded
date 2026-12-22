#!/bin/sh
# stack_rank.sh -- rank -fstack-usage records by frame size.
# .su record: file:line:col:function <TAB> bytes <TAB> qualifier
# Usage: tools/stack_rank.sh <all.su> [n]
set -u
awk -F'\t' '{print $2, $1}' "$1" | sort -rn | head -"${2:-40}"
