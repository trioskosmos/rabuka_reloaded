#!/usr/bin/env python3
"""Per-step diagnosis of the parity gap: index bug or logit bug?"""
import sys
import numpy as np
import torch

sys.path.insert(0, "tools")
import train_ppo as T


def main():
    corpus = T.Corpus()
    for p in sys.argv[2:]:
        corpus.merge(T.load_trajectories(p))
    corpus.finalize()
    S = len(corpus)
    print(f"corpus: {corpus.n_games} games, {S} steps, {corpus.ptr[-1]} rows")

    model = T.PolicyNet()
    model.load_state_dict(T.load_weights_bin(sys.argv[1]))
    model.eval()

    idx = np.arange(S)
    states = torch.from_numpy(corpus.states[idx])
    states = torch.cat([states, torch.zeros(S, T.ORACLE_DIM)], dim=1)
    with torch.no_grad():
        h = model.trunk(states)
        v = model.value(h)
        _, soa_np, fields = T.gather_actions(corpus, idx)
        soa = torch.from_numpy(soa_np)
        logits = model.logits_flat(h, soa, fields)
        lse = T.segment_logsumexp(logits, soa, S)
        counts = corpus.ptr[idx + 1] - corpus.ptr[idx]
        starts = np.zeros(S, dtype=np.int64)
        np.cumsum(counts[:-1], out=starts[1:])
        chosen_flat = torch.from_numpy(starts + corpus.chosen)
        lp = (logits - lse[soa])
        got = lp[chosen_flat].numpy()

    print(f"|dvalue| mean={np.abs(v.numpy() - corpus.old_value).mean():.2e}")
    d = np.abs(got - corpus.old_logp)
    print(f"|dlogp| mean={d.mean():.3e} max={d.max():.3e}  n_bad(>1e-2)={int((d>1e-2).sum())}/{S}")

    # Is there an index whose logp matches the recorded one?
    n_matches = 0
    checked = 0
    for i in range(S):
        a, b = starts[i], starts[i] + counts[i]
        row = lp[a:b].numpy()
        tgt = corpus.old_logp[i]
        if np.abs(row - tgt).min() < 1e-3:
            n_matches += 1
        checked += 1
    print(f"steps where SOME action reproduces recorded logp: {n_matches}/{checked}")

    print("\n step  nact chosen  old_logp   torch_logp  argmax  lp_argmax  max|logit|")
    for i in range(0, min(S, 12)):
        a, b = starts[i], starts[i] + counts[i]
        row = lp[a:b].numpy()
        am = int(row.argmax())
        lg = logits[a:b].numpy()
        print(
            f"{i:5d} {counts[i]:5d} {corpus.chosen[i]:5d} {corpus.old_logp[i]:10.4f}"
            f" {got[i]:10.4f} {am:7d} {row[am]:10.4f} {np.abs(lg).max():10.3f}"
        )


if __name__ == "__main__":
    main()
