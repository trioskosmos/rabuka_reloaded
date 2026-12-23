"""Does the value head actually know who is winning?

The learned-value leaf (`RolloutPolicy::NetLeaf`) only helps if `V(s)` ranks
positions by their eventual outcome. This measures exactly that, on the
trajectories the net was trained from, using the value the collector stored
(`old_value`) and the terminal reward each seat eventually received.

  py -3 tools/value_probe.py training/run/sp/corpus_10.bin

Reports Pearson r between V(s) and the game's outcome, and the AUC of "V(s)
predicts a win", pooled and split by seat. AUC 0.5 = no signal; a value head
that cannot beat ~0.6 is not a usable search leaf no matter how the search is
tuned.
"""

import struct
import sys

import numpy as np

MAGIC = 0x5242504B  # TRAJECTORY_MAGIC, see engine/src/bin/ppo_collect.rs


def read_steps(path):
    with open(path, "rb") as fh:
        buf = fh.read()
    magic, version, state_dim, action_dim = struct.unpack_from("<IIII", buf, 0)
    if magic != MAGIC:
        raise SystemExit(f"{path}: bad magic {magic:#x}")
    if version > 8:
        raise SystemExit(f"{path}: v{version} is newer than this reader (max v8)")
    oracle_dim = struct.unpack_from("<I", buf, 16)[0] if version >= 6 else 0
    pos = 20 if version >= 6 else 16
    stride = 4 + 4 * state_dim + 4 + 15 * 0 + 14 + 2 + (1 if version >= 5 else 0)
    games = []
    n = len(buf)
    while pos + 4 <= n:
        n_steps = struct.unpack_from("<I", buf, pos)[0]
        pos += 4
        if n_steps > 5000:
            break
        steps = []
        for _ in range(n_steps):
            sd = struct.unpack_from("<I", buf, pos)[0]
            if sd != state_dim:
                raise SystemExit(f"{path}: state_dim drift at step")
            pos += 4 + 4 * state_dim
            n_act = struct.unpack_from("<I", buf, pos)[0]
            pos += 4 + 15 * n_act
            chosen, logp, value, reward = struct.unpack_from("<Hfff", buf, pos)
            pos += 14
            done, seat = buf[pos], buf[pos + 1]
            pos += 2
            if version >= 5:
                pos += 1
            # Step tail in the collector's write order (ppo_collect.rs):
            # v7 admissibility mask, then the v6 oracle block, then the v8
            # search target (has_search_pi, search_value and n_actions
            # probabilities when present).
            if version >= 7:
                pos += 8
            if version >= 6:
                pos += 4 * oracle_dim
            if version >= 8:
                has_search_pi = buf[pos]
                pos += 1
                if has_search_pi:
                    pos += 4 + 4 * n_act
            steps.append((seat, value, reward, bool(done)))
        games.append(steps)
        _ = stride
    return games


def auc(score, label):
    """Rank-based AUC: P(score of a winner > score of a loser)."""
    order = np.argsort(score)
    ranks = np.empty(len(score), dtype=np.float64)
    ranks[order] = np.arange(1, len(score) + 1)
    pos = label == 1
    n_pos, n_neg = int(pos.sum()), int((~pos).sum())
    if n_pos == 0 or n_neg == 0:
        return float("nan")
    return float((ranks[pos].sum() - n_pos * (n_pos + 1) / 2) / (n_pos * n_neg))


def main(path):
    games = read_steps(path)
    values, outcomes, seats = [], [], []
    for steps in games:
        # Each seat's own terminal reward is the outcome it played for.
        final = {}
        for seat, _value, reward, done in steps:
            if done:
                final[seat] = reward
        if len(final) < 2:
            continue
        for seat, value, _reward, _done in steps:
            if seat not in final:
                continue
            values.append(value)
            outcomes.append(final[seat])
            seats.append(seat)

    v = np.asarray(values, dtype=np.float64)
    o = np.asarray(outcomes, dtype=np.float64)
    s = np.asarray(seats)
    print(f"{path}: {len(games)} games, {len(v)} recorded steps")
    print(f"  V(s):    mean {v.mean():+.3f}  std {v.std():.3f}  "
          f"min {v.min():+.3f}  max {v.max():+.3f}")
    print(f"  outcome: mean {o.mean():+.3f}  std {o.std():.3f}  "
          f"wins {(o > 0).mean():.1%}  losses {(o < 0).mean():.1%}")
    if v.std() == 0 or o.std() == 0:
        print("  no variance on one side: r undefined")
        return
    print(f"  Pearson r(V, outcome) = {np.corrcoef(v, o)[0, 1]:+.3f}")
    print(f"  AUC(V -> win)         = {auc(v, (o > 0).astype(int)):.3f}")
    for seat in (0, 1):
        m = s == seat
        if m.sum() < 10 or o[m].std() == 0:
            continue
        print(f"    seat {seat}: n={int(m.sum())} "
              f"r={np.corrcoef(v[m], o[m])[0, 1]:+.3f} "
              f"AUC={auc(v[m], (o[m] > 0).astype(int)):.3f}")


if __name__ == "__main__":
    for arg in sys.argv[1:]:
        main(arg)
