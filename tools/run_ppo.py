"""Consolidated PPO run orchestrator (native Windows, no MSYS).

Replaces the bash overnight loops. One process owns the whole cycle:

    collect (K parallel ppo_collect.exe) -> learn (torch trainer)
    -> promote -> gate (bot_arena vs v7, every --gate-every cycles)

Everything lives in training/run/:
    policy.bin            current weights (the collector plays these)
    policy_next.bin       trainer output, promoted to policy.bin
    league/               bounded gen_XXXX archive + cand.bin
    cycle_part$k.bin      this cycle's collector outputs (overwritten)
    logs/overnight.log    heartbeat
    logs/gates.log        win rates vs v7 (the headline number)
    logs/collect_i_k.log, learn_i.log, gate_i.log

Why Python: bash's $$ is an MSYS pid, invisible to taskkill; its rmdir
refuses non-empty lock dirs; and the parallel-collect logic needs real
process handles. subprocess.Popen gives actual Windows PIDs, and
`taskkill /PID <pid> /T /F` (stop_ppo.bat) kills the whole tree.

Restarting is idempotent: with policy.bin present the run warm-starts from
it (the trainer's --init is exactly the corpus-generating policy, so the
parity gate passes); without it a single cold-start collect seeds the
lineage. A stale lock dir whose pid is dead is detected and taken over.

Usage:
    python tools/run_ppo.py                 (defaults: 120 cycles x 800 games)
    python tools/run_ppo.py --cycles 200 --games 800 --epochs 30
Stop:
    stop_ppo.bat        Status:
    status_ppo.bat
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
ENGINE = REPO / "engine"
RUN = REPO / "training" / "run"
LOGS = RUN / "logs"
LEAGUE = RUN / "league"
BIN = Path("C:/rust_targets/release")
PYTHON = Path(
    "C:/Users/trios/.workbuddy-ai/binaries/python/envs/default/Scripts/python.exe"
)
TRAINER = REPO / "tools" / "train_ppo.py"
KEEP = 8  # bounded league archive

# 0x5EED_2026_1031, the collector's default seed; each parallel part offsets
# by its index. Per-game seeds are splitmix64(seed, game), so the parts' games
# are disjoint and every part stays deterministic.
DEFAULT_SEED_BASE = 0x5EED_2026_1031


def log(msg: str) -> None:
    line = f"{msg}"
    print(line, flush=True)
    with open(LOGS / "overnight.log", "a", encoding="utf-8") as fh:
        fh.write(line + "\n")


def pid_alive(pid: int) -> bool:
    # tasklist speaks the system ANSI codepage (cp932 here); text=True would
    # decode as utf-8 and crash the reader thread on non-ASCII output. Grab
    # bytes and decode leniently.
    proc = subprocess.run(["tasklist", "/FI", f"PID eq {pid}"], capture_output=True)
    out = (proc.stdout or b"").decode(errors="replace")
    # tasklist prints "INFO: No tasks are running..." when the pid is dead.
    return "INFO:" not in out and str(pid) in out


def acquire_lock() -> None:
    """mkdir-based lock with stale takeover. The pid file holds a REAL
    Windows pid (os.getpid() of this python.exe), which is what makes both
    the liveness check and taskkill /T work."""
    lock = RUN / ".lock"
    while True:
        try:
            lock.mkdir()
        except FileExistsError:
            stale = True
            pid_file = lock / "pid"
            if pid_file.exists():
                try:
                    old = int(pid_file.read_text().strip())
                    if pid_alive(old):
                        stale = False
                        print(
                            f"another run is active (pid {old}); refusing to start",
                            file=sys.stderr,
                        )
                        raise SystemExit(1)
                except ValueError:
                    pass
            if stale:
                print("stale lock found; taking over")
                shutil.rmtree(lock, ignore_errors=True)
                if lock.exists():
                    junk = RUN / f".lock_junk_{int(time.time())}"
                    try:
                        os.rename(lock, junk)
                        print(f"lock dir undeletable (OneDrive handle?); renamed to {junk.name}")
                    except OSError as e:
                        raise SystemExit(
                            f"cannot clear stale lock {lock} ({e}); "
                            "close OneDrive sync or delete it manually"
                        )
                continue
        else:
            break
    (lock / "pid").write_text(str(os.getpid()))


def release_lock() -> None:
    shutil.rmtree(RUN / ".lock", ignore_errors=True)


def collect(i: int, args) -> list[Path]:
    """One collection round: K parallel ppo_collect processes (separate
    PROCESSES scale on Windows; in-process lanes park in kernel waits at
    ~1.25x). Only part 0 writes cand.bin: one writer per file, and in warm
    start every part loads the same policy.bin, so part 0's copy is exactly
    the weights the trainer's --init needs. Cold start stays single-process
    (per-part random nets would be off-policy vs the one --init).
    Returns the corpus part paths actually produced this round. The glob in
    the caller MUST use this list, not cycle_part*.bin: each collector also
    auto-writes a cycle_partN_policy.bin (behaviour-policy copy) that would
    match the glob and poison the trainer."""
    # Sweep the auto-written policy copies before spawning so no stale one
    # can be confused with a corpus part. Best-effort: OneDrive (this repo
    # is a synced folder) intermittently holds handles on freshly-written
    # files and unlink raises WinError 5. Deleting them is cosmetic anyway -
    # the trainer consumes the explicit parts list, never a glob.
    for junk in RUN.glob("cycle_part*_policy.bin"):
        try:
            junk.unlink(missing_ok=True)
        except OSError:
            pass
    parts: list[Path] = []
    warm = (RUN / "policy.bin").exists()
    if warm:
        k = args.parallel
        base_games, rem = divmod(args.games, k)
        procs = []
        for j in range(k):
            games_j = base_games + rem if j == 0 else base_games
            part = RUN / f"cycle_part{j}.bin"
            parts.append(part)
            env = os.environ.copy()
            env["PPO_SEED"] = str(args.seed_base + j)
            env["PPO_LEAGUE"] = str(LEAGUE)
            env["PPO_JOBS"] = str(args.jobs)
            if j == 0:
                env["PPO_SAVE_POLICY"] = str(LEAGUE / "cand.bin")
            fh = open(LOGS / f"collect_{i}_{j}.log", "w", encoding="utf-8")
            procs.append(
                (
                    fh,
                    subprocess.Popen(
                        [
                            str(BIN / "ppo_collect.exe"),
                            str(games_j),
                            str(part),
                            str(RUN / "policy.bin"),
                        ],
                        cwd=ENGINE,
                        env=env,
                        stdout=fh,
                        stderr=subprocess.STDOUT,
                    ),
                )
            )
        rc = 0
        for fh, proc in procs:
            if proc.wait() != 0:
                rc = 1
            fh.close()
    else:
        part = RUN / "cycle_part0.bin"
        parts.append(part)
        env = os.environ.copy()
        env["PPO_LEAGUE"] = str(LEAGUE)
        env["PPO_JOBS"] = str(args.jobs)
        env["PPO_SAVE_POLICY"] = str(LEAGUE / "cand.bin")
        with open(LOGS / f"collect_{i}_0.log", "w", encoding="utf-8") as fh:
            rc = subprocess.call(
                [str(BIN / "ppo_collect.exe"), str(args.games), str(part)],
                cwd=ENGINE,
                env=env,
                stdout=fh,
                stderr=subprocess.STDOUT,
            )
    if rc != 0:
        log(f"COLLECT FAILED cycle {i}")
        for p in sorted(LOGS.glob(f"collect_{i}_*.log")):
            tail = p.read_text(encoding="utf-8", errors="replace").splitlines()[-3:]
            log("  " + p.name + ": " + " | ".join(tail))
        return []
    # Grep ONLY this cycle's part logs. A wildcard glob (collect_i_*.log)
    # also matches stale part logs from a previous parallel=6 era, whose old
    # Done lines would be re-appended to the heartbeat every cycle - the
    # "second writer" that was actually a logging bug.
    for j in range(len(parts)):
        p = LOGS / f"collect_{i}_{j}.log"
        for line in p.read_text(encoding="utf-8", errors="replace").splitlines():
            if line.startswith("Done:"):
                log(line)
            # Per-slot win rates (league split) - the OSFP update and the
            # heartbeat both consume these.
            elif line.strip().startswith("vs ") and "net win rate" in line:
                log(line.strip())
                parse_slot_rate(i, line)
    return parts


# ── OSFP league shaping ─────────────────────────────────────────────────────
# Optimistic smooth fictitious play, in its cheapest usable form: opponents
# the learner LOSES against get more weight next cycle (best-response
# pressure), opponents it beats starve. The base mix (env PPO_LEAGUE_MIX)
# stays the prior; slot EMA win rates nudge the checkpoint/heuristic weights
# around it. The self-play slot keeps its base weight - the majority of games
# must stay on-policy or the corpus stops describing the learner.
SLOT_ORDER = ["self", "checkpoint", "heuristic", "random"]
slot_ema: dict[str, float] = {}


def parse_slot_rate(i: int, line: str) -> None:
    """Parse '  vs checkpoint (target 25%)   400 games  net win rate 0.462'."""
    try:
        label = line.strip().split()[1]
        rate = float(line.rsplit("net win rate", 1)[1].strip())
        old = slot_ema.get(label, rate)
        slot_ema[label] = 0.7 * old + 0.3 * rate
    except (ValueError, IndexError):
        pass


def osfp_mix(args) -> str | None:
    """Return an updated PPO_LEAGUE_MIX string, or None to keep the base."""
    if args.osfp_weight <= 0.0 or not slot_ema:
        return None
    base = [
        float(v)
        for v in os.environ.get("PPO_LEAGUE_MIX", "0.90,0.05,0.05,0.00").split(",")
    ]
    if len(base) != 4:
        return None
    mixed = list(base)
    # weight_slot = base * exp(-k * (rate - 0.5)): rate < 0.5 (losing) raises
    # the weight, rate > 0.5 lowers it. k = 4 * osfp_weight.
    k = 4.0 * args.osfp_weight
    for idx, label in enumerate(SLOT_ORDER):
        if label in ("self", "random") or label not in slot_ema:
            continue  # self keeps its base weight; random is the explorer
        rate = slot_ema[label]
        mixed[idx] = base[idx] * pow(2.718281828, -k * (rate - 0.5))
        mixed[idx] = min(0.50, max(0.02, mixed[idx]))
    total = sum(mixed)
    if total <= 0:
        return None
    mixed = [v / total for v in mixed]
    return ",".join(f"{v:.3f}" for v in mixed)


def learn(i: int, args, parts: list[Path]) -> bool:
    """Torch trainer on GPU. Absolute corpus paths (the bash version's bug
    was passing engine-relative paths after cd'ing to the repo root)."""
    cmd = [
        str(PYTHON),
        str(TRAINER),
        *[str(p) for p in parts],
        "--init",
        str(LEAGUE / "cand.bin"),
        "--out",
        str(RUN / "policy_next.bin"),
        "--metrics-out",
        str(LOGS / f"metrics_{i}.csv"),
        "--epochs",
        str(args.epochs),
        "--lr",
        str(args.lr),
        # Jaxcalibur-pattern opponent-next-action aux head (training-only);
        # needs a v5 corpus (the collector backfills the target per step).
        "--opp-aux",
        # Jaxcalibur zero-avoiding KL-to-uniform regularizer.
        "--kl-uniform-weight",
        str(args.kl_uniform_weight),
    ]
    # Suphx oracle guiding: the keep-probability ANNEALS over cycles -
    # fully privileged early (the value path learns what winning positions
    # look like), obs-only by --oracle-anneal-cycles (the exported schema is
    # obs-only, so play-time never sees the oracle).
    if args.oracle_anneal_cycles > 0:
        keep = max(0.0, 1.0 - (i - 1) / args.oracle_anneal_cycles)
        cmd += ["--oracle-keep", f"{keep:.4f}"]
    env = os.environ.copy()
    # 4 GB laptop card shared with whatever the user runs (emulators etc.).
    # Expandable segments let torch recover from transient VRAM competition
    # instead of failing the whole cycle on a fragmented arena.
    env["PYTORCH_CUDA_ALLOC_CONF"] = "expandable_segments:True"
    with open(LOGS / f"learn_{i}.log", "w", encoding="utf-8") as fh:
        rc = subprocess.call(cmd, cwd=REPO, env=env, stdout=fh, stderr=subprocess.STDOUT)
    if rc != 0:
        log(f"LEARN FAILED cycle {i}")
        tail = (LOGS / f"learn_{i}.log").read_text(
            encoding="utf-8", errors="replace"
        ).splitlines()[-5:]
        for line in tail:
            log("  " + line)
        return False
    for line in (LOGS / f"learn_{i}.log").read_text(
        encoding="utf-8", errors="replace"
    ).splitlines():
        if line.startswith(("parity:", "trained:", "GAE:", "exported")):
            log(line)
    return True


def robust_replace(src: Path, dst: Path, attempts: int = 5) -> None:
    """os.replace with retries: OneDrive intermittently holds handles on
    freshly-written files (WinError 5). Final fallback is a copy - if the
    source file lingers it is harmless (overwritten next cycle)."""
    for _ in range(attempts):
        try:
            os.replace(src, dst)
            return
        except OSError:
            time.sleep(2)
    shutil.copyfile(src, dst)


def promote(i: int) -> None:
    shutil.copyfile(RUN / "policy_next.bin", LEAGUE / f"gen_{i:04d}.bin")
    robust_replace(RUN / "policy_next.bin", RUN / "policy.bin")
    # Prune by MTIME, not name: gen numbering restarts on a re-seeded run, so
    # a name sort would pick the file just written as "oldest". Never delete
    # today's file; unlink failures are non-fatal (OneDrive holds handles on
    # this synced folder) - the excess simply goes next cycle.
    gens = sorted(LEAGUE.glob("gen_*.bin"), key=lambda p: p.stat().st_mtime)
    today = f"gen_{i:04d}.bin"
    for old in gens[: max(0, len(gens) - KEEP)]:
        if old.name == today:
            continue
        try:
            old.unlink(missing_ok=True)
        except OSError:
            pass


def gate(i: int, args) -> None:
    env = os.environ.copy()
    env["NEURAL_WEIGHTS"] = str(RUN / "policy.bin")
    with open(LOGS / f"gate_{i}.log", "w", encoding="utf-8") as fh:
        subprocess.call(
            [
                str(BIN / "bot_arena.exe"),
                "neural",
                "v7",
                "--games",
                str(args.gate_games),
                "--seed",
                str(i),
            ],
            cwd=ENGINE,
            env=env,
            stdout=fh,
            stderr=subprocess.STDOUT,
        )
    for line in (LOGS / f"gate_{i}.log").read_text(
        encoding="utf-8", errors="replace"
    ).splitlines():
        if line.startswith("P1("):
            log(f"gate cycle {i}: {line}")
            with open(LOGS / "gates.log", "a", encoding="utf-8") as gh:
                gh.write(line + "\n")


def main() -> None:
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--cycles", type=int, default=120)
    p.add_argument("--games", type=int, default=800)
    p.add_argument("--gate-every", type=int, default=5)
    p.add_argument("--gate-games", type=int, default=200)
    p.add_argument("--epochs", type=int, default=30)
    p.add_argument("--lr", type=float, default=5e-4)
    p.add_argument("--parallel", type=int, default=1)
    p.add_argument(
        "--jobs",
        type=int,
        default=12,
        help="PPO_JOBS lanes per collector process; lanes scale near-linearly "
        "since the per-step env reads left the hot loop (12 lanes measured "
        "~5.2k steps/s on 12 threads)",
    )
    p.add_argument("--seed-base", type=lambda s: int(s, 0), default=DEFAULT_SEED_BASE)
    p.add_argument(
        "--oracle-anneal-cycles",
        type=int,
        default=60,
        help="cycles over which the Suphx oracle keep-probability anneals "
        "1 -> 0 (0 disables oracle training)",
    )
    p.add_argument(
        "--kl-uniform-weight",
        type=float,
        default=0.01,
        help="zero-avoiding KL(policy||uniform) regularizer weight",
    )
    p.add_argument(
        "--osfp-weight",
        type=float,
        default=0.5,
        help="optimistic fictitious-play league shaping strength "
        "(0 disables; opponents the learner loses to get more weight)",
    )
    args = p.parse_args()

    RUN.mkdir(parents=True, exist_ok=True)
    LOGS.mkdir(exist_ok=True)
    LEAGUE.mkdir(exist_ok=True)
    acquire_lock()

    log(
        f"=== run start {time.strftime('%Y-%m-%d %H:%M:%S')}  pid={os.getpid()} "
        f"cycles={args.cycles} games={args.games} gate_every={args.gate_every} "
        f"epochs={args.epochs} lr={args.lr} parallel={args.parallel} ==="
    )
    try:
        learn_fails = 0
        for i in range(1, args.cycles + 1):
            log(f"--- cycle {i} {time.strftime('%H:%M:%S')} ---")
            parts = collect(i, args)
            if not parts:
                time.sleep(30)  # back off: a fast-fail loop would burn the budget
                continue
            # OSFP league shaping: bias the next cycle's mix toward opponents
            # the learner is still losing to (see osfp_mix).
            new_mix = osfp_mix(args)
            if new_mix:
                os.environ["PPO_LEAGUE_MIX"] = new_mix
                log(f"osfp: PPO_LEAGUE_MIX={new_mix}")
            if not learn(i, args, parts):
                # 2026-11-01 lesson: a VRAM-starved trainer failed 8 cycles in a
                # row (cycles 20-27) while the loop kept collecting and logging
                # failures - zero learning, wasted budget. Fail fast instead.
                learn_fails += 1
                if learn_fails >= 6:
                    log(
                        f"ABORT: {learn_fails} consecutive learn failures "
                        f"-> read logs/learn_{i}.log for the ACTUAL error "
                        "before theorising (measured causes so far: parity-"
                        "gate tail trip on a sharpened policy, VRAM taken by "
                        "other GPU apps, commit exhaustion)."
                    )
                    break
                time.sleep(60)  # let VRAM / commit pressure drain before retrying
                continue
            learn_fails = 0
            promote(i)
            if i % args.gate_every == 0:
                gate(i, args)
        log(f"=== run end {time.strftime('%Y-%m-%d %H:%M:%S')} ===")
    finally:
        release_lock()


if __name__ == "__main__":
    main()
