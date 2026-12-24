#!/bin/bash
# Build the CD-i 68000 image and execute it on an emulated SCC68070 (Unicorn).
# Works on Windows Git Bash with the in-tree m68k-elf-gcc 13.2.0 toolchain.
#   bash platforms/cdi/build_and_run.sh          # 1 MB production link + size
#   bash platforms/cdi/build_and_run.sh --run    # also run the 68000 smoke test
set -e
W="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$W"
TOOL="$W/toolchains/m68k-gcc/m68k-elf/bin"
SHIM="/tmp/m68k-shim"
mkdir -p "$SHIM"
for t in gcc size objcopy; do
  printf '#!/bin/sh\nexec "%s/m68k-elf-%s.exe" "$@"\n' "$TOOL" "$t" > "$SHIM/m68k-linux-gnu-$t"
  chmod +x "$SHIM/m68k-linux-gnu-$t"
done
export PATH="$SHIM:$PATH"

echo "=== 1 MB production CD-i build ==="
bash platforms/cdi/build_cdi.sh > /tmp/cdi_build_final.log 2>&1
tail -6 /tmp/cdi_build_final.log

if [ "$1" = "--run" ]; then
  echo "=== 68000 Unicorn smoke test ==="
  python3 -c "
import re
src = open('src/core/generated/bytecode_blob.c').read()
body = src.split('RBKA_BYTECODE[] = {',1)[1].split('};',1)[0]
open('/tmp/rb_bytecode.bin','wb').write(bytes(int(x) for x in re.findall(r'\d+', body)))
"
  # Link the runner ELF (4 MB RAM window + 2 MB bump arena) from the objects
  # just built by build_cdi.sh, overriding only CDI_ARENA_SIZE.
  OUT=platforms/cdi/output
  CFLAGS="-std=c11 -Os -Wall -Iinclude -Isrc -Isrc/core/generated -ffreestanding -nostdlib -m68000 -fno-builtin -D_FORTIFY_SOURCE=0 -ffunction-sections -fdata-sections -fno-unwind-tables -fno-asynchronous-unwind-tables -fno-exceptions -fmerge-all-constants -DRB_PROBE_DROPPED_CAP=0 -DRB_PROBE_KEYS_CAP=0 -DCDI_ARENA_SIZE=0x200000"
  m68k-linux-gnu-gcc $CFLAGS -c -o "$OUT/cdi_lib.o" platforms/cdi/cdi_lib.c
  SRC=$(grep '^SRC=' platforms/cdi/build_cdi.sh | sed 's/^SRC="//; s/"$//')
  OBJ=""
  for f in $SRC; do OBJ="$OBJ $OUT/$(echo "$f" | tr '/' '_').o"; done
  m68k-linux-gnu-gcc -nostdlib -Tplatforms/cdi/cdi_runner.ld -Wl,--gc-sections \
    -Wl,--start-group $OBJ "$OUT/crt0.o" "$OUT/cdi_lib.o" "$OUT/cdi_main.o" -lgcc -Wl,--end-group \
    -o "$OUT/rabuka_cdi_runner.elf" 2>/dev/null
  py -3 -u platforms/cdi/run_cdi_unicorn.py --elf "$OUT/rabuka_cdi_runner.elf" --max-instr 200000000
fi
