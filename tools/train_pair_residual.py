"""Train the Role-A ID-free Pairwise ΔQ Residual MLP on v18 CRN decision logs.

Usage:
    py -3 tools/train_pair_residual.py --input data/v18_pairs.tsv --out models/pair_residual_v1.bin
    py -3 tools/train_pair_residual.py --input train/*.tsv --val-input holdout/*.tsv \
        --out models/pair_residual_v3.bin

`--val-input` makes validation STRICTLY DECK-HELD-OUT: one TSV is one deck's
self-play log, so no decision group from a validation deck can leak into
training. Without it the legacy random group split is used.

Input TSV format (emitted by `V18_LOG_PAIRS=<path>`):
    group_id  turn  me  prior_v  q_mean  f0  f1  ...  f47

Architecture (must match `engine/src/bot/solver/pair_residual.rs`):
    48 -> 64 (ReLU) -> 32 (ReLU) -> 1  (5,249 f32 weights, row-major)
"""

from __future__ import annotations

import argparse
import os
import struct
from collections import defaultdict
from pathlib import Path

import numpy as np
import torch
import torch.nn as nn
import torch.nn.functional as F

FEAT_DIM = 48
H1 = 64
H2 = 32
TOTAL_WEIGHTS = FEAT_DIM * H1 + H1 + H1 * H2 + H2 + H2 + 1  # 5249


class PairResidualMLP(nn.Module):
    def __init__(self, dropout: float = 0.15) -> None:
        super().__init__()
        self.fc1 = nn.Linear(FEAT_DIM, H1)
        self.fc2 = nn.Linear(H1, H2)
        self.fc3 = nn.Linear(H2, 1)
        self.drop = nn.Dropout(dropout)
        # Small init so initial residual starts near 0 (preserving v15 prior).
        nn.init.normal_(self.fc3.weight, mean=0.0, std=0.01)
        nn.init.zeros_(self.fc3.bias)

    def forward(self, x: torch.Tensor) -> torch.Tensor:
        h = self.drop(F.relu(self.fc1(x)))
        h = self.drop(F.relu(self.fc2(h)))
        return 0.35 * torch.tanh(self.fc3(h).squeeze(-1))


def load_groups(paths: list[str]) -> list[list[tuple[np.ndarray, float, float]]]:
    groups: list[list[tuple[np.ndarray, float, float]]] = []
    for file_idx, p in enumerate(paths):
        by_gid: dict[int, list[tuple[np.ndarray, float, float]]] = defaultdict(list)
        with open(p, "r", encoding="utf-8") as f:
            for line in f:
                parts = line.rstrip("\n").split("\t")
                if len(parts) != 5 + FEAT_DIM:
                    continue
                gid = int(parts[0])
                prior_v = float(parts[3])
                q_mean = float(parts[4])
                feat = np.array([float(x) for x in parts[5:]], dtype=np.float32)
                if not (np.isfinite(prior_v) and np.isfinite(q_mean) and np.all(np.isfinite(feat))):
                    continue
                by_gid[gid].append((feat, prior_v, q_mean))
        for items in by_gid.values():
            if len(items) >= 2:
                groups.append(items)
    return groups


def build_pairs(
    groups: list[list[tuple[np.ndarray, float, float]]],
    min_margin: float = 0.02,
) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    xa, xb, pa, pb, w = [], [], [], [], []
    for items in groups:
        n = len(items)
        for i in range(n):
            for j in range(i + 1, n):
                fi, pi, qi = items[i]
                fj, pj, qj = items[j]
                dq = qi - qj
                if abs(dq) < min_margin:
                    continue
                if dq > 0:
                    xa.append(fi)
                    xb.append(fj)
                    pa.append(pi)
                    pb.append(pj)
                    w.append(dq)
                else:
                    xa.append(fj)
                    xb.append(fi)
                    pa.append(pj)
                    pb.append(pi)
                    w.append(-dq)
    if not xa:
        raise SystemExit("No training pairs above min_margin!")
    return (
        np.stack(xa, axis=0),
        np.stack(xb, axis=0),
        np.array(pa, dtype=np.float32),
        np.array(pb, dtype=np.float32),
        np.array(w, dtype=np.float32),
    )


def eval_metrics(
    model: PairResidualMLP,
    xa: torch.Tensor,
    xb: torch.Tensor,
    pa: torch.Tensor,
    pb: torch.Tensor,
    w: torch.Tensor,
    temp: float,
) -> tuple[float, float, float, float]:
    with torch.no_grad():
        ra = model(xa)
        rb = model(xb)
        base_diff = pa - pb
        new_diff = (pa + ra) - (pb + rb)
        base_acc = (base_diff > 0).float().mean().item()
        new_acc = (new_diff > 0).float().mean().item()
        base_wacc = ((base_diff > 0).float() * w).sum().item() / w.sum().item()
        new_wacc = ((new_diff > 0).float() * w).sum().item() / w.sum().item()
        # Margin-weighted pairwise BCE
        loss = (F.softplus(-new_diff / temp) * w).mean().item()
    return base_acc, new_acc, base_wacc, new_wacc


def export_weights(model: PairResidualMLP, out_path: str) -> None:
    os.makedirs(os.path.dirname(out_path) or ".", exist_ok=True)
    flat: list[float] = []
    for t in [
        model.fc1.weight.detach().cpu().float(),
        model.fc1.bias.detach().cpu().float(),
        model.fc2.weight.detach().cpu().float(),
        model.fc2.bias.detach().cpu().float(),
        model.fc3.weight.detach().cpu().float().squeeze(0),
        model.fc3.bias.detach().cpu().float().squeeze(0),
    ]:
        flat.extend(t.reshape(-1).tolist())
    assert len(flat) == TOTAL_WEIGHTS, f"expected {TOTAL_WEIGHTS}, got {len(flat)}"
    with open(out_path, "wb") as f:
        f.write(struct.pack(f"<{TOTAL_WEIGHTS}f", *flat))
    print(f"Exported {TOTAL_WEIGHTS} f32 weights ({TOTAL_WEIGHTS * 4} bytes) -> {out_path}")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--input", nargs="+", required=True, help="One or more V18_LOG_PAIRS TSV files")
    ap.add_argument(
        "--val-input",
        nargs="+",
        help="Optional TSV files reserved for strictly deck-held-out validation",
    )
    ap.add_argument("--out", required=True, help="Output raw f32 weights path")
    ap.add_argument("--epochs", type=int, default=80)
    ap.add_argument("--batch-size", type=int, default=512)
    ap.add_argument("--lr", type=float, default=1e-3)
    ap.add_argument("--weight-decay", type=float, default=1e-2)
    ap.add_argument("--temp", type=float, default=0.05, help="Logit temperature in prior_v units")
    ap.add_argument("--l2-res", type=float, default=0.05, help="Penalty on residual magnitude |r|")
    ap.add_argument("--min-margin", type=float, default=0.04)
    ap.add_argument("--seed", type=int, default=42)
    args = ap.parse_args()

    torch.manual_seed(args.seed)
    np.random.seed(args.seed)
    device = torch.device("cuda" if torch.cuda.is_available() else "cpu")
    print(f"Device: {device}" + (f" ({torch.cuda.get_device_name(0)})" if device.type == "cuda" else ""))

    groups = load_groups(args.input)
    print(f"Loaded {len(groups)} decision groups from {len(args.input)} file(s)")
    if args.val_input:
        val_groups = load_groups(args.val_input)
        tr_groups = groups
        print(
            f"Strict deck holdout: {len(args.input)} train TSV(s) vs "
            f"{len(args.val_input)} untouched validation TSV(s)"
        )
    else:
        rng = np.random.default_rng(args.seed)
        perm = rng.permutation(len(groups))
        n_val = max(1, int(0.2 * len(groups)))
        val_groups = [groups[i] for i in perm[:n_val]]
        tr_groups = [groups[i] for i in perm[n_val:]]

    tr_xa, tr_xb, tr_pa, tr_pb, tr_w = build_pairs(tr_groups, args.min_margin)
    va_xa, va_xb, va_pa, va_pb, va_w = build_pairs(val_groups, args.min_margin)
    print(f"Pairs: train={len(tr_w)}, val={len(va_w)} (min_margin={args.min_margin})")

    t_xa = torch.from_numpy(tr_xa).to(device)
    t_xb = torch.from_numpy(tr_xb).to(device)
    t_pa = torch.from_numpy(tr_pa).to(device)
    t_pb = torch.from_numpy(tr_pb).to(device)
    t_w = torch.from_numpy(tr_w).to(device)

    v_xa = torch.from_numpy(va_xa).to(device)
    v_xb = torch.from_numpy(va_xb).to(device)
    v_pa = torch.from_numpy(va_pa).to(device)
    v_pb = torch.from_numpy(va_pb).to(device)
    v_w = torch.from_numpy(va_w).to(device)

    model = PairResidualMLP().to(device)
    opt = torch.optim.AdamW(model.parameters(), lr=args.lr, weight_decay=args.weight_decay)
    sched = torch.optim.lr_scheduler.CosineAnnealingLR(opt, T_max=args.epochs, eta_min=args.lr * 0.05)

    best_val_wacc = -1.0
    best_state = None
    n_tr = len(tr_w)

    model.eval()
    b_acc, _, b_wacc, _ = eval_metrics(model, v_xa, v_xb, v_pa, v_pb, v_w, args.temp)
    print(f"Val baseline (v15 prior alone): acc={b_acc:.4f}, weighted_acc={b_wacc:.4f}")

    for epoch in range(1, args.epochs + 1):
        model.train()
        idx = torch.randperm(n_tr, device=device)
        total_loss = 0.0
        steps = 0
        for s in range(0, n_tr, args.batch_size):
            b = idx[s : s + args.batch_size]
            ra = model(t_xa[b])
            rb = model(t_xb[b])
            diff = ((t_pa[b] + ra) - (t_pb[b] + rb)) / args.temp
            rank_loss = (F.softplus(-diff) * t_w[b]).sum() / t_w[b].sum()
            reg_loss = args.l2_res * (ra.pow(2).mean() + rb.pow(2).mean())
            loss = rank_loss + reg_loss
            opt.zero_grad()
            loss.backward()
            opt.step()
            total_loss += loss.item()
            steps += 1
        sched.step()

        model.eval()
        _, n_acc, _, n_wacc = eval_metrics(model, v_xa, v_xb, v_pa, v_pb, v_w, args.temp)
        if n_wacc > best_val_wacc:
            best_val_wacc = n_wacc
            best_state = {k: v.detach().cpu().clone() for k, v in model.state_dict().items()}
        if epoch % 10 == 0 or epoch == args.epochs:
            with torch.no_grad():
                r_std = model(v_xa).std().item()
            print(
                f"epoch {epoch:3d}/{args.epochs} | loss={total_loss/max(steps,1):.4f} "
                f"| val_acc={n_acc:.4f} (base {b_acc:.4f}) | val_wacc={n_wacc:.4f} (base {b_wacc:.4f}) "
                f"| r_std={r_std:.4f}"
            )

    if best_state is not None:
        model.load_state_dict(best_state)
    _, best_acc, _, best_w = eval_metrics(model, v_xa, v_xb, v_pa, v_pb, v_w, args.temp)
    print(f"Best val: acc={best_acc:.4f} (Δ={best_acc-b_acc:+.4f}), wacc={best_w:.4f} (Δ={best_w-b_wacc:+.4f})")
    export_weights(model, args.out)


if __name__ == "__main__":
    main()
