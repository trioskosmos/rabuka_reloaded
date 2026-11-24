#!/usr/bin/env python3
"""CUDA value-head trainer for the v15/nnue learned-leaf arm.

Reads the same PPO trajectory binary as engine/src/bin/value_train.rs, but
trains with torch on the GPU and mirrors PolicyNet::forward_state EXACTLY
(LayerNorm after the input projection and after each residual block). The old
CPU trainer's trunk omitted the LayerNorms and the second residual block, so
its gradients were for a different function than inference evaluates.

Only W1_state, b1, W_value and b_value are trained; the residual blocks and
LayerNorm gains are taken unchanged from --template (a full PolicyNet weight
file). The output is a byte-for-byte layout-compatible weight file.

Usage:
  py -3 tools/value_train_gpu.py out.bin traj1.bin,traj2.bin --template training/best.bin
"""
import argparse
import struct
import numpy as np
import torch

MAGIC = 0x5242504B
ACTION_BYTES = 15
HIDDEN = 512
CARD_EMBED_FLOATS = 2400 * 128
ZONE_FLOATS = 15 * 16
ATYPE_FLOATS = 25 * 16
SCHEMA = 11.0


def load_corpus(paths, per_game):
    xs, ys = [], []
    for path in paths:
        with open(path, "rb") as fh:
            data = fh.read()
        off = 0

        def u32():
            nonlocal off
            v = struct.unpack_from("<I", data, off)[0]
            off += 4
            return v

        def f32():
            nonlocal off
            v = struct.unpack_from("<f", data, off)[0]
            off += 4
            return v

        assert u32() == MAGIC, path
        version = u32()
        assert version >= 2, (path, version)
        state_dim = u32()
        u32()  # action_dim
        oracle = u32() if version >= 6 else 0
        print(f"{path}: version={version} state_dim={state_dim} games follow", flush=True)

        rnd = 0x9E3779B97F4A7C15 | 1

        def unit():
            nonlocal rnd
            rnd ^= (rnd << 13) & 0xFFFFFFFFFFFFFFFF
            rnd ^= rnd >> 7
            rnd ^= (rnd << 17) & 0xFFFFFFFFFFFFFFFF
            return (rnd >> 11) / float(1 << 53)

        games = 0
        while off + 4 <= len(data):
            n_steps = u32()
            if n_steps == 0 or n_steps > 5000:
                break
            kept, outcome = [], 0.0
            for step in range(n_steps):
                sd = u32()
                assert sd == state_dim, (path, step, sd, state_dim)
                state = np.frombuffer(data, dtype="<f4", count=sd, offset=off).copy()
                off += sd * 4
                n_actions = u32()
                assert n_actions <= 512
                off += n_actions * ACTION_BYTES + 10  # actions + idx/logp/value
                reward = f32()
                off += 1  # done
                done = data[off - 1] != 0
                if version >= 3:
                    off += 1
                if version >= 5:
                    off += 1
                if version >= 7:
                    off += 8
                if version >= 6:
                    off += oracle * 4
                if version >= 8:
                    has_search = data[off]
                    off += 1
                    if has_search:
                        off += 4 + n_actions * 4
                if done and abs(reward) > 0.9 and outcome == 0.0:
                    outcome = 1.0 if reward > 0 else -1.0
                if len(kept) < per_game:
                    kept.append(state)
                else:
                    j = int(unit() * (step + 1))
                    if j < per_game:
                        kept[j] = state
            games += 1
            for state in kept:
                xs.append(state)
                ys.append(outcome)
        print(f"  games={games} samples={len(xs)}", flush=True)
    return np.stack(xs), np.asarray(ys, dtype=np.float32), state_dim


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("output")
    ap.add_argument("trajectories")
    ap.add_argument("--template", required=True)
    ap.add_argument("--epochs", type=int, default=200)
    ap.add_argument("--per-game", type=int, default=6)
    ap.add_argument("--lr", type=float, default=0.001)
    ap.add_argument("--batch", type=int, default=512)
    ap.add_argument(
        "--residual",
        action="store_true",
        help="target = outcome - (v15-like success/board-power leaf), so the net only learns what v15 misses",
    )
    args = ap.parse_args()

    X, y, state_dim = load_corpus(args.trajectories.split(","), args.per_game)
    print(f"total samples={len(y)} mean={y.mean():.4f}", flush=True)
    if args.residual:
        g = X[:, 2150 : 2150 + 98]
        leaf = np.stack(
            [g[:, 73] - g[:, 74], g[:, 57] - g[:, 58], g[:, 55] - g[:, 56]], axis=1
        )
        A = np.concatenate([np.ones((len(leaf), 1)), leaf], axis=1)
        split_rng = np.random.default_rng(12345)
        fit_idx = split_rng.permutation(len(y))[: int(0.8 * len(y))]
        coef = np.linalg.lstsq(A[fit_idx], y[fit_idx], rcond=None)[0]
        base = A @ coef
        print(f"residual target: baseline leaf coefficients {coef}", flush=True)
        y = y - base

    weights = np.fromfile(args.template, dtype="<f4")
    assert weights[0] == SCHEMA, weights[0]
    w1_off = 1 + CARD_EMBED_FLOATS + ZONE_FLOATS + ATYPE_FLOATS
    wv_off = w1_off + HIDDEN * state_dim + HIDDEN + HIDDEN * HIDDEN + HIDDEN
    wv_off += HIDDEN * 201 + HIDDEN + 1  # w1_action, w_policy, b_policy
    assert wv_off + HIDDEN + 1 < len(weights), (wv_off, len(weights))

    def tensor(off, n):
        return torch.from_numpy(weights[off:off + n].reshape(-1).copy()).to("cuda")

    # Tail from w2_out to EOF is fixed by the schema; derive the offset from the
    # file length so we never depend on the exact v_pos length.
    tail = 3 * HIDDEN * HIDDEN + 3 * HIDDEN + 6 * HIDDEN + 2400 * 28
    w2o_off = len(weights) - tail
    assert w2o_off > wv_off + HIDDEN + 1, (w2o_off, wv_off)
    ln1_off = w2o_off + 3 * HIDDEN * HIDDEN + 3 * HIDDEN

    net = {}
    net["w1"] = tensor(w1_off, HIDDEN * state_dim).reshape(HIDDEN, state_dim)
    net["b1"] = tensor(w1_off + HIDDEN * state_dim, HIDDEN)
    net["ln1w"] = tensor(ln1_off + 4 * HIDDEN, HIDDEN)
    net["ln1b"] = tensor(ln1_off + 5 * HIDDEN, HIDDEN)
    net["w2"] = tensor(w2o_off - HIDDEN * HIDDEN - HIDDEN, HIDDEN * HIDDEN).reshape(HIDDEN, HIDDEN)
    net["b2i"] = tensor(w2o_off - HIDDEN, HIDDEN)
    net["w2o"] = tensor(w2o_off, HIDDEN * HIDDEN).reshape(HIDDEN, HIDDEN)
    net["b2o"] = tensor(w2o_off + HIDDEN * HIDDEN, HIDDEN)
    net["ln2w"] = tensor(ln1_off, HIDDEN)
    net["ln2b"] = tensor(ln1_off + HIDDEN, HIDDEN)
    net["w3"] = tensor(w2o_off + HIDDEN * HIDDEN + HIDDEN, HIDDEN * HIDDEN).reshape(HIDDEN, HIDDEN)
    net["b3i"] = tensor(w2o_off + 2 * HIDDEN * HIDDEN + HIDDEN, HIDDEN)
    net["w3o"] = tensor(w2o_off + 2 * HIDDEN * HIDDEN + 2 * HIDDEN, HIDDEN * HIDDEN).reshape(HIDDEN, HIDDEN)
    net["b3o"] = tensor(w2o_off + 3 * HIDDEN * HIDDEN + 2 * HIDDEN, HIDDEN)
    net["ln3w"] = tensor(ln1_off + 2 * HIDDEN, HIDDEN)
    net["ln3b"] = tensor(ln1_off + 3 * HIDDEN, HIDDEN)
    net["wv"] = tensor(wv_off, HIDDEN)
    net["bv"] = tensor(wv_off + HIDDEN, 1)

    def ln(x, w, b):
        mean = x.mean(dim=-1, keepdim=True)
        var = ((x - mean) ** 2).mean(dim=-1, keepdim=True)
        return (x - mean) * torch.rsqrt(var + 1e-5) * w + b

    def forward(xb, train_w1, train_b1, train_wv, train_bv):
        h = xb @ train_w1.T + train_b1
        h = torch.relu(ln(h, net["ln1w"], net["ln1b"]))
        for wi, bi, wo, bo, lw, lb in [
            ("w2", "b2i", "w2o", "b2o", "ln2w", "ln2b"),
            ("w3", "b3i", "w3o", "b3o", "ln3w", "ln3b"),
        ]:
            u = torch.relu(h @ net[wi].T + net[bi])
            h = h + (u @ net[wo].T + net[bo])
            h = ln(h, net[lw], net[lb])
        return torch.tanh(h @ train_wv + train_bv).squeeze(-1)

    W1 = torch.nn.Parameter(net["w1"].clone())
    b1 = torch.nn.Parameter(net["b1"].clone())
    Wv = torch.nn.Parameter(net["wv"].clone())
    bv = torch.nn.Parameter(net["bv"].clone())
    opt = torch.optim.Adam([W1, b1, Wv, bv], lr=args.lr)

    xt = torch.from_numpy(X).to("cuda")
    yt = torch.from_numpy(y).to("cuda")
    perm = torch.randperm(len(yt), device="cuda")
    train_idx, test_idx = perm[: int(0.8 * len(perm))], perm[int(0.8 * len(perm)) :]
    best_r, best_state = -1.0, None
    for epoch in range(args.epochs):
        W1.requires_grad_(True)
        order = train_idx[torch.randperm(len(train_idx), device="cuda")]
        for start in range(0, len(order), args.batch):
            idx = order[start : start + args.batch]
            pred = forward(xt[idx], W1, b1, Wv, bv)
            loss = ((pred - yt[idx]) ** 2).mean()
            opt.zero_grad(set_to_none=True)
            loss.backward()
            opt.step()
        with torch.no_grad():
            pred = forward(xt[test_idx], W1, b1, Wv, bv)
            err = pred - yt[test_idx]
            mse = (err ** 2).mean().item()
            r = torch.corrcoef(torch.stack([pred, yt[test_idx]]))[0, 1].item()
            if r > best_r:
                best_r = r
                best_state = (W1.detach().clone(), b1.detach().clone(), Wv.detach().clone(), bv.detach().clone())
        if epoch % 20 == 0 or epoch == args.epochs - 1:
            print(f"epoch {epoch:3d}  holdout MSE {mse:.4f}  r {r:.4f}  best_r {best_r:.4f}", flush=True)

    W1, b1, Wv, bv = best_state
    weights[w1_off : w1_off + HIDDEN * state_dim] = W1.cpu().numpy().astype("<f4").reshape(-1)
    weights[w1_off + HIDDEN * state_dim : w1_off + HIDDEN * state_dim + HIDDEN] = b1.cpu().numpy().astype("<f4")
    weights[wv_off : wv_off + HIDDEN] = Wv.cpu().numpy().astype("<f4")
    weights[wv_off + HIDDEN] = float(bv.cpu().item())
    weights.astype("<f4").tofile(args.output)
    print(f"wrote {args.output} (best holdout r={best_r:.4f})", flush=True)


if __name__ == "__main__":
    main()
