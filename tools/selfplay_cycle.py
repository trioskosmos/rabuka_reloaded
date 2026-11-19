"""Mirror self-play PPO cycles: collect -> train -> gate, logged to CSV.

WHY THIS EXISTS SEPARATELY FROM tools/run_ppo.py: that orchestrator trains
against a LEAGUE (60% self / 25% checkpoint / 10% v7 / 5% random) and its
success metric is the v7 gate. The question here is narrower and different:
can a policy improve at all from pure self-play, with no heuristic opponent in
the loop and nothing to imitate? So the opponent is always the learner's own
weights, v7 only ever appears in the gate, and every cycle records the numbers
that would show progress — corpus size, draw rate, progress reward, and a
two-seat win rate against v7.

Outputs live in training/run/sp/:
    corpus_{i}.bin / corpus_{i}_policy.bin   what the collector produced
    policy_{i}.bin                            the trained weights
    metrics_{i}.csv                           per-epoch pg/value/entropy/KL
    cycles.csv                                one row per cycle (the headline)

Usage:
    py -3 tools/selfplay_cycle.py --cycles 6 --games 200 --gate-games 40
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
ENGINE = REPO / "engine"
OUT = REPO / "training" / "run" / "sp"
# The target dir has to live somewhere directory deletion is permitted: rustc
# removes its temp archive dir on every link, and the agent's guard denies
# RemoveDirectory under C:\ and under OneDrive. See the memory log.
# Release, not debug: the collector is the throughput bottleneck and
# debug runs ~100 steps/s against ~4000 here.
BIN = Path("C:/Users/trios/AppData/Local/Temp/rabuka_target/release")
PYTHON = Path(sys.executable)

GATE_RE = re.compile(r"P1\((\w+)\) (\d+) - P2\((\w+)\) (\d+) - draws (\d+)")


def run(cmd: list[str], env: dict[str, str], cwd: Path) -> str:
    proc = subprocess.run(cmd, cwd=cwd, env=env, capture_output=True)
    out = (proc.stdout or b"").decode(errors="replace")
    err = (proc.stderr or b"").decode(errors="replace")
    if proc.returncode != 0:
        print(out[-4000:])
        print(err[-4000:], file=sys.stderr)
        raise SystemExit(f"failed ({proc.returncode}): {' '.join(cmd[:3])}")
    return out + err


def collect(
    games: int, seed: int, corpus: Path, weights: Path | None, jobs: int, opponent: str
) -> dict:
    env = dict(os.environ)
    # "mirror" = pure self-play (both seats the learner). Anything else is a
    # fixed ladder bot; the collector then alternates the learner's seat per
    # game so both seats are trained.
    env["PPO_OPP_BOT"] = opponent
    env["PPO_SEED"] = str(seed)
    env["PPO_JOBS"] = str(jobs)
    cmd = [str(BIN / "ppo_collect.exe"), str(games), str(corpus)]
    if weights is not None:
        cmd.append(str(weights))
    log = run(cmd, env, ENGINE)
    stats = {}
    for line in log.splitlines():
        if "Done:" in line:
            for key, pat in (
                ("steps", r"(\d+) steps,"),
                ("draws", r"draws=(\d+)"),
                ("mean_reward", r"mean_reward=([-+0-9.]+)"),
                ("mean_shaped", r"mean_shaped=([-+0-9.]+)"),
                ("p1_wins", r"p1_wins=(\d+)"),
            ):
                m = re.search(pat, line)
                if m:
                    stats[key] = float(m.group(1)) if "." in m.group(1) or "-" in m.group(1) else int(m.group(1))
            stats["line"] = line.strip()
    if "draws" not in stats:
        print(log[-3000:], file=sys.stderr)
        raise SystemExit("could not parse collector summary")
    return stats


def train(corpus: Path, init: Path, out: Path, epochs: int, lr: float, metrics: Path) -> dict:
    cmd = [
        str(PYTHON), str(REPO / "tools" / "train_ppo.py"), str(corpus),
        "--init", str(init), "--out", str(out),
        "--epochs", str(epochs), "--lr", str(lr),
        "--metrics-out", str(metrics),
    ]
    log = run(cmd, dict(os.environ), REPO)
    stats = {}
    m = re.search(r"adv mean=([-+0-9.]+) std=([-+0-9.]+)", log)
    if m:
        stats["adv_mean"] = float(m.group(1))
        stats["adv_std"] = float(m.group(2))
    m = re.search(r"pg_loss=([-+0-9.e]+)\s+v_loss=([-+0-9.e]+)\s+entropy=([-+0-9.e]+)", log)
    if m:
        stats["pg_loss"] = float(m.group(1))
        stats["v_loss"] = float(m.group(2))
        stats["entropy"] = float(m.group(3))
    m = re.search(r"approx_kl=([-+0-9.e]+)", log)
    if m:
        stats["approx_kl"] = float(m.group(1))
    stats["early_stop"] = "early stop" in log
    return stats


def gate(weights: Path, games: int, seed: int) -> dict:
    """Both seats against v7. A one-seat screen tracks the deal, not strength."""
    env = dict(os.environ)
    env["NEURAL_WEIGHTS"] = str(weights)
    wins = losses = draws = 0
    turns = 0.0
    for order in (["neural", "v7"], ["v7", "neural"]):
        log = run(
            [str(BIN / "bot_arena.exe"), *order, "--games", str(games), "--seed", str(seed)],
            env, ENGINE,
        )
        m = GATE_RE.search(log)
        if not m:
            raise SystemExit(f"could not parse arena output:\n{log[-2000:]}")
        p1_name, p1_w, p2_name, p2_w, dr = m.group(1), int(m.group(2)), m.group(3), int(m.group(4)), int(m.group(5))
        neural_w = p1_w if p1_name == "neural" else p2_w
        neural_l = p2_w if p1_name == "neural" else p1_w
        wins += neural_w
        losses += neural_l
        draws += dr
        t = re.search(r"avg turns/game ([\d.]+)", log)
        if t:
            turns += float(t.group(1)) / 2
    total = wins + losses + draws
    return {
        "gate_wins": wins,
        "gate_losses": losses,
        "gate_draws": draws,
        "gate_winrate": wins / total if total else 0.0,
        "gate_turns": turns,
    }


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--cycles", type=int, default=6)
    ap.add_argument("--games", type=int, default=200)
    ap.add_argument("--epochs", type=int, default=10)
    ap.add_argument("--lr", type=float, default=1e-4)
    ap.add_argument("--seed", type=int, default=11)
    ap.add_argument("--gate-games", type=int, default=40)
    ap.add_argument("--jobs", type=int, default=6)
    ap.add_argument(
        "--opponent", default="mirror",
        help="mirror (pure self-play) or a fixed ladder bot name: v7, v8, v10, ...",
    )
    ap.add_argument(
        "--keep", type=int, default=2,
        help="how many recent corpora to keep on disk (each is hundreds of MB)",
    )
    ap.add_argument(
        "--out-dir", type=Path, default=None,
        help="where corpora/policies/metrics go (default training/run/sp)",
    )
    ap.add_argument("--resume", action="store_true", help="continue from the newest policy_{i}.bin")
    args = ap.parse_args(argv)

    # Absolute: the collector runs with cwd=engine, so a relative corpus
    # path would be created under engine/ instead of here.
    out = (args.out_dir or OUT).resolve()
    out.mkdir(parents=True, exist_ok=True)
    rows: list[dict] = []
    header = [
        "cycle", "games", "steps", "draws", "mean_shaped", "p1_wins",
        "adv_std", "pg_loss", "v_loss", "entropy", "approx_kl", "early_stop",
        "gate_wins", "gate_losses", "gate_draws", "gate_winrate", "gate_turns",
    ]
    csv_path = out / "cycles.csv"
    if not csv_path.exists():
        with open(csv_path, "w", encoding="utf-8") as fh:
            fh.write(",".join(header) + "\n")

    start_cycle = 0
    current: Path | None = None
    if args.resume:
        existing = sorted(out.glob("policy_*.bin"))
        if existing:
            last = int(existing[-1].stem.split("_")[1])
            current = existing[-1]
            start_cycle = last
            print(f"resuming from {current.name} (cycle {start_cycle})", flush=True)
            if csv_path.exists():
                for line in csv_path.read_text(encoding="utf-8").splitlines()[1:]:
                    rows.append(dict(zip(header, line.split(","))))

    for i in range(start_cycle, start_cycle + args.cycles):
        t0 = time.time()
        corpus = out / f"corpus_{i}.bin"
        metrics = out / f"metrics_{i}.csv"
        nxt = out / f"policy_{i + 1}.bin"

        c = collect(args.games, args.seed + i, corpus, current, args.jobs, args.opponent)
        producer = out / f"corpus_{i}_policy.bin"
        t = train(corpus, producer, nxt, args.epochs, args.lr, metrics)
        g = gate(nxt, args.gate_games, args.seed)

        row = {
            "cycle": i + 1,
            "games": args.games,
            "steps": c.get("steps", 0),
            "draws": c.get("draws", 0),
            "mean_shaped": c.get("mean_shaped", 0.0),
            "p1_wins": c.get("p1_wins", 0),
            "adv_std": t.get("adv_std", 0.0),
            "pg_loss": t.get("pg_loss", 0.0),
            "v_loss": t.get("v_loss", 0.0),
            "entropy": t.get("entropy", 0.0),
            "approx_kl": t.get("approx_kl", 0.0),
            "early_stop": int(t.get("early_stop", False)),
            "gate_wins": g["gate_wins"],
            "gate_losses": g["gate_losses"],
            "gate_draws": g["gate_draws"],
            "gate_winrate": round(g["gate_winrate"], 4),
            "gate_turns": round(g["gate_turns"], 2),
        }
        rows.append(row)
        with open(csv_path, "a", encoding="utf-8") as fh:
            fh.write(",".join(str(row[h]) for h in header) + "\n")

        print(
            f"cycle {i + 1:2}  {time.time() - t0:5.0f}s  "
            f"self: steps={row['steps']:5} draws={row['draws']:3} "
            f"shaped={row['mean_shaped']:+.3f} p1={row['p1_wins']:3}  "
            f"train: pg={row['pg_loss']:.4f} v={row['v_loss']:.4f} "
            f"H={row['entropy']:.3f} kl={row['approx_kl']:.4f}  "
            f"gate: {row['gate_wins']}-{row['gate_losses']}-{row['gate_draws']} "
            f"({row['gate_winrate'] * 100:.1f}%)",
            flush=True,
        )
        current = nxt

        # Corpora are large (a 3k-game run is ~200 MB each) and only the most
        # recent one is ever trained on again. Keep the last few for re-runs.
        for stale in sorted(out.glob("corpus_*.bin")):
            try:
                idx = int(stale.stem.split("_")[1])
            except (IndexError, ValueError):
                continue
            if idx <= i - args.keep:
                stale.unlink(missing_ok=True)

    print(f"\nwrote {csv_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
