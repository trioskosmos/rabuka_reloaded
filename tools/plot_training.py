#!/usr/bin/env python3
"""Plot a training metrics CSV: either one cycle's epochs, or the whole run.

Three input shapes are auto-detected by their columns:

  BC CSV      epoch,train_loss,holdout_acc,holdout_nll
  PPO CSV     epoch,pg_loss,v_loss,entropy,approx_kl,clipfrac,grad_norm,...
  CYCLE CSV   cycle,games,steps,draws,mean_shaped,...,gate_winrate,gate_turns
              (tools/selfplay_cycle.py writes this one; x axis is the cycle)

Usage:
  py -3 tools/plot_training.py training/run/sp/metrics_3.csv --out epoch.png
  py -3 tools/plot_training.py training/run/sp/cycles.csv --out run.png
"""
from __future__ import annotations

import argparse
import csv
import math
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt


def read_csv(path: Path) -> list[dict[str, float]]:
    with path.open(newline="", encoding="utf-8") as fh:
        rows = []
        for row in csv.DictReader(fh):
            parsed = {}
            for key, value in row.items():
                try:
                    parsed[key] = float(value)
                except (TypeError, ValueError):
                    continue
            rows.append(parsed)
        return rows


def series(rows: list[dict[str, float]], key: str) -> tuple[list[float], list[float]]:
    xs = [r["epoch"] for r in rows if key in r and math.isfinite(r[key])]
    ys = [r[key] for r in rows if key in r and math.isfinite(r[key])]
    return xs, ys


def cycle_series(rows: list[dict[str, float]], key: str) -> tuple[list[float], list[float]]:
    xs = [r["cycle"] for r in rows if key in r and math.isfinite(r[key])]
    ys = [r[key] for r in rows if key in r and math.isfinite(r[key])]
    return xs, ys


def plot_cycles(rows: list[dict[str, float]], out: Path, title: str | None) -> None:
    fig, axes = plt.subplots(2, 2, figsize=(12, 7.5), constrained_layout=True)
    fig.suptitle(title or "Self-play PPO cycles (mirror, no heuristic opponent)")

    ax = axes[0][0]
    x, y = cycle_series(rows, "gate_winrate")
    ax.plot(x, [v * 100 for v in y], marker="o", color="#dc2626", label="vs v7, both seats")
    ax.axhline(50, ls=":", color="#6b7280", label="parity")
    if y:
        ax.axhline(y[0] * 100, ls="--", color="#9ca3af", label=f"cycle 1 ({y[0] * 100:.1f}%)")
    ax.set_xlabel("cycle")
    ax.set_ylabel("win rate %")
    ax.set_title("Strength against v7 (the headline)")
    ax.grid(alpha=0.25)
    ax.legend(fontsize=8)

    ax = axes[0][1]
    x, y = cycle_series(rows, "mean_shaped")
    ax.plot(x, y, marker="o", color="#2563eb", label="mean progress reward / game")
    ax.axhline(0.0, ls=":", color="#6b7280")
    ax.set_xlabel("cycle")
    ax.set_ylabel("success-zone differential x coef")
    ax.set_title("Progress made in self-play")
    ax.grid(alpha=0.25)
    ax.legend(fontsize=8)

    ax = axes[1][0]
    for key, color in (("pg_loss", "#2563eb"), ("v_loss", "#dc2626")):
        x, y = cycle_series(rows, key)
        if x:
            ax.plot(x, y, marker="o", label=key, color=color)
    ax.set_xlabel("cycle")
    ax.set_ylabel("loss")
    ax.set_title("PPO losses (mean over each cycle's epochs)")
    ax.grid(alpha=0.25)
    ax.legend(fontsize=8)

    ax = axes[1][1]
    x, y = cycle_series(rows, "entropy")
    if x:
        ax.plot(x, y, marker="o", color="#16a34a", label="policy entropy")
    ax.set_xlabel("cycle")
    ax.set_ylabel("nats")
    ax.set_title("Exploration")
    ax.grid(alpha=0.25)
    ax.legend(fontsize=8)

    out.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(out, dpi=150)
    print(f"wrote {out}")


def plot_epochs(rows: list[dict[str, float]], out: Path, title: str | None) -> None:
    is_bc = "train_loss" in rows[0] and "holdout_acc" in rows[0]
    fig, axes = plt.subplots(2, 2, figsize=(11, 7), constrained_layout=True)
    fig.suptitle(title or "training metrics")

    ax = axes[0][0]
    if is_bc:
        x, y = series(rows, "train_loss")
        ax.plot(x, y, label="train loss", color="#2563eb")
        ax.set_ylabel("cross-entropy")
        ax.set_title("Behaviour-cloning loss")
    else:
        for key, color in (("pg_loss", "#2563eb"), ("v_loss", "#dc2626")):
            x, y = series(rows, key)
            if x:
                ax.plot(x, y, label=key, color=color)
        ax.set_ylabel("loss")
        ax.set_title("PPO losses")
    ax.set_xlabel("epoch")
    ax.grid(alpha=0.25)
    ax.legend()

    ax = axes[0][1]
    if is_bc:
        x, y = series(rows, "holdout_acc")
        ax.plot(x, y, label="holdout top-1", color="#16a34a")
        ax.set_ylim(0.0, 1.0)
        ax.set_ylabel("accuracy")
        ax.set_title("Held-out action accuracy")
    else:
        x, y = series(rows, "entropy")
        if x:
            ax.plot(x, y, label="entropy", color="#16a34a")
        ax.set_ylabel("nats")
        ax.set_title("Policy entropy")
    ax.set_xlabel("epoch")
    ax.grid(alpha=0.25)
    ax.legend()

    ax = axes[1][0]
    if is_bc:
        x, y = series(rows, "holdout_nll")
        ax.plot(x, y, label="holdout NLL", color="#7c3aed")
        ax.set_ylabel("nats")
        ax.set_title("Held-out negative log-likelihood")
    else:
        x, y = series(rows, "approx_kl")
        if x:
            ax.plot(x, y, label="approx KL", color="#7c3aed")
        ax.set_ylabel("KL")
        ax.set_title("Approximate KL")
    ax.set_xlabel("epoch")
    ax.grid(alpha=0.25)
    ax.legend()

    ax = axes[1][1]
    if is_bc:
        ax.axis("off")
        final = rows[-1]
        ax.text(
            0.02,
            0.5,
            f"final epoch: {final.get('epoch', float('nan')):.0f}\n"
            f"holdout acc: {final.get('holdout_acc', float('nan')):.3f}\n"
            f"holdout nll: {final.get('holdout_nll', float('nan')):.3f}",
            family="monospace",
            fontsize=12,
            va="center",
        )
    else:
        for key, color in (("clipfrac", "#ea580c"), ("grad_norm", "#0891b2")):
            x, y = series(rows, key)
            if x:
                ax.plot(x, y, label=key, color=color)
        ax.set_ylabel("value")
        ax.set_title("Clip fraction / grad norm")
        ax.set_xlabel("epoch")
        ax.grid(alpha=0.25)
        ax.legend()

    out.parent.mkdir(parents=True, exist_ok=True)
    fig.savefig(out, dpi=150)
    print(f"wrote {out}")


def main() -> None:
    p = argparse.ArgumentParser()
    p.add_argument("csv", type=Path)
    p.add_argument("--out", type=Path, default=Path("training_curve.png"))
    p.add_argument("--title", default=None)
    args = p.parse_args()

    rows = read_csv(args.csv)
    if not rows:
        raise SystemExit(f"{args.csv}: no rows")

    if "gate_winrate" in rows[0] and "cycle" in rows[0]:
        plot_cycles(rows, args.out, args.title)
    else:
        plot_epochs(rows, args.out, args.title)


if __name__ == "__main__":
    main()
