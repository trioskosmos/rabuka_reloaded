# PPO Training Watch — Automation Memory

## Run 2026-11-19 14:49 (+1100)
- State: ALIVE. `training/.lock` present (dir, created 14:44); `training/logs/gates.csv` mtime 14:48:37, ~37s before check; live bash PID 529 started 14:44.
- Action: no restart performed (liveness criteria met). Lock left in place.
- Snapshot: 12 cycles logged, latest cycle 12 (23W/177L, rate 0.115). Best rate 0.215 @ cycle 8. best_rate column steady at 0.155.
- Trend note: noisy 0.11–0.22 band, mild slide over last three cycles (0.185 → 0.170 → 0.115); win counts low vs losses throughout.
- Reminder for future runs: only act if lock missing OR gates.csv older than 20 min; never touch training/league or training/logs; restart command uses LEAGUE_MIX="0,0,0,1" STAGE1_CYCLES=40 MIX_STAGE2="0,0,0.5,0.5" CYCLES=240.

## Run 2026-11-19 16:50 (+1100)
- Found a LIVE but broken loop: an unknown launcher started a 3-cycle instance at 16:40 (log line `cycles=3 ... best=0.155`, i.e. BEST_RATE_INIT in its env), and it had truncated gates.csv back to header-only. Every LEARN died with `OSError: [Errno 22] Invalid argument: '../training/replay/c0001_p0.bin\r'` — CRLF-suffixed paths, consistent with `sort` resolving to C:\Windows\System32\sort.exe in that launcher's PATH (script itself is LF; same command from my shell passes clean argv).
- Action: treated as stalled (zero successful cycles), killed PIDs 2032/2091-2096, lock auto-released by the script's EXIT trap, relaunched the exact prescribed command at 16:51:52 (cycles=240, from=1, best=0.0000).
- Post-restart: cycle 1 aborted in COLLECT (lanes died mid-game, no error text — transient after the kill); cycle 2 completed collect→learn→gate, 30W/170L rate 0.150, steps 4142, mix 0/0/0/1.
- Consequence to remember: gates.csv history (and the best_rate counter) was wiped by the 16:40 launcher, so best=0.0000 now; prior session peaked 0.215 @ cycle 8.
- If a future run sees `\r` in a replay path again, the cause is PATH ordering at launch, not the script — do not "fix" train_overnight.sh; launch from a shell where `type -a sort` lists /usr/bin/sort first.
