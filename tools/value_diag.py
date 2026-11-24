#!/usr/bin/env python3
"""Cheap sanity check before collecting more value data.

Answers two questions on one FIXED holdout split of the existing corpus:
  1. What correlation does a v15-like leaf (success counts + board power)
     already have with the ±1 game outcome?
  2. Is there ANY residual signal above that leaf that a tiny (~4k-param)
     model can learn, i.e. should we build a fitted-value pipeline at all?

The leaf proxy is deliberately simple: flattened-state globals contain
my/opp success counts (g[73], g[74]) and board power (g[57]/g[58] stage
hearts, g[55]/g[56] stage cost). It is a proxy, not the exact Rust
`live_v + dev_v + hand_v` number, but it captures the same three quantities.
"""
import numpy as np
import torch
from value_train_gpu import load_corpus

GLOBAL_OFF = 2150  # 10*128 card embeddings + 6*(128+4+13) stage blocks
SEED = 12345


def corr(a, b):
    a = np.asarray(a, dtype=np.float64)
    b = np.asarray(b, dtype=np.float64)
    return float(np.corrcoef(a, b)[0, 1])


def main():
    paths = [
        "../training/value_5CP3Z_idou_v8.bin",
        "../training/value_aqours_cup_v8.bin",
        "../training/value_nijigaku_cup_v8.bin",
        "../training/value_5CP3Z_idou_v15.bin",
        "../training/value_aqours_cup_v15.bin",
        "../training/value_nijigaku_cup_v15.bin",
    ]
    if "--clean" in __import__("sys").argv:
        paths = [
            "../training/value_5CP3Z_idou_clean_v8.bin",
            "../training/value_aqours_cup_clean_v8.bin",
            "../training/value_nijigaku_cup_clean_v8.bin",
        ]
    X, y, _ = load_corpus(paths, per_game=6)
    rng = np.random.default_rng(SEED)
    idx = rng.permutation(len(y))
    tr, te = idx[: int(0.8 * len(idx))], idx[int(0.8 * len(idx)) :]

    g = X[:, GLOBAL_OFF : GLOBAL_OFF + 98]
    # v15-like 3-number leaf: success lead + stage hearts + stage cost.
    leaf = np.stack(
        [
            g[:, 73] - g[:, 74],
            g[:, 57] - g[:, 58],
            g[:, 55] - g[:, 56],
        ],
        axis=1,
    )
    A = np.concatenate([np.ones((len(leaf), 1)), leaf], axis=1)
    coef = np.linalg.lstsq(A[tr], y[tr], rcond=None)[0]
    z = A @ coef
    print(f"v15-leaf PROXY holdout r = {corr(z[te], y[te]):.4f}")
    print(f"  coefficients = {coef}")

    # Tiny residual model on compact summary features only: globals + damage
    # + belief = 120 inputs, 32->16->1 = ~4k weights (no card-id memorisation).
    compact = X[:, GLOBAL_OFF : GLOBAL_OFF + 120]
    mu = compact[tr].mean(0)
    sd = compact[tr].std(0) + 1e-6
    Xt = torch.tensor((compact - mu) / sd, dtype=torch.float32)
    yt = torch.tensor(y, dtype=torch.float32)
    resid = yt - torch.tensor(z, dtype=torch.float32)
    tr_i = torch.tensor(tr, dtype=torch.long)
    te_i = torch.tensor(te, dtype=torch.long)
    torch.manual_seed(SEED)
    net = torch.nn.Sequential(
        torch.nn.Linear(compact.shape[1], 32),
        torch.nn.ReLU(),
        torch.nn.Linear(32, 16),
        torch.nn.ReLU(),
        torch.nn.Linear(16, 1),
    ).cuda()
    opt = torch.optim.Adam(net.parameters(), lr=1e-3, weight_decay=1e-4)
    best_r, best, best_state = -1.0, None, None
    for epoch in range(250):
        net.train()
        for start in range(0, len(tr_i), 512):
            j = tr_i[start : start + 512]
            pred = net(Xt[j].cuda()).squeeze(-1)
            loss = ((pred - resid[j].cuda()) ** 2).mean()
            opt.zero_grad()
            loss.backward()
            opt.step()
        net.eval()
        with torch.no_grad():
            pr = net(Xt[te_i].cuda()).squeeze(-1).cpu().numpy()
        r = corr(pr, (resid[te_i].cpu().numpy()))
        if r > best_r:
            best_r, best = r, pr.copy()
            best_state = {k: v.detach().clone() for k, v in net.state_dict().items()}
        if epoch % 50 == 0 or epoch == 249:
            print(f"  epoch {epoch:3d} residual holdout r={r:.4f} best={best_r:.4f}")
    print(f"best residual holdout r = {best_r:.4f}")
    net.load_state_dict(best_state)
    net.eval()
    with torch.no_grad():
        w1 = net[0].weight.detach().cpu().numpy().astype("<f4")
        b1 = net[0].bias.detach().cpu().numpy().astype("<f4")
        w2 = net[2].weight.detach().cpu().numpy().astype("<f4")
        b2 = net[2].bias.detach().cpu().numpy().astype("<f4")
        w3 = net[4].weight.detach().cpu().numpy().astype("<f4")
        b3 = net[4].bias.detach().cpu().numpy().astype("<f4")
    if "--out" in __import__("sys").argv:
        out_path = __import__("sys").argv[__import__("sys").argv.index("--out") + 1]
        blob = np.concatenate([w1.reshape(-1), b1, w2.reshape(-1), b2, w3.reshape(-1), b3])
        blob.astype("<f4").tofile(out_path)
        print(f"wrote compact weights {out_path} ({len(blob)} floats)")
    for alpha in (0.25, 0.5, 1.0):
        combined = z[te] + alpha * best
        print(f"  leaf + {alpha:.2f}*residual  holdout r = {corr(combined, y[te]):.4f}")


if __name__ == "__main__":
    main()
