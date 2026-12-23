#!/usr/bin/env python3
"""Proper PPO trainer for the rabuka policy network (torch, CleanRL-style).

Replaces the hand-written backprop in `ppo_learn.rs`, where the bugs lived:
autograd, Adam, a real entropy bonus, gradient-norm clipping, GAE-lambda,
minibatching, KL early-stop, and a fully seeded pipeline.

Architecture contract (MUST match `engine/src/bot/neural.rs` byte for byte,
because the exported weights are loaded by the Rust collector/arena):

    h1 = relu(W1_state @ s + b1)
    h  = h1 + relu(W2_state @ h1 + b2)            # residual, NO final relu
    a  = relu(h + W1_action @ enc_i)              # per action
    logit_i = w_policy . a + b_policy             # additive head
            + q(h) . k(card_i)                    # pointer head (schema v7)
            + u[type_i] + v[zone_i] + v[pos_i]
    value   = tanh(w_value . h + b_value)

where enc_i is `ActionEncoding::encode` (see encode_actions for the exact
arithmetic, including the three sentinel guards for choice_option, card_index,
and final_cost) and the embed tables are trainable parameters.

Corpus: trajectory v4 (raw rewards; each seat's last recorded step carries
the signed terminal outcome with done=1). GAE runs per seat within each
game's step block - the two seats' steps are interleaved, so the run walk
MUST group by seat inside game boundaries, never walk the raw stream.

Parity gate: on warm start the trainer recomputes log-probs with the loaded
weights and compares them to the `old_log_prob` the Rust collector recorded
with the same weights. If the reimplementation of forward/encode diverges,
this catches it BEFORE a single update, instead of after an overnight run.

Usage:
    python tools/train_ppo.py cycle.bin --init policy.bin --out policy_next.bin
"""

import argparse
import os
import random
import struct
import time

# Must be set before torch imports: reduces fragmentation on the 4GB laptop
# GPU (an OOM inside clip_grad_norm was hit without it).
os.environ.setdefault("PYTORCH_CUDA_ALLOC_CONF", "expandable_segments:True")

import numpy as np

import torch
import torch.nn as nn
import torch.nn.functional as F

# ── Architecture constants (mirror engine/src/bot/{neural,encoding}.rs) ─────
CARD_EMBED_DIM = 128
ZONE_EMBED_DIM = 16
ACTION_TYPE_EMBED_DIM = 16
ACTION_TYPE_COUNT = 25
POSITION_FEATURES = 4
STAGE_ABILITY_FEATURES = 13
NUM_ZONES = 15
GLOBAL_FEATURES = 98
CARD_EMBED_TABLE_SIZE = 2400
# obs v2 (schema v8) blocks, appended to the flat state in this exact order
# (engine EncodedState::flatten): damage, history, belief.
DAMAGE_FEATURES = 12   # engine DAMAGE_FEATURES (observation.rs)
HISTORY_FEATURES = 128  # 32 events x 4 dims (encoding.rs)
BELIEF_FEATURES = 10    # revealed-info counters (encoding.rs)
ORACLE_DIM = CARD_EMBED_DIM + 4  # train-time-only Suphx block (encoding.rs)
# HIDDEN 512 (was 256): the trunk now digests the obs-v2 blocks; see the
# engine-side note in neural.rs. ~4.3M params.
HIDDEN = 512
CARD_KEY_DIM = 64

CARD_ATTR_DIM = 28
HAND_ATTR_SLOTS = 10
CARD_SLOT_ATTR_FEATURES = (HAND_ATTR_SLOTS + 3 + 3 + 3) * CARD_ATTR_DIM  # 532
SELECTED_HAND_FEATURES = HAND_ATTR_SLOTS  # 10 (schema v11)

ACTION_ENC_DIM = (
    ACTION_TYPE_EMBED_DIM + CARD_EMBED_DIM + ZONE_EMBED_DIM
    + POSITION_FEATURES + 9 + CARD_ATTR_DIM  # ACTION_EXTRA_FEATURES + CARD_ATTR_DIM
)
# What the RUST net sees (and what the export contains) - no oracle block.
STATE_DIM = (
    10 * CARD_EMBED_DIM
    + 6 * (CARD_EMBED_DIM + POSITION_FEATURES + STAGE_ABILITY_FEATURES)
    + GLOBAL_FEATURES
    + DAMAGE_FEATURES
    + HISTORY_FEATURES
    + BELIEF_FEATURES
    + CARD_SLOT_ATTR_FEATURES
    + SELECTED_HAND_FEATURES
)  # 2940
# What the TRAINER'S trunk sees: engine state + the oracle block appended.
TRUNK_INPUT_DIM = STATE_DIM + ORACLE_DIM
SCHEMA_VERSION = 11.0

TRAJECTORY_MAGIC = 0x5242504B
TRAJECTORY_VERSION = 8

# Export layout (byte-compatible with Rust save/load). NOTE: w1_state here is
# the ENGINE dim; the training parameter w1_state_train is TRUNK_INPUT_DIM and
# is sliced on export.
WEIGHT_LAYOUT = [
    ("card_embed", (CARD_EMBED_TABLE_SIZE, CARD_EMBED_DIM)),
    ("zone_embed", (NUM_ZONES, ZONE_EMBED_DIM)),
    ("action_type_embed", (ACTION_TYPE_COUNT, ACTION_TYPE_EMBED_DIM)),
    ("w1_state", (HIDDEN, STATE_DIM)),
    ("b1", (HIDDEN,)),
    ("w2_state", (HIDDEN, HIDDEN)),
    ("b2", (HIDDEN,)),
    ("w1_action", (HIDDEN, ACTION_ENC_DIM)),
    ("w_policy", (HIDDEN,)),
    ("b_policy", ()),
    ("w_value", (HIDDEN,)),
    ("b_value", ()),
    ("card_key", (CARD_EMBED_TABLE_SIZE, CARD_KEY_DIM)),
    ("q_proj", (HIDDEN, CARD_KEY_DIM)),
    ("u_type", (ACTION_TYPE_COUNT,)),
    ("v_zone", (NUM_ZONES,)),
    ("v_pos", (POSITION_FEATURES,)),
    ("w2_out", (HIDDEN, HIDDEN)),
    ("b2_out", (HIDDEN,)),
    ("w3_state", (HIDDEN, HIDDEN)),
    ("b3", (HIDDEN,)),
    ("w3_out", (HIDDEN, HIDDEN)),
    ("b3_out", (HIDDEN,)),
    ("ln1_w", (HIDDEN,)),
    ("ln1_b", (HIDDEN,)),
    ("ln2_w", (HIDDEN,)),
    ("ln2_b", (HIDDEN,)),
    ("ln3_w", (HIDDEN,)),
    ("ln3_b", (HIDDEN,)),
]

# 15 bytes per action as written by ppo_collect.rs:
# [atype u8][card_id i16][zone u8][pos u8][ability u8][choice u16]
# [flags u8][final_cost u8][card_index u8][count u8][pad u8 x3]
FIELD_ORDER = [
    "action_type", "card_id", "zone", "position", "ability_index",
    "choice_option", "flags", "final_cost", "card_index", "card_indices_count",
]


# ── Corpus reader (trajectory v4) ───────────────────────────────────────────

class Corpus:
    """Flattened steps with per-step action slices and game boundaries."""

    def __init__(self):
        self.states = []          # list of [STATE_DIM] f32 -> [S, STATE_DIM]
        # v6: per-step oracle block (Suphx guiding, train-time-only). [S, ORACLE_DIM]
        self.oracle = []
        self.fields = []          # list of per-step [n_i, 10] i64
        self.chosen = []          # list of int -> [S]
        self.old_logp = []        # list of float -> [S]
        self.old_value = []       # list of float -> [S]
        self.reward = []          # list of float -> [S]
        self.done = []            # list of bool -> [S]
        self.seat = []            # list of int -> [S]
        # v5: opponent-next-action type per step (255 = none).
        self.opp_next = []        # list of int (255 = none) -> [S]
        self.opp_next_ok = True
        # v7: per-step admissibility mask (bit i = action i was admissible).
        self.masks = []
        self.mask_ok = True
        # v8: Gumbel-PUCT improved target policy & search root value.
        self.has_search_pi = []   # list of bool -> [S]
        self.search_value = []    # list of float -> [S]
        self.search_pi = []       # list of [n_i] f32 -> flat_search_pi [M]
        self.game_ranges = []     # [(start, end)] into the step axis
        self.n_games = 0
        self.finalized = False

    def finalize(self):
        if self.finalized:
            return
        self.states = (
            np.stack(self.states) if self.states
            else np.zeros((0, STATE_DIM), np.float32)
        )
        self.oracle = (
            np.stack(self.oracle) if len(self.oracle) == len(self.chosen)
            else np.zeros((len(self.chosen), ORACLE_DIM), np.float32)
        )
        self.chosen = np.asarray(self.chosen, dtype=np.int64)
        self.old_logp = np.asarray(self.old_logp, dtype=np.float32)
        self.old_value = np.asarray(self.old_value, dtype=np.float32)
        self.reward = np.asarray(self.reward, dtype=np.float32)
        self.done = np.asarray(self.done, dtype=np.bool_)
        self.seat = np.asarray(self.seat, dtype=np.int64)
        if self.opp_next_ok and len(self.opp_next) == len(self.chosen):
            self.opp_next = np.asarray(
                [(-1 if v == 255 else v) for v in self.opp_next], dtype=np.int64
            )
        else:
            self.opp_next = np.full(len(self.chosen), -1, dtype=np.int64)
        if self.mask_ok and len(self.masks) == len(self.chosen):
            self.masks = np.asarray(self.masks, dtype=np.uint64)
        else:
            self.masks = np.full(len(self.chosen), np.uint64(2**64 - 1), np.uint64)
        self.has_search_pi = (
            np.asarray(self.has_search_pi, dtype=np.bool_)
            if len(self.has_search_pi) == len(self.chosen)
            else np.zeros(len(self.chosen), dtype=np.bool_)
        )
        self.search_value = (
            np.asarray(self.search_value, dtype=np.float32)
            if len(self.search_value) == len(self.chosen)
            else np.zeros(len(self.chosen), dtype=np.float32)
        )
        self.ptr = np.zeros(len(self.fields) + 1, dtype=np.int64)
        self.ptr[1:] = np.cumsum([len(f) for f in self.fields])
        self.flat_fields = (
            np.concatenate(self.fields) if self.fields
            else np.zeros((0, 10), dtype=np.int64)
        )
        self.fields = None
        if self.search_pi and len(self.search_pi) == len(self.chosen):
            self.flat_search_pi = np.concatenate(self.search_pi).astype(np.float32)
        else:
            self.flat_search_pi = np.zeros(len(self.flat_fields), dtype=np.float32)
            for si in range(len(self.chosen)):
                ch = int(self.chosen[si])
                a0 = int(self.ptr[si])
                if a0 + ch < int(self.ptr[si + 1]):
                    self.flat_search_pi[a0 + ch] = 1.0
        self.search_pi = None
        self.finalized = True

    def __len__(self):
        return len(self.chosen)

    def merge(self, other):
        """Concatenate another unfinalized corpus, keeping game boundaries intact."""
        if other.n_games == 0:
            return
        if self.n_games == 0:
            self.states, self.oracle, self.fields = (
                other.states, other.oracle, other.fields)
            self.chosen, self.old_logp, self.old_value = (
                other.chosen, other.old_logp, other.old_value)
            self.reward, self.done, self.seat = other.reward, other.done, other.seat
            self.opp_next, self.opp_next_ok = (
                other.opp_next, other.opp_next_ok)
            self.masks, self.mask_ok = other.masks, other.mask_ok
            self.has_search_pi, self.search_value, self.search_pi = (
                other.has_search_pi, other.search_value, other.search_pi)
            self.game_ranges, self.n_games = other.game_ranges, other.n_games
            return
        offset = len(self.chosen)
        self.states.extend(other.states)
        self.oracle.extend(other.oracle)
        self.fields.extend(other.fields)
        self.chosen.extend(other.chosen)
        self.old_logp.extend(other.old_logp)
        self.old_value.extend(other.old_value)
        self.reward.extend(other.reward)
        self.done.extend(other.done)
        self.seat.extend(other.seat)
        self.opp_next.extend(other.opp_next)
        self.opp_next_ok = self.opp_next_ok and other.opp_next_ok
        self.masks.extend(other.masks)
        self.mask_ok = self.mask_ok and other.mask_ok
        self.has_search_pi.extend(other.has_search_pi)
        self.search_value.extend(other.search_value)
        self.search_pi.extend(other.search_pi)
        self.game_ranges.extend(
            (g0 + offset, g1 + offset) for g0, g1 in other.game_ranges
        )
        self.n_games += other.n_games

    @classmethod
    def merge_finalized(cls, corpora):
        """Concatenate finalized corpora quickly without intermediate lists."""
        out = cls()
        nonempty = [c for c in corpora if len(c) > 0]
        all_ranges = []
        offset = 0
        total_games = 0
        for c in corpora:
            for g0, g1 in c.game_ranges:
                all_ranges.append((int(g0) + offset, int(g1) + offset))
            offset += len(c)
            total_games += int(c.n_games)
        out.game_ranges = all_ranges
        out.n_games = total_games
        if not nonempty:
            out.states = np.zeros((0, STATE_DIM), np.float32)
            out.oracle = np.zeros((0, ORACLE_DIM), np.float32)
            out.flat_fields = np.zeros((0, 10), np.int64)
            out.ptr = np.zeros(1, np.int64)
            out.chosen = np.zeros(0, np.int64)
            out.old_logp = np.zeros(0, np.float32)
            out.old_value = np.zeros(0, np.float32)
            out.reward = np.zeros(0, np.float32)
            out.done = np.zeros(0, np.bool_)
            out.seat = np.zeros(0, np.int64)
            out.opp_next = np.zeros(0, np.int64)
            out.masks = np.zeros(0, np.uint64)
            out.has_search_pi = np.zeros(0, np.bool_)
            out.search_value = np.zeros(0, np.float32)
            out.flat_search_pi = np.zeros(0, np.float32)
            out.fields = None
            out.search_pi = None
            out.finalized = True
            return out
        for attr in (
            "states", "oracle", "flat_fields", "chosen", "old_logp", "old_value",
            "reward", "done", "seat", "opp_next", "masks",
            "has_search_pi", "search_value", "flat_search_pi",
        ):
            setattr(out, attr, np.concatenate([getattr(c, attr) for c in nonempty], axis=0))
        counts = np.concatenate([c.ptr[1:] - c.ptr[:-1] for c in nonempty])
        out.ptr = np.zeros(len(out.chosen) + 1, dtype=np.int64)
        np.cumsum(counts, out=out.ptr[1:])
        out.fields = None
        out.search_pi = None
        out.finalized = True
        return out


def load_trajectories(path):
    path = path.strip()
    with open(path, "rb") as fh:
        buf = fh.read()
    if len(buf) < 20:
        raise SystemExit(f"{path}: too small ({len(buf)} bytes)")
    magic, version, state_dim, action_dim = struct.unpack_from("<IIII", buf, 0)
    if magic != TRAJECTORY_MAGIC:
        raise SystemExit(f"{path}: bad magic {magic:#x}")
    if version < 5:
        raise SystemExit(
            f"{path}: trajectory v{version} predates the obs-v2 collector; "
            "recollect with the v6 collector"
        )
    has_opp_next = version >= 5
    has_mask = version >= 7
    if version >= 6:
        oracle_dim = struct.unpack_from("<I", buf, 16)[0]
        pos = 20
    else:
        raise SystemExit(
            f"{path}: trajectory v5 cannot be trained on with the current net "
            "(state_dim mismatch); recollect"
        )
    if state_dim != STATE_DIM or action_dim != ACTION_ENC_DIM:
        raise SystemExit(
            f"{path}: dims {state_dim}/{action_dim} != expected "
            f"{STATE_DIM}/{ACTION_ENC_DIM} (schema drift)"
        )
    if oracle_dim != ORACLE_DIM:
        raise SystemExit(f"{path}: oracle_dim {oracle_dim} != {ORACLE_DIM}")
    corpus = Corpus()
    corpus.opp_next_ok = has_opp_next
    n_bytes = len(buf)
    while pos + 4 <= n_bytes:
        n_steps = struct.unpack_from("<I", buf, pos)[0]
        pos += 4
        if n_steps > 5000:
            break
        if n_steps == 0:
            corpus.game_ranges.append((len(corpus.chosen), len(corpus.chosen)))
            corpus.n_games += 1
            continue
        g_start = len(corpus.chosen)
        for _ in range(n_steps):
            sd = struct.unpack_from("<I", buf, pos)[0]
            pos += 4
            if sd != STATE_DIM:
                raise SystemExit(f"{path}: step state_dim {sd} != {STATE_DIM}")
            corpus.states.append(
                np.frombuffer(buf, dtype="<f4", count=STATE_DIM, offset=pos).copy()
            )
            pos += 4 * STATE_DIM
            n_act = struct.unpack_from("<I", buf, pos)[0]
            pos += 4
            raw = np.frombuffer(buf, dtype=np.uint8, count=n_act * 15, offset=pos)
            pos += 15 * n_act
            raw = raw.reshape(n_act, 15)
            corpus.fields.append(
                np.stack(
                    [
                        raw[:, 0].astype(np.int64),
                        raw[:, 1:3].copy().view("<i2").astype(np.int64).ravel(),
                        raw[:, 3].astype(np.int64),
                        raw[:, 4].astype(np.int64),
                        raw[:, 5].astype(np.int64),
                        raw[:, 6:8].copy().view("<u2").astype(np.int64).ravel(),
                        raw[:, 8].astype(np.int64),
                        raw[:, 9].astype(np.int64),
                        raw[:, 10].astype(np.int64),
                        raw[:, 11].astype(np.int64),
                    ],
                    axis=1,
                )
            )
            chosen, old_logp, old_value, reward = struct.unpack_from("<Hfff", buf, pos)
            pos += 14
            done, seat = buf[pos], buf[pos + 1]
            pos += 2
            if has_opp_next:
                corpus.opp_next.append(buf[pos])
                pos += 1
            if has_mask:
                corpus.masks.append(struct.unpack_from("<Q", buf, pos)[0])
                pos += 8
            if version >= 6:
                corpus.oracle.append(
                    np.frombuffer(buf, dtype="<f4", count=ORACLE_DIM, offset=pos).copy()
                )
                pos += 4 * ORACLE_DIM
            if version >= 8:
                has_spi = bool(buf[pos])
                pos += 1
                if has_spi:
                    sval = struct.unpack_from("<f", buf, pos)[0]
                    pos += 4
                    spi = np.frombuffer(buf, dtype="<f4", count=n_act, offset=pos).copy()
                    pos += 4 * n_act
                else:
                    sval = 0.0
                    spi = np.zeros(n_act, dtype=np.float32)
                    if chosen < n_act:
                        spi[chosen] = 1.0
            else:
                has_spi = False
                sval = 0.0
                spi = np.zeros(n_act, dtype=np.float32)
                if chosen < n_act:
                    spi[chosen] = 1.0
            corpus.chosen.append(chosen)
            corpus.old_logp.append(old_logp)
            corpus.old_value.append(old_value)
            corpus.reward.append(reward)
            corpus.done.append(bool(done))
            corpus.seat.append(seat)
            corpus.has_search_pi.append(has_spi)
            corpus.search_value.append(sval)
            corpus.search_pi.append(spi)
        corpus.game_ranges.append((g_start, len(corpus.chosen)))
        corpus.n_games += 1
    return corpus


def load_trajectories_cached(path, use_cache=False):
    """Load and finalize a trajectory file, optionally via uncompressed .cache.npz."""
    path = path.strip()
    cache_path = path + ".cache.npz"
    if use_cache and os.path.isfile(cache_path) and os.path.getmtime(cache_path) >= os.path.getmtime(path):
        try:
            with np.load(cache_path, allow_pickle=False) as d:
                if d["states"].shape[1] == STATE_DIM:
                    c = Corpus()
                    for attr in (
                        "states", "oracle", "flat_fields", "ptr", "chosen", "old_logp",
                        "old_value", "reward", "done", "seat", "opp_next", "masks",
                        "has_search_pi", "search_value", "flat_search_pi",
                    ):
                        setattr(c, attr, np.array(d[attr], copy=True))
                    gr = d["game_ranges"]
                    c.game_ranges = [(int(r[0]), int(r[1])) for r in gr]
                    c.n_games = int(d["n_games"])
                    c.fields = None
                    c.search_pi = None
                    c.finalized = True
                    return c
        except Exception:
            pass
    c = load_trajectories(path)
    c.finalize()
    if use_cache:
        tmp_path = path + ".cache.tmp.npz"
        gr_arr = (
            np.asarray(c.game_ranges, dtype=np.int64)
            if c.game_ranges
            else np.zeros((0, 2), dtype=np.int64)
        )
        np.savez(
            tmp_path,
            states=c.states,
            oracle=c.oracle,
            flat_fields=c.flat_fields,
            ptr=c.ptr,
            chosen=c.chosen,
            old_logp=c.old_logp,
            old_value=c.old_value,
            reward=c.reward,
            done=c.done,
            seat=c.seat,
            opp_next=c.opp_next,
            masks=c.masks,
            has_search_pi=c.has_search_pi,
            search_value=c.search_value,
            flat_search_pi=c.flat_search_pi,
            game_ranges=gr_arr,
            n_games=np.int64(c.n_games),
        )
        os.replace(tmp_path, cache_path)
    return c


def compute_mc_returns(corpus, gamma):
    """Per-seat discounted Monte-Carlo returns within game boundaries, clamped [-1, 1]."""
    ret = np.zeros(len(corpus), dtype=np.float32)
    for g0, g1 in corpus.game_ranges:
        for seat in (0, 1):
            idx = [i for i in range(g0, g1) if corpus.seat[i] == seat]
            g = 0.0
            for i in reversed(idx):
                g = float(corpus.reward[i]) + (0.0 if corpus.done[i] else gamma * g)
                ret[i] = g
    return np.clip(ret, -1.0, 1.0)


# ── GAE per seat-run inside game boundaries ─────────────────────────────────

def compute_gae(corpus, gamma, lam, values=None):
    """GAE-lambda over each seat's own decision sequence within a game.

    Both seats' steps are interleaved in the stream; walking i+1 would mix
    the opponent's states into the bootstrap. Group by seat per game instead.
    Value bootstrap uses the provided `values` (e.g. asymmetric critic) or the
    behaviour policy's stored `old_value`; `done` bootstraps to 0 (true terminal).
    """
    S = len(corpus)
    adv = np.zeros(S, dtype=np.float32)
    ret = np.zeros(S, dtype=np.float32)
    V = corpus.old_value if values is None else values
    for g0, g1 in corpus.game_ranges:
        for seat in (0, 1):
            idx = [i for i in range(g0, g1) if corpus.seat[i] == seat]
            if not idx:
                continue
            gae = 0.0
            for j in range(len(idx) - 1, -1, -1):
                i = idx[j]
                v = V[i]
                if corpus.done[i]:
                    # Terminal: the collector wrote the signed outcome here.
                    delta = corpus.reward[i] - v
                    gae = delta
                else:
                    # Bootstrap from this seat's next recorded step; if this
                    # is the seat's un-flagged last step (defensive - the v4
                    # collector always flags it), bootstrap from 0.
                    # Include `corpus.reward[i]` so per-step potential-based
                    # shaping actually enters GAE instead of being dropped.
                    next_v = V[idx[j + 1]] if j + 1 < len(idx) else 0.0
                    delta = corpus.reward[i] + gamma * next_v - v
                    gae = delta + gamma * lam * gae
                adv[i] = gae
                ret[i] = gae + v
    return adv, ret


# ── Model ───────────────────────────────────────────────────────────────────

class PolicyNet(nn.Module):
    def __init__(self):
        super().__init__()
        for name, shape in WEIGHT_LAYOUT:
            if name == "w1_state":
                # Training trunk input = engine state + oracle block. The
                # oracle COLUMNS start at zero (padded on warm start), so the
                # initial policy is exactly the exported one and the parity
                # gate (which zeroes the oracle) compares like for like.
                shape = (HIDDEN, TRUNK_INPUT_DIM)
            init_t = torch.ones(shape) if name in ("ln1_w", "ln2_w", "ln3_w") else torch.zeros(shape)
            setattr(self, name, nn.Parameter(init_t, requires_grad=True))
        # Schema v10: fixed per-card printed attribute table (not trained by
        # Adam, exported verbatim at the end of the checkpoint).
        self.register_buffer("card_attrs", torch.zeros(CARD_EMBED_TABLE_SIZE, CARD_ATTR_DIM))

    def trunk(self, states_full):
        """states_full: [B, TRUNK_INPUT_DIM] = engine state ++ masked oracle."""
        h0 = F.relu(
            F.layer_norm(
                F.linear(states_full, self.w1_state, self.b1),
                (HIDDEN,),
                self.ln1_w,
                self.ln1_b,
                1e-5,
            )
        )
        u1 = F.relu(F.linear(h0, self.w2_state, self.b2))
        h1 = F.layer_norm(
            h0 + F.linear(u1, self.w2_out, self.b2_out),
            (HIDDEN,),
            self.ln2_w,
            self.ln2_b,
            1e-5,
        )
        u2 = F.relu(F.linear(h1, self.w3_state, self.b3))
        return F.layer_norm(
            h1 + F.linear(u2, self.w3_out, self.b3_out),
            (HIDDEN,),
            self.ln3_w,
            self.ln3_b,
            1e-5,
        )

    def value(self, h):
        # w_value/b_value are 1-D vectors in the Rust layout; plain matmul
        # (F.linear would demand a 2-D weight and the old squeeze(1) crashed
        # on the 1-D result).
        return torch.tanh(h @ self.w_value + self.b_value)

    def encode_actions(self, fields):
        """Exact port of ActionEncoding::encode_with_attrs (vectorised).

        fields: [N, 10] int64 in FIELD_ORDER.
        """
        atype = fields[:, 0]
        cid = fields[:, 1]
        zone = fields[:, 2]
        pos = fields[:, 3]
        ability = fields[:, 4]
        choice = fields[:, 5]
        flags = fields[:, 6]
        fcost = fields[:, 7]
        cidx = fields[:, 8]
        ccount = fields[:, 9]

        # No clamp: the Rust encoder only emits indices of the ENCODED action
        # set (< ACTION_TYPE_COUNT), so an out-of-range value here is a data
        # bug and should fail loudly instead of training a wrong embedding.
        a_emb = self.action_type_embed[atype]
        # cid < 0 -> zeros; cid >= table size -> Rust reads row 0 (the `else`
        # branch of encode() takes card_embed[..CARD_EMBED_DIM]).
        cid_ok = (cid >= 0)
        row = torch.where(cid < CARD_EMBED_TABLE_SIZE, cid.clamp(0, CARD_EMBED_TABLE_SIZE - 1), torch.zeros_like(cid))
        c_emb = self.card_embed[row] * cid_ok.unsqueeze(1)
        z_emb = self.zone_embed[zone.clamp(0, NUM_ZONES - 1)]

        zero_f = lambda t: torch.zeros_like(t, dtype=torch.float32)
        one_f = lambda t: torch.ones_like(t, dtype=torch.float32)
        extras = torch.stack(
            [
                pos.float() / 3.0,
                torch.where(choice == 65535, zero_f(choice), one_f(choice)),
                zero_f(pos),
                zero_f(pos),
                ability.float() / 8.0,
                torch.where(choice == 65535, zero_f(choice), choice.float() / 16.0),
                torch.where(cidx == 255, zero_f(cidx), cidx.float() / 16.0),
                ccount.float() / 8.0,
                ((flags & 1) != 0).float(),
                ((flags & 2) != 0).float(),
                ((flags & 4) != 0).float(),
                ((flags & 8) != 0).float(),
                torch.where(fcost == 255, zero_f(fcost), fcost.float() / 12.0),
            ],
            dim=1,
        )
        attr_ok = cid_ok & (cid < CARD_EMBED_TABLE_SIZE)
        c_attr = self.card_attrs[row] * attr_ok.unsqueeze(1)
        return torch.cat([a_emb, c_emb, z_emb, extras, c_attr], dim=1)

    def logits_flat(self, h, step_of_action, fields, masks=None):
        """h: [B, HIDDEN]; step_of_action: [M]; fields: [M, 10]. -> [M].

        `masks` is the per-action admissibility bit vector (v7 trajectories):
        actions outside it were not part of the behaviour distribution, so they
        must not enter the normaliser. Applying it here - before the logsumexp,
        in both the parity pass and the update - is what makes the recorded
        log-prob reproducible.
        """
        q = h @ self.q_proj  # [B, 64]
        enc = self.encode_actions(fields)  # [M, 173]
        a = F.relu(h[step_of_action] + F.linear(enc, self.w1_action))
        base = a @ self.w_policy + self.b_policy

        cid = fields[:, 1].clamp(min=0)
        key_ok = cid < CARD_EMBED_TABLE_SIZE
        key = self.card_key[torch.where(key_ok, cid, torch.zeros_like(cid))]
        ptr_dot = (q[step_of_action] * key * key_ok.unsqueeze(1)).sum(dim=1)

        atype, zone, pos = fields[:, 0], fields[:, 2], fields[:, 3]
        u_ok = atype < ACTION_TYPE_COUNT
        z_ok = zone < NUM_ZONES
        p_ok = pos < POSITION_FEATURES
        pointer = (
            ptr_dot
            + self.u_type[torch.where(u_ok, atype, torch.zeros_like(atype))] * u_ok.float()
            + self.v_zone[torch.where(z_ok, zone, torch.zeros_like(zone))] * z_ok.float()
            + self.v_pos[torch.where(p_ok, pos, torch.zeros_like(pos))] * p_ok.float()
        )
        out = base + pointer
        if masks is not None:
            # A large FINITE negative, not -inf: torch.where() evaluates both
            # branches, so 0 * (-inf) in the entropy term is nan, and one nan
            # gradient poisons every shared parameter (pg_loss, v_loss and
            # grad_norm all came back nan on the first masked run). exp(-1e9)
            # is exactly 0 in f32, so the distribution is identical.
            out = out.masked_fill(~masks, -1e9)
        return out


# ── Opponent-next-action auxiliary head (Jaxcalibur pattern) ────────────────

class OppActionHead(torch.nn.Module):
    """TRAINING-ONLY head: predicts the opponent's next action TYPE from the
    same trunk features the policy/value heads use.

    Why: with terminal-only rewards, every step's only gradient signal is the
    (sparse) policy + value loss. This head adds a dense, self-supervised
    classification task on information the corpus already contains - the
    interleaved opponent seat's next chosen action - so every step teaches
    the trunk something even when the game outcome is far away. Jaxcalibur's
    author credits their equivalent head with a substantial strength gain.

    Deliberately NOT part of WEIGHT_LAYOUT: the exported binary (and every
    Rust binary) is untouched; this head lives and dies with the trainer.
    """

    def __init__(self):
        super().__init__()
        self.fc = torch.nn.Linear(HIDDEN, ACTION_TYPE_COUNT)

    def forward(self, h):
        return self.fc(h)


class BssdAdvantage(torch.nn.Module):
    """TRAINING-ONLY pooled advantage model for BSSD-style search denoising.

    Predicts the centred search advantage `log pi_search - log pi_theta` from
    the same trunk/action features the policy head uses. At a node we shrink
    the raw search label toward this pooled estimate when search is noisy,
    following the Borrowed-Strength Search Distillation pattern:

        gamma = sigma_u^2 / (sigma_u^2 + s_n^2)
        target ∝ pi_theta * exp(clip(gamma*y + (1-gamma)*m, ±clip))

    We do not have per-node Q variance in the v8 corpus, so `s_n^2` is proxied
    by `1 - max_a pi_search(a)`: a flat search distribution is a noisy one, a
    peaked one is confident. `sigma_u^2` is an EMA of this model's squared
    prediction error.
    """

    def __init__(self, action_dim, hidden=128):
        super().__init__()
        self.net = torch.nn.Sequential(
            torch.nn.Linear(HIDDEN + action_dim, hidden),
            torch.nn.ReLU(),
            torch.nn.Linear(hidden, 1),
        )

    def forward(self, h_state, action_enc):
        return self.net(torch.cat([h_state, action_enc], dim=1)).squeeze(-1)


class AsymCritic(torch.nn.Module):
    """Training-only Asymmetric Perfect-Information Critic V(s, oracle).

    Reads the public state plus the simulator's hidden opponent-hand oracle
    block to compute lower-variance GAE advantages without ever leaking the
    oracle into the exported obs-only actor policy.
    """

    def __init__(self):
        super().__init__()
        self.net = nn.Sequential(
            nn.Linear(TRUNK_INPUT_DIM, 256),
            nn.ReLU(),
            nn.Linear(256, 256),
            nn.ReLU(),
            nn.Linear(256, 1),
        )

    def forward(self, states_full):
        return torch.tanh(self.net(states_full).squeeze(-1))


def segment_logsumexp(flat_logits, step_of_action, n_steps):
    """Per-step logsumexp over its actions (scatter-based, no padding)."""
    mx = torch.full(
        (n_steps,), -torch.inf, device=flat_logits.device, dtype=flat_logits.dtype
    )
    mx = mx.scatter_reduce(0, step_of_action, flat_logits, reduce="amax", include_self=True)
    shifted = flat_logits - mx[step_of_action]
    sumexp = torch.zeros(n_steps, device=flat_logits.device, dtype=flat_logits.dtype)
    sumexp = sumexp.index_add(0, step_of_action, shifted.exp())
    return mx + (sumexp + 1e-37).log()


# ── Weight file IO (schema v7, byte-compatible with Rust save/load) ────────

def load_weights_bin(path):
    buf = open(path, "rb").read()
    pos = 0
    (version,) = struct.unpack_from("<f", buf, pos)
    pos += 4
    if version != SCHEMA_VERSION:
        # Same rule as the Rust loader (see neural.rs): schema v8 changed the
        # trunk shape, so one-version-back loading would read a v7 file at
        # wrong strides. The obs-v2 lineage starts fresh.
        raise SystemExit(
            f"{path}: unsupported policy schema version {version} "
            f"(this trainer loads schema {SCHEMA_VERSION} only)"
        )
    sd = {}
    pointer_names = {"card_key", "q_proj", "u_type", "v_zone", "v_pos"}
    for name, shape in WEIGHT_LAYOUT:
        n = int(np.prod(shape)) if shape else 1
        if version < 7.0 and name in pointer_names:
            sd[name] = torch.zeros(shape)  # v6: inert zero pointer head
            continue
        need = 4 * n
        if pos + need > len(buf):
            raise SystemExit(f"{path}: truncated at {name}")
        arr = np.frombuffer(buf, dtype="<f4", count=n, offset=pos).reshape(shape)
        pos += need
        sd[name] = torch.from_numpy(arr.copy())
    # Warm start: the file carries the ENGINE trunk (STATE_DIM cols); pad the
    # oracle columns with zeros so the oracle block starts inert.
    sd["w1_state"] = torch.cat(
        [sd["w1_state"], torch.zeros(HIDDEN, ORACLE_DIM)], dim=1
    )
    attr_n = CARD_EMBED_TABLE_SIZE * CARD_ATTR_DIM
    need_attr = 4 * attr_n
    if version >= 10.0 and pos + need_attr <= len(buf):
        arr = np.frombuffer(buf, dtype="<f4", count=attr_n, offset=pos).reshape(
            (CARD_EMBED_TABLE_SIZE, CARD_ATTR_DIM)
        )
        pos += need_attr
        sd["card_attrs"] = torch.from_numpy(arr.copy())
    else:
        sd["card_attrs"] = torch.zeros(CARD_EMBED_TABLE_SIZE, CARD_ATTR_DIM)
    return sd


def export_weights_bin(model, path):
    parts = [struct.pack("<f", SCHEMA_VERSION)]
    for name, shape in WEIGHT_LAYOUT:
        t = getattr(model, name).detach().cpu().to(torch.float32).numpy()
        if name == "w1_state":
            # Slice off the train-time-only oracle columns: the exported net
            # (and every Rust reader) sees the engine state dim only.
            t = t[:, :STATE_DIM]
        if t.shape != shape:
            raise SystemExit(f"export: {name} shape {t.shape} != {shape}")
        parts.append(np.ascontiguousarray(t, dtype="<f4").tobytes())
    attrs = model.card_attrs.detach().cpu().to(torch.float32).numpy()
    if attrs.shape != (CARD_EMBED_TABLE_SIZE, CARD_ATTR_DIM):
        raise SystemExit(f"export: card_attrs shape {attrs.shape}")
    parts.append(np.ascontiguousarray(attrs, dtype="<f4").tobytes())
    blob = b"".join(parts)
    with open(path, "wb") as fh:
        fh.write(blob)
    return len(blob)


# ── Gather helper ───────────────────────────────────────────────────────────

def gather_actions(corpus, idx):
    """Concatenated action rows + per-action step ids + admissibility bits."""
    counts = corpus.ptr[idx + 1] - corpus.ptr[idx]
    rows = np.concatenate([np.arange(corpus.ptr[i], corpus.ptr[i + 1]) for i in idx])
    step_of_action = np.repeat(np.arange(len(idx)), counts)
    fields = torch.from_numpy(corpus.flat_fields[rows])
    # v7 mask: bit j of step i's u64 says action j was sampled under the
    # behaviour distribution. `local` is the action's index inside its step.
    local = np.arange(rows.size, dtype=np.uint64) - np.repeat(
        np.cumsum(counts, dtype=np.int64) - counts, counts
    ).astype(np.uint64)
    bits = np.repeat(corpus.masks[idx], counts) >> local
    allowed = torch.from_numpy((bits & np.uint64(1)).astype(np.bool_))
    return rows, step_of_action, fields, allowed


# ── Training ────────────────────────────────────────────────────────────────

@torch.no_grad()
def evaluate_logp_value(model, corpus, device, idx_all, chunk=4096):
    """No-grad pass: chosen-action logp + value for the given step indices.

    The oracle block is ZERO here on purpose: this function must reproduce
    the Rust net (which has no oracle input) bit for bit - the parity gate
    depends on it. Training applies the annealed oracle mask separately.
    """
    model.eval()
    logps = np.zeros(len(idx_all), dtype=np.float64)
    vals = np.zeros(len(idx_all), dtype=np.float64)
    for start in range(0, len(idx_all), chunk):
        idx = idx_all[start:start + chunk]
        states = torch.from_numpy(corpus.states[idx]).to(device)
        states = torch.cat(
            [states, torch.zeros(len(idx), ORACLE_DIM, device=device)], dim=1
        )
        h = model.trunk(states)
        v = model.value(h)
        _, soa_np, fields, allowed = gather_actions(corpus, idx)
        soa = torch.from_numpy(soa_np).to(device)
        logits = model.logits_flat(h, soa, fields.to(device), allowed.to(device))
        lse = segment_logsumexp(logits, soa, len(idx))
        counts = corpus.ptr[idx + 1] - corpus.ptr[idx]
        starts = np.zeros(len(idx), dtype=np.int64)
        np.cumsum(counts[:-1], out=starts[1:])
        chosen_flat = torch.from_numpy(starts + corpus.chosen[idx]).to(device)
        logp = (logits - lse[soa])[chosen_flat]
        logps[start:start + len(idx)] = logp.double().cpu().numpy()
        vals[start:start + len(idx)] = v.double().cpu().numpy()
    return logps, vals


def check_parity(model, corpus, device, args):
    """Verify Torch forward matches the Rust collector's recorded log-prob and value."""
    n_steps = len(corpus)
    if n_steps == 0:
        return
    idx_all = np.arange(n_steps)
    logp0, val0 = evaluate_logp_value(model, corpus, device, idx_all)
    dlogp = np.abs(logp0 - corpus.old_logp)
    dval = np.abs(val0 - corpus.old_value)
    print(
        f"parity: |dlogp| mean={dlogp.mean():.2e} max={dlogp.max():.2e}  "
        f"|dvalue| mean={dval.mean():.2e} max={dval.max():.2e}"
    )
    if not args.no_parity:
        p999 = float(np.quantile(dlogp, 0.999))
        n_over4 = int((dlogp > 4.0).sum())
        print(f"  parity tail: p99.9={p999:.2e}  rows>4.0={n_over4}/{n_steps}")
        if dlogp.mean() > 0.03 or dlogp.max() > 8.0 or dval.max() > 0.05:
            raise SystemExit(
                "PARITY FAILURE: the torch reimplementation of the network "
                "diverges from the Rust weights on this corpus. refusing to "
                "train on top of a broken port. check encode order (flags, "
                "unguarded choice/16, sentinel guards, pointer masking, layer_norm). "
                "pass --no-parity only if you know why this is expected"
            )
        if args.expected_eps > 1e-6:
            print(
                f"note: collection used eps={args.expected_eps}; recorded "
                "behaviour logp includes the uniform-mixture correction"
            )


def export_checked(model, out_path):
    """Refuse non-finite weights, then export binary + PyTorch state_dict."""
    for name, p in model.named_parameters():
        if not torch.isfinite(p).all():
            raise SystemExit(f"REFUSING EXPORT: {name} has non-finite values")
    nbytes = export_weights_bin(model, out_path)
    torch.save(model.state_dict(), out_path + ".pt")
    print(f"exported {out_path} ({nbytes:,} bytes, schema v{int(SCHEMA_VERSION)}) + {out_path}.pt")


def train(args):
    device = torch.device(
        args.device or ("cuda" if torch.cuda.is_available() else "cpu")
    )
    if device.type == "cuda":
        print(f"device: {device} ({torch.cuda.get_device_name(0)})")
    else:
        print(f"device: cpu (torch.cuda.is_available()={torch.cuda.is_available()})")

    random.seed(args.seed)
    np.random.seed(args.seed)
    torch.manual_seed(args.seed)
    if device.type == "cuda":
        torch.cuda.manual_seed_all(args.seed)

    corpus = Corpus.merge_finalized(
        [load_trajectories_cached(path, args.cache_corpus) for path in args.corpus]
    )
    S = len(corpus)
    M = corpus.ptr[-1]
    print(
        f"corpus: {corpus.n_games} games, {S} steps, {M} action rows "
        f"(avg {M / max(S, 1):.1f} actions/step)"
    )
    if S == 0:
        raise SystemExit("empty corpus")

    if not args.init:
        raise SystemExit(
            "--init is required: the trainer always warm-starts from the "
            "weights the collector actually used (its PPO_SAVE_POLICY "
            "output), so the importance ratio compares the right policies"
        )
    model = PolicyNet()
    model.load_state_dict(load_weights_bin(args.init))
    model = model.to(device)
    n_params = sum(p.numel() for p in model.parameters())
    print(f"loaded {args.init} ({n_params:,} params)")

    if args.bc:
        train_bc(args, model, corpus, device)
        return

    if args.az:
        if args.parity_corpus:
            parity_corpus = Corpus.merge_finalized(
                [load_trajectories_cached(path, False) for path in args.parity_corpus]
            )
        else:
            parity_corpus = load_trajectories_cached(args.corpus[0], args.cache_corpus)
        check_parity(model, parity_corpus, device, args)
        train_az(args, model, corpus, device)
        return

    # ── Parity gate ─────────────────────────────────────────────────────
    check_parity(model, corpus, device, args)

    # ── Optional Asymmetric Perfect-Information Critic V(s, oracle) ────
    asym = None
    asym_vals = None
    if args.asym_critic:
        asym = AsymCritic().to(device)
        if args.asym_critic_ckpt and os.path.isfile(args.asym_critic_ckpt):
            try:
                asym.load_state_dict(
                    torch.load(args.asym_critic_ckpt, map_location=device, weights_only=True)
                )
                asym.eval()
                asym_vals = np.zeros(S, dtype=np.float32)
                with torch.no_grad():
                    for st in range(0, S, 4096):
                        en = min(st + 4096, S)
                        fb = torch.cat(
                            [torch.from_numpy(corpus.states[st:en]), torch.from_numpy(corpus.oracle[st:en])],
                            dim=1,
                        ).to(device)
                        asym_vals[st:en] = asym(fb).cpu().numpy()
                print(
                    f"asym-critic: loaded {args.asym_critic_ckpt} "
                    f"(V mean={float(asym_vals.mean()):.3f} std={float(asym_vals.std()):.3f})"
                )
            except Exception as exc:
                print(f"asym-critic: starting fresh ({exc})")
                asym_vals = None
        else:
            print("asym-critic: initialized fresh (cycle 1 bootstraps from old_value)")

    # ── GAE + advantage normalisation (once, over the whole batch) ──────
    adv, ret = compute_gae(corpus, args.gamma, args.lam, values=asym_vals)
    # Clamp value targets to [-1, 1] because model.value() is tanh-bounded;
    # with terminal ±1 plus dense shaping, unclamped returns reach ±1.25..1.75
    # and saturate tanh.
    ret = np.clip(ret, -1.0, 1.0)
    a_mean, a_std = float(adv.mean()), float(adv.std()) + 1e-8
    adv_n = (adv - a_mean) / a_std
    print(
        f"GAE: adv mean={a_mean:.3f} std={a_std:.3f}  "
        f"ret mean={float(ret.mean()):.3f} std={float(ret.std()):.3f}  "
        f"terminal steps={int(corpus.done.sum())} "
        f"(games={corpus.n_games}, runs<=2/games)"
    )

    states_t = torch.from_numpy(corpus.states)
    # Oracle block (Suphx guiding). keep=0 trains obs-only; keep=1 trains
    # fully privileged; in between, per-step Bernoulli dropout ANNEALS the
    # privilege - Suphx's oracle-guiding schedule, in its simplest form.
    oracle_t = torch.from_numpy(corpus.oracle)
    old_logp_t = torch.from_numpy(corpus.old_logp)
    old_value_t = torch.from_numpy(corpus.old_value)
    adv_t = torch.from_numpy(adv_n)
    ret_t = torch.from_numpy(ret)
    counts_t = torch.from_numpy(
        (corpus.ptr[1:] - corpus.ptr[:-1]).astype(np.float32)
    )
    if args.oracle_keep > 0.0:
        print(
            f"oracle: keep={args.oracle_keep:.3f} "
            "(Suphx annealed guiding; exported schema stays obs-only)"
        )

    # Opponent-next-action aux head (--opp-aux). Targets come from the corpus
    # itself; the head's params join the optimizer and the grad-clip group but
    # never the export.
    opp_head = None
    opp_targets = None
    if args.opp_aux:
        opp_head = OppActionHead().to(device)
        # v5 corpora carry the backfilled opponent-next-action type per step
        # (the collector resolves it from the opponent's actual next real
        # decision); v4 corpora degrade to all -1 -> zero targets -> the aux
        # term is a no-op but the run still works.
        opp_targets = corpus.opp_next
        covered = float((opp_targets >= 0).mean())
        if covered == 0.0:
            print(
                "opp-aux: WARNING no targets (v4 corpus?) - collecting aux "
                "loss is off; recollect with the v5 collector for signal"
            )
        print(
            f"opp-aux: targets for {covered:.1%} of steps "
            f"(weight={args.opp_aux_weight})"
        )

    # R-NaD anchor policy (--rnad-ref, --rnad-eta): keeps KL(pi || pi_ref) small
    # to prevent cyclical drift and drive exploitability descent.
    ref_model = None
    if args.rnad_ref and args.rnad_eta > 0.0 and os.path.isfile(args.rnad_ref):
        ref_model = PolicyNet()
        ref_model.load_state_dict(load_weights_bin(args.rnad_ref))
        ref_model = ref_model.to(device).eval()
        for p in ref_model.parameters():
            p.requires_grad_(False)
        print(f"rnad: anchor={args.rnad_ref} eta={args.rnad_eta}")

    params = (
        list(model.parameters())
        + (list(opp_head.parameters()) if opp_head is not None else [])
        + (list(asym.parameters()) if asym is not None else [])
    )
    opt = torch.optim.Adam(params, lr=args.lr)
    gen = torch.Generator().manual_seed(args.seed + 1)

    model.train()
    if asym is not None:
        asym.train()
    t0 = time.time()
    stats = {
        "pg": 0.0, "v": 0.0, "ent": 0.0, "kl": 0.0, "clip": 0.0, "gn": 0.0, "n": 0,
        "aux": 0.0, "aux_acc": 0.0, "aux_n": 0, "asym_v": 0.0, "rnad_kl": 0.0,
    }
    metrics = None
    if args.metrics_out:
        parent = os.path.dirname(os.path.abspath(args.metrics_out))
        os.makedirs(parent, exist_ok=True)
        metrics = open(args.metrics_out, "w", encoding="utf-8")
        metrics.write(
            "epoch,pg_loss,v_loss,entropy,approx_kl,clipfrac,grad_norm,"
            "aux_loss,aux_acc\n"
        )
    epochs_run = 0
    stop = False
    for epoch in range(args.epochs):
        epochs_run = epoch + 1
        prev = dict(stats)
        perm = torch.randperm(S, generator=gen).numpy()
        for mb_start in range(0, S, args.minibatch):
            idx = perm[mb_start:mb_start + args.minibatch]
            if len(idx) == 0:
                continue
            _, soa_np, fields_np, allowed_np = gather_actions(corpus, idx)
            idx_t = torch.from_numpy(idx)
            soa = torch.from_numpy(soa_np).to(device)
            fields = fields_np.to(device)
            allowed = allowed_np.to(device)

            # Trunk input: engine state ++ annealed oracle block. The mask is
            # drawn per step from the SAME seeded generator as the epoch
            # permutation, so a run reproduces.
            if args.oracle_keep > 0.0:
                mask = (torch.rand(len(idx), generator=gen) < args.oracle_keep)
                oracle_b = oracle_t[idx_t] * mask.float().unsqueeze(1)
            else:
                oracle_b = torch.zeros(len(idx), ORACLE_DIM)
            states_b = torch.cat([states_t[idx_t], oracle_b], dim=1).to(device)

            h = model.trunk(states_b)
            logits = model.logits_flat(h, soa, fields, allowed)
            lse = segment_logsumexp(logits, soa, len(idx))
            counts = corpus.ptr[idx + 1] - corpus.ptr[idx]
            starts = np.zeros(len(idx), dtype=np.int64)
            np.cumsum(counts[:-1], out=starts[1:])
            chosen_flat = torch.from_numpy(starts + corpus.chosen[idx]).to(device)
            arange_b = torch.arange(len(idx), device=device)
            new_logp = (logits - lse[soa])[chosen_flat]

            # Per-step entropy: -sum_a p_a log p_a over the step's ADMISSIBLE
            # actions. Masked logits are -inf, so p*log p is 0*(-inf) = nan;
            # the where() keeps the term exact instead of poisoning the batch.
            logp_flat = logits - lse[soa]
            p_flat = logp_flat.exp()
            ent_flat = torch.where(
                allowed, -p_flat * logp_flat, torch.zeros_like(p_flat)
            )
            entropy = torch.zeros(len(idx), device=device)
            entropy = entropy.index_add(0, soa, ent_flat)
            n_allowed = torch.zeros(len(idx), device=device)
            n_allowed = n_allowed.index_add(0, soa, allowed.float())

            olp = old_logp_t[idx_t].to(device)
            adv_b = adv_t[idx_t].to(device)
            ret_b = ret_t[idx_t].to(device)
            ov = old_value_t[idx_t].to(device)
            v = model.value(h)

            ratio = (new_logp - olp).exp()
            surr1 = ratio * adv_b
            surr2 = ratio.clamp(1.0 - args.clip, 1.0 + args.clip) * adv_b
            pg_loss = -torch.min(surr1, surr2).mean()

            v_clipped = ov + (v - ov).clamp(-args.clip, args.clip)
            v_loss = 0.5 * torch.max((v - ret_b) ** 2, (v_clipped - ret_b) ** 2).mean()

            ent = entropy.mean()
            loss = pg_loss + args.vf_coef * v_loss - args.ent_coef * ent

            # Zero-avoiding KL-to-uniform regularizer (Jaxcalibur):
            # KL(policy || uniform) = log|A_i| - H_i. A small positive weight
            # keeps probability mass alive on every legal action - the anti-
            # "deterministic-collapse" term - WITHOUT paying for it in the
            # entropy bonus's gradient direction (this pushes toward uniform,
            # the entropy bonus merely pushes away from one-hot).
            if args.kl_uniform_weight > 0.0:
                # |A_i| is the ADMISSIBLE count: a toggle window with one
                # surviving action has no room to spread mass, so pushing it
                # toward uniform would fight the progress mask.
                loss = loss + args.kl_uniform_weight * (
                    torch.log(n_allowed) - entropy
                ).mean()

            if opp_head is not None:
                tgt_b = torch.from_numpy(opp_targets[idx]).to(device)
                mask = tgt_b >= 0
                if mask.any():
                    o_logits = opp_head(h[mask])
                    aux_loss = torch.nn.functional.cross_entropy(o_logits, tgt_b[mask])
                    loss = loss + args.opp_aux_weight * aux_loss
                    with torch.no_grad():
                        aux_acc = (
                            (o_logits.argmax(1) == tgt_b[mask]).float().mean().item()
                        )
                        stats["aux"] += aux_loss.item()
                        stats["aux_acc"] += aux_acc
                        stats["aux_n"] += 1

            if asym is not None:
                full_b = torch.cat([states_t[idx_t], oracle_t[idx_t]], dim=1).to(device)
                asym_pred = asym(full_b)
                asym_loss = 0.5 * ((asym_pred - ret_b) ** 2).mean()
                loss = loss + args.vf_coef * asym_loss
                with torch.no_grad():
                    stats["asym_v"] += float(asym_loss.item())

            if ref_model is not None:
                with torch.no_grad():
                    ref_h = ref_model.trunk(states_b)
                    ref_logits = ref_model.logits_flat(ref_h, soa, fields, allowed)
                    ref_lse = segment_logsumexp(ref_logits, soa, len(idx))
                    ref_logp = ref_logits - ref_lse[soa]
                kl_ref_flat = torch.where(
                    allowed, p_flat * (logp_flat - ref_logp), torch.zeros_like(p_flat)
                )
                kl_ref = torch.zeros(len(idx), device=device).index_add(
                    0, soa, kl_ref_flat
                ).mean()
                loss = loss + args.rnad_eta * kl_ref
                with torch.no_grad():
                    stats["rnad_kl"] += float(kl_ref.item())

            opt.zero_grad(set_to_none=True)
            loss.backward()
            gn = torch.nn.utils.clip_grad_norm_(params, args.max_grad_norm)
            opt.step()

            with torch.no_grad():
                approx_kl = (olp - new_logp).mean().item()
                stats["pg"] += pg_loss.item()
                stats["v"] += v_loss.item()
                stats["ent"] += ent.item()
                stats["kl"] += max(approx_kl, 0.0)
                stats["clip"] += ((ratio - 1.0).abs() > args.clip).float().mean().item()
                stats["gn"] += float(gn)
                stats["n"] += 1

        if metrics is not None:
            en = max(stats["n"] - prev["n"], 1)
            an = stats["aux_n"] - prev["aux_n"]
            aux_loss = (
                (stats["aux"] - prev["aux"]) / an if an > 0 else float("nan")
            )
            aux_acc = (
                (stats["aux_acc"] - prev["aux_acc"]) / an if an > 0 else float("nan")
            )
            metrics.write(
                f"{epoch},"
                f"{(stats['pg'] - prev['pg']) / en:.6f},"
                f"{(stats['v'] - prev['v']) / en:.6f},"
                f"{(stats['ent'] - prev['ent']) / en:.6f},"
                f"{(stats['kl'] - prev['kl']) / en:.6f},"
                f"{(stats['clip'] - prev['clip']) / en:.6f},"
                f"{(stats['gn'] - prev['gn']) / en:.6f},"
                f"{aux_loss:.6f},{aux_acc:.6f}\n"
            )
            metrics.flush()

        # THIS epoch's mean KL, not the running mean since the run started:
        # `stats["kl"]` accumulates over every epoch, so the old
        # `stats["kl"] / stats["n"]` diluted a late divergence with the earlier
        # epochs' history (and labelled the result "approx_kl" for the epoch).
        epoch_kl = (stats["kl"] - prev["kl"]) / max(stats["n"] - prev["n"], 1)
        if args.target_kl > 0 and epoch_kl > 1.5 * args.target_kl:
            print(
                f"early stop after epoch {epoch}: approx_kl {epoch_kl:.4f} "
                f"> 1.5*{args.target_kl}"
            )
            stop = True
        if stop:
            break

    if metrics is not None:
        metrics.close()

    n = max(stats["n"], 1)
    dt = time.time() - t0
    aux_note = ""
    if stats["aux_n"] > 0:
        aux_note = (
            f"\n  opp_aux_loss={stats['aux']/stats['aux_n']:.4f}  "
            f"opp_aux_acc={stats['aux_acc']/stats['aux_n']:.3f} "
            f"(chance={1.0/ACTION_TYPE_COUNT:.3f})"
        )
    if asym is not None:
        aux_note += f"  asym_v_loss={stats['asym_v']/n:.4f}"
    if ref_model is not None:
        aux_note += f"  rnad_kl={stats['rnad_kl']/n:.4f}"
    print(
        f"trained: {stats['n']} minibatches in {dt:.1f}s "
        f"({S * epochs_run / dt:,.0f} steps/s)\n"
        f"  pg_loss={stats['pg']/n:.4f}  v_loss={stats['v']/n:.4f}  "
        f"entropy={stats['ent']/n:.4f}  approx_kl={stats['kl']/n:.4f}  "
        f"clipfrac={stats['clip']/n:.4f}  grad_norm={stats['gn']/n:.3f}"
        f"{aux_note}"
    )
    # Peak VRAM, permanent diagnostics (2026-11-02): batch-size scaling was
    # argued about without a meter. torch numbers are allocated-by-torch;
    # nvidia-smi shows context+fragmentation on top (~500 MB floor on this
    # 4 GB card).
    if torch.cuda.is_available():
        peak = torch.cuda.max_memory_allocated() / 2**20
        reserved = torch.cuda.memory_reserved() / 2**20
        print(f"  vram: peak_alloc={peak:.0f}MiB  reserved={reserved:.0f}MiB")

    if opp_head is not None:
        for name, p in opp_head.named_parameters():
            if not torch.isfinite(p).all():
                raise SystemExit(f"REFUSING EXPORT: opp head {name} has non-finite values")
    if asym is not None:
        for name, p in asym.named_parameters():
            if not torch.isfinite(p).all():
                raise SystemExit(f"REFUSING EXPORT: asym critic {name} has non-finite values")
        if args.asym_critic_ckpt:
            torch.save(asym.state_dict(), args.asym_critic_ckpt)
    export_checked(model, args.out)


def train_az(args, model, corpus, device):
    """Gumbel-AlphaZero search distillation with value outcome + root-Q blending."""
    S = len(corpus)
    z = compute_mc_returns(corpus, 1.0)
    v_target = np.where(
        corpus.has_search_pi,
        (1.0 - args.az_val_blend) * z + args.az_val_blend * corpus.search_value,
        z,
    ).astype(np.float32)
    v_target = np.clip(v_target, -1.0, 1.0)
    n_search = int(corpus.has_search_pi.sum())
    steps_cap = args.max_steps_per_epoch if args.max_steps_per_epoch > 0 else S
    print(
        f"AZ distill: steps={S} (search_pi={n_search}/{S}, {100.0 * n_search / max(S, 1):.1f}%), "
        f"blend={args.az_val_blend:.2f}, epochs={args.epochs}, lr={args.lr}, "
        f"wd={args.weight_decay}, max_steps/ep={steps_cap}"
    )

    # Optional outcome-based policy gradient. The privileged critic sees the
    # opponent hand recorded in the corpus but is never exported; it only
    # supplies a lower-variance GAE baseline for the PPO surrogate.
    asym = None
    adv_t = None
    ret_t = None
    old_logp_t = None
    if args.az_pg_coef > 0.0:
        old_logp_t = torch.from_numpy(corpus.old_logp)
        asym_vals = None
        if args.asym_critic:
            asym = AsymCritic().to(device)
            if args.asym_critic_ckpt and os.path.isfile(args.asym_critic_ckpt):
                try:
                    asym.load_state_dict(
                        torch.load(args.asym_critic_ckpt, map_location=device, weights_only=True)
                    )
                    asym.eval()
                    asym_vals = np.zeros(S, dtype=np.float32)
                    with torch.no_grad():
                        for st in range(0, S, 4096):
                            en = min(st + 4096, S)
                            full = torch.cat(
                                [torch.from_numpy(corpus.states[st:en]),
                                 torch.from_numpy(corpus.oracle[st:en])], dim=1
                            ).to(device)
                            asym_vals[st:en] = asym(full).cpu().numpy()
                    print(f"az-asym: loaded {args.asym_critic_ckpt}")
                except Exception as exc:
                    print(f"az-asym: starting fresh ({exc})")
                    asym_vals = None
            asym.train()
        adv, ret = compute_gae(corpus, args.gamma, args.lam, values=asym_vals)
        ret = np.clip(ret, -1.0, 1.0)
        adv = (adv - float(adv.mean())) / (float(adv.std()) + 1e-8)
        adv_t = torch.from_numpy(adv.astype(np.float32))
        ret_t = torch.from_numpy(ret.astype(np.float32))
        print(
            f"az-pg: coef={args.az_pg_coef:.3f} asym={args.asym_critic} "
            f"adv_std={float(adv.std()):.3f} ret_mean={float(ret.mean()):.3f}"
        )

    # BSSD: pooled advantage model that shrinks noisy search labels. The model
    # is training-only and never exported; the checkpoint format is untouched.
    bssd = None
    bssd_sigma = 1.0
    if args.az_bssd:
        probe = torch.zeros(1, 10, dtype=torch.long, device=device)
        bssd_dim = int(model.encode_actions(probe).shape[1])
        bssd = BssdAdvantage(bssd_dim).to(device)
        if args.bssd_ckpt and os.path.isfile(args.bssd_ckpt):
            try:
                bssd.load_state_dict(
                    torch.load(args.bssd_ckpt, map_location=device, weights_only=True)
                )
                print(f"az-bssd: loaded {args.bssd_ckpt}")
            except Exception as exc:
                print(f"az-bssd: starting fresh ({exc})")
        print(
            f"az-bssd: eta={args.bssd_eta:.3f} noise_scale={args.bssd_noise_scale:.3f} "
            f"ema={args.bssd_ema:.3f} mix={args.bssd_mix:.3f} action_dim={bssd_dim}"
        )

    # Opponent-next-action auxiliary head (same training-only pattern as the
    # legacy PPO path). Dense self-supervision from the corpus, never exported.
    opp_head = None
    if args.az_opp_aux_coef > 0.0:
        opp_head = OppActionHead().to(device)
        covered = float((corpus.opp_next >= 0).mean())
        print(
            f"az-opp-aux: coef={args.az_opp_aux_coef:.3f} "
            f"targets for {covered:.1%} of steps"
        )

    states_t = torch.from_numpy(corpus.states)
    target_v_t = torch.from_numpy(v_target)
    params = (
        list(model.parameters())
        + (list(asym.parameters()) if asym is not None else [])
        + (list(bssd.parameters()) if bssd is not None else [])
        + (list(opp_head.parameters()) if opp_head is not None else [])
    )
    opt = torch.optim.AdamW(params, lr=args.lr, weight_decay=args.weight_decay)
    gen = torch.Generator().manual_seed(args.seed + 1)

    metrics = None
    if args.metrics_out:
        parent = os.path.dirname(os.path.abspath(args.metrics_out))
        os.makedirs(parent, exist_ok=True)
        metrics = open(args.metrics_out, "w", encoding="utf-8")
        metrics.write(
            "epoch,pi_ce,v_loss,pi_ent,tgt_ent,top1_agree,v_corr,grad_norm,"
            "bssd_gamma,bssd_mse,aux,aux_acc\n"
        )

    model.train()
    stats = {
        "ce": 0.0, "v": 0.0, "ent": 0.0, "tgt_ent": 0.0, "agree": 0.0,
        "gn": 0.0, "pg": 0.0, "bssd_gamma": 0.0, "bssd_mse": 0.0,
        "aux": 0.0, "aux_acc": 0.0, "n": 0,
    }
    corr_acc = [0.0, 0.0, 0.0, 0.0, 0.0, 0]
    steps_seen = 0
    t0 = time.time()

    def _pearson(acc):
        c = max(acc[5], 1)
        mx, my = acc[0] / c, acc[1] / c
        cov = acc[4] / c - mx * my
        vx = max(acc[2] / c - mx * mx, 1e-12)
        vy = max(acc[3] / c - my * my, 1e-12)
        return cov / (vx * vy) ** 0.5

    for epoch in range(args.epochs):
        prev = dict(stats)
        ep_corr = [0.0, 0.0, 0.0, 0.0, 0.0, 0]
        perm = torch.randperm(S, generator=gen).numpy()
        if args.max_steps_per_epoch > 0 and S > args.max_steps_per_epoch:
            perm = perm[:args.max_steps_per_epoch]
        for mb_start in range(0, len(perm), args.minibatch):
            idx = perm[mb_start:mb_start + args.minibatch]
            if len(idx) == 0:
                continue
            rows, soa_np, fields_np, allowed_np = gather_actions(corpus, idx)
            idx_t = torch.from_numpy(idx)
            soa = torch.from_numpy(soa_np).to(device)
            fields = fields_np.to(device)
            allowed = allowed_np.to(device)
            target_pi = torch.from_numpy(corpus.flat_search_pi[rows]).to(device)
            states_b = torch.cat(
                [states_t[idx_t], torch.zeros(len(idx), ORACLE_DIM)], dim=1
            ).to(device)

            h = model.trunk(states_b)
            logits = model.logits_flat(h, soa, fields, allowed)
            lse = segment_logsumexp(logits, soa, len(idx))
            logp_flat = logits - lse[soa]
            safe_logp = torch.where(allowed, logp_flat, torch.zeros_like(logp_flat))

            # BSSD target denoising. `y` is the centred search-vs-policy log
            # advantage; the pooled model `m` learns to predict it. Search
            # confidence (1-max pi_search) proxies per-node noise and sets the
            # shrinkage weight gamma.
            bssd_gamma_val = 0.0
            bssd_mse_val = 0.0
            bssd_mse = None
            if bssd is not None:
                eps = 1e-8
                zeros_like_y = torch.zeros_like(logp_flat)
                y = torch.log(target_pi.clamp_min(eps)) - logp_flat.detach()
                y = torch.where(allowed, y, zeros_like_y)
                # FIX: count per STEP (size B), not per flat action (size M).
                # The old `allowed.float().index_add(0, soa, ones)` produced a
                # size-M tensor whose first B entries mixed action masks with
                # action counts, so the denominator was wrong too.
                cnt = torch.zeros(
                    len(idx), device=device, dtype=target_pi.dtype
                )
                cnt = cnt.index_add(0, soa, allowed.float())
                # FIX: accumulate y itself per step. The previous
                # `y.index_add(0, soa, zeros)` added zero, so mean_y[s] was
                # just flat row s divided by cnt[s] -- not a per-step mean.
                sum_y = torch.zeros(len(idx), device=device, dtype=y.dtype)
                sum_y = sum_y.index_add(0, soa, y)
                mean_y = sum_y / cnt.clamp_min(1.0)
                y_centered = torch.where(allowed, y - mean_y[soa], zeros_like_y)

                enc_bssd = model.encode_actions(fields)
                m_pred = bssd(h[soa], enc_bssd)
                m_pred = torch.where(allowed, m_pred, zeros_like_y)
                bssd_mse = (
                    ((m_pred - y_centered.detach()) ** 2) * allowed.float()
                ).sum() / cnt.sum().clamp_min(1.0)
                bssd_mse_val = float(bssd_mse.item())
                sigma = max(float(bssd_mse.detach().sqrt().item()), 1e-4)
                bssd_sigma = args.bssd_ema * bssd_sigma + (1.0 - args.bssd_ema) * sigma

                mx_tgt = torch.zeros(
                    len(idx), device=device, dtype=target_pi.dtype
                ).scatter_reduce(
                    0, soa, target_pi * allowed.float(), reduce="amax", include_self=True
                )
                noise = (1.0 - mx_tgt).clamp(0.0, 1.0)
                gamma_step = (
                    bssd_sigma / (bssd_sigma + args.bssd_noise_scale * noise + 1e-6)
                ).clamp(0.0, 1.0)
                bssd_gamma_val = float(gamma_step.mean().item())

                # The target must be a constant w.r.t. the policy trunk.
                # m_pred still learns via bssd_mse below; detaching here only
                # stops pi_ce from backpropagating through the target into h
                # and the pooled model.
                a_hat = (
                    gamma_step[soa] * y_centered
                    + (1.0 - gamma_step[soa]) * m_pred.detach()
                ).clamp(-8.0, 8.0)
                tgt_logits = logits.detach() + a_hat / max(args.bssd_eta, 1e-4)
                tgt_logits = tgt_logits.masked_fill(~allowed, -1e9)
                tgt_lse = segment_logsumexp(tgt_logits, soa, len(idx))
                tgt_bssd = (tgt_logits - tgt_lse[soa]).exp() * allowed.float()
                target_pi = (
                    (1.0 - args.bssd_mix) * target_pi + args.bssd_mix * tgt_bssd
                )

            pi_ce = -(target_pi * safe_logp).sum() / len(idx)

            p_flat = torch.where(allowed, logp_flat.exp(), torch.zeros_like(logp_flat))
            ent_flat = torch.where(allowed, -p_flat * logp_flat, torch.zeros_like(p_flat))
            entropy = torch.zeros(len(idx), device=device).index_add(0, soa, ent_flat).mean()

            v = model.value(h)
            v_tgt = target_v_t[idx_t].to(device)
            v_loss = 0.5 * ((v - v_tgt) ** 2).mean()

            loss = pi_ce + args.vf_coef * v_loss - args.ent_coef * entropy
            if bssd_mse is not None:
                loss = loss + bssd_mse

            pg_loss_val = 0.0
            if args.az_pg_coef > 0.0:
                counts = corpus.ptr[idx + 1] - corpus.ptr[idx]
                starts = np.zeros(len(idx), dtype=np.int64)
                np.cumsum(counts[:-1], out=starts[1:])
                chosen_flat = torch.from_numpy(starts + corpus.chosen[idx]).to(device)
                new_logp = logp_flat[chosen_flat]
                old_logp = old_logp_t[idx_t].to(device)
                ratio = (new_logp - old_logp).exp()
                adv_b = adv_t[idx_t].to(device)
                surr = torch.min(
                    ratio * adv_b,
                    ratio.clamp(1.0 - args.clip, 1.0 + args.clip) * adv_b,
                )
                pg_loss = -surr.mean()
                loss = loss + args.az_pg_coef * pg_loss
                pg_loss_val = float(pg_loss.item())

            if asym is not None:
                full_b = torch.cat(
                    [states_t[idx_t], torch.from_numpy(corpus.oracle[idx]).float()], dim=1
                ).to(device)
                asym_pred = asym(full_b)
                asym_loss = 0.5 * ((asym_pred - ret_t[idx_t].to(device)) ** 2).mean()
                loss = loss + args.vf_coef * asym_loss

            if opp_head is not None:
                tgt_b = torch.from_numpy(corpus.opp_next[idx]).to(device)
                mask = tgt_b >= 0
                if mask.any():
                    aux_logits = opp_head(h[mask])
                    aux_loss = torch.nn.functional.cross_entropy(
                        aux_logits, tgt_b[mask]
                    )
                    loss = loss + args.az_opp_aux_coef * aux_loss
                    with torch.no_grad():
                        aux_acc = (
                            (aux_logits.argmax(1) == tgt_b[mask]).float().mean().item()
                        )
                        stats["aux"] += float(aux_loss.item())
                        stats["aux_acc"] += aux_acc

            opt.zero_grad(set_to_none=True)
            loss.backward()
            gn = torch.nn.utils.clip_grad_norm_(params, args.max_grad_norm)
            opt.step()

            with torch.no_grad():
                tgt_log = torch.where(
                    target_pi > 1e-12,
                    target_pi.clamp(min=1e-12).log(),
                    torch.zeros_like(target_pi),
                )
                tgt_ent = float((-(target_pi * tgt_log).sum() / len(idx)).item())
                mx_pred = torch.full((len(idx),), -torch.inf, device=device)
                mx_pred = mx_pred.scatter_reduce(0, soa, logits, reduce="amax", include_self=True)
                mx_tgt = torch.zeros(len(idx), device=device)
                mx_tgt = mx_tgt.scatter_reduce(0, soa, target_pi, reduce="amax", include_self=True)
                match_flat = ((logits == mx_pred[soa]) & (target_pi == mx_tgt[soa]) & allowed).float()
                top1_agree = float(
                    torch.zeros(len(idx), device=device)
                    .index_add(0, soa, match_flat)
                    .clamp(max=1.0)
                    .mean()
                    .item()
                )
                stats["ce"] += float(pi_ce.item())
                stats["v"] += float(v_loss.item())
                stats["pg"] += pg_loss_val
                stats["bssd_gamma"] += bssd_gamma_val
                stats["bssd_mse"] += bssd_mse_val
                stats["ent"] += float(entropy.item())
                stats["tgt_ent"] += tgt_ent
                stats["agree"] += top1_agree
                stats["gn"] += float(gn)
                stats["n"] += 1
                steps_seen += len(idx)
                vx, vy = v.double(), v_tgt.double()
                vals = (
                    float(vx.sum().item()),
                    float(vy.sum().item()),
                    float((vx * vx).sum().item()),
                    float((vy * vy).sum().item()),
                    float((vx * vy).sum().item()),
                    len(idx),
                )
                for k_i in range(6):
                    corr_acc[k_i] += vals[k_i]
                    ep_corr[k_i] += vals[k_i]

        if metrics is not None:
            en = max(stats["n"] - prev["n"], 1)
            evc = _pearson(ep_corr)
            metrics.write(
                f"{epoch},{(stats['ce'] - prev['ce']) / en:.6f},"
                f"{(stats['v'] - prev['v']) / en:.6f},"
                f"{(stats['ent'] - prev['ent']) / en:.6f},"
                f"{(stats['tgt_ent'] - prev['tgt_ent']) / en:.6f},"
                f"{(stats['agree'] - prev['agree']) / en:.6f},"
                f"{evc:.6f},{(stats['gn'] - prev['gn']) / en:.6f},"
                f"{(stats['bssd_gamma'] - prev['bssd_gamma']) / en:.6f},"
                f"{(stats['bssd_mse'] - prev['bssd_mse']) / en:.6f},"
                f"{(stats['aux'] - prev['aux']) / en:.6f},"
                f"{(stats['aux_acc'] - prev['aux_acc']) / en:.6f}\n"
            )
            metrics.flush()

    if metrics is not None:
        metrics.close()

    n = max(stats["n"], 1)
    dt = time.time() - t0
    v_corr = _pearson(corr_acc)
    extra = ""
    if bssd is not None:
        extra += (
            f"  bssd_gamma={stats['bssd_gamma']/n:.3f} "
            f"bssd_mse={stats['bssd_mse']/n:.4f}"
        )
    if opp_head is not None:
        extra += f"  aux_acc={stats['aux_acc']/n:.3f} aux={stats['aux']/n:.4f}"
    print(
        f"trained az: {n} minibatches in {dt:.1f}s ({steps_seen / max(dt, 1e-4):,.0f} steps/s)\n"
        f"  pi_ce={stats['ce']/n:.4f}  pi_ent={stats['ent']/n:.4f}  tgt_ent={stats['tgt_ent']/n:.4f}  "
        f"top1_agree={stats['agree']/n:.3f}  v_loss={stats['v']/n:.4f}  v_corr={v_corr:.3f}  "
        f"pg_loss={stats['pg']/n:.4f}  grad_norm={stats['gn']/n:.3f}{extra}"
    )
    if bssd is not None and args.bssd_ckpt:
        torch.save(bssd.state_dict(), args.bssd_ckpt)
        print(f"saved bssd advantage model to {args.bssd_ckpt}")
    if asym is not None and args.asym_critic_ckpt:
        torch.save(asym.state_dict(), args.asym_critic_ckpt)
        print(f"saved az-asym critic to {args.asym_critic_ckpt}")
    if torch.cuda.is_available():
        peak = torch.cuda.max_memory_allocated() / 2**20
        reserved = torch.cuda.memory_reserved() / 2**20
        print(f"  vram: peak_alloc={peak:.0f}MiB  reserved={reserved:.0f}MiB")

    export_checked(model, args.out)


def train_bc(args, model, corpus, device):
    """Supervised behaviour-cloning warm-start from teacher demonstrations.

    Trains the policy head by cross-entropy on the teacher's chosen actions
    (under the same monotonic window mask PPO uses) and the value head by MSE
    against discounted game returns (clamped to [-1, 1]). Splits by game so
    holdout top-1 accuracy is an honest generalisation check, and exports the
    best validation checkpoint.
    """
    ret = compute_mc_returns(corpus, args.gamma)

    n_games = len(corpus.game_ranges)
    n_val_games = max(1, int(round(n_games * args.bc_val_frac))) if n_games >= 4 else 0
    val_start = n_games - n_val_games
    train_idx = np.concatenate([
        np.arange(g0, g1, dtype=np.int64)
        for g0, g1 in corpus.game_ranges[:val_start]
        if g1 > g0
    ])
    val_idx = (
        np.concatenate([
            np.arange(g0, g1, dtype=np.int64)
            for g0, g1 in corpus.game_ranges[val_start:]
            if g1 > g0
        ])
        if n_val_games > 0
        else np.zeros(0, dtype=np.int64)
    )
    print(
        f"BC warm-start: {len(train_idx)} train steps ({val_start} games), "
        f"{len(val_idx)} val steps ({n_val_games} games), epochs={args.epochs}, lr={args.lr}"
    )

    states_t = torch.from_numpy(corpus.states)
    oracle_t = torch.from_numpy(corpus.oracle)
    ret_t = torch.from_numpy(ret)
    asym = AsymCritic().to(device) if args.asym_critic_ckpt else None
    bc_params = list(model.parameters()) + (list(asym.parameters()) if asym is not None else [])
    opt = torch.optim.Adam(bc_params, lr=args.lr)
    gen = torch.Generator().manual_seed(args.seed + 1)

    def eval_split(split_idx):
        if len(split_idx) == 0:
            return 0.0, 0.0, 0.0, 0.0
        model.eval()
        tot_ce = 0.0
        tot_ok = 0
        tot_n = 0
        pass_true = 0
        pass_pred = 0
        with torch.no_grad():
            for st in range(0, len(split_idx), args.minibatch):
                idx = split_idx[st:st + args.minibatch]
                _, soa_np, fields_np, allowed_np = gather_actions(corpus, idx)
                idx_t = torch.from_numpy(idx)
                soa = torch.from_numpy(soa_np).to(device)
                fields = fields_np.to(device)
                allowed = allowed_np.to(device)
                states_b = torch.cat(
                    [states_t[idx_t], torch.zeros(len(idx), ORACLE_DIM)], dim=1
                ).to(device)
                h = model.trunk(states_b)
                logits = model.logits_flat(h, soa, fields, allowed)
                lse = segment_logsumexp(logits, soa, len(idx))
                counts = corpus.ptr[idx + 1] - corpus.ptr[idx]
                starts = np.zeros(len(idx), dtype=np.int64)
                np.cumsum(counts[:-1], out=starts[1:])
                chosen_flat = torch.from_numpy(starts + corpus.chosen[idx]).to(device)
                logp = logits - lse[soa]
                tot_ce += float((-logp[chosen_flat]).sum().item())
                # Top-1 accuracy & Pass-rate diagnostic (atype 0 = Pass).
                lg_cpu = logits.cpu().numpy()
                at_cpu = fields_np[:, 0].numpy()
                for k in range(len(idx)):
                    a0, a1 = int(starts[k]), int(starts[k] + counts[k])
                    pred = int(np.argmax(lg_cpu[a0:a1]))
                    true = int(corpus.chosen[idx[k]])
                    if pred == true:
                        tot_ok += 1
                    if at_cpu[a0 + true] == 0:
                        pass_true += 1
                    if at_cpu[a0 + pred] == 0:
                        pass_pred += 1
                tot_n += len(idx)
        return (
            tot_ce / max(tot_n, 1),
            tot_ok / max(tot_n, 1),
            pass_pred / max(tot_n, 1),
            pass_true / max(tot_n, 1),
        )

    best_val_acc = -1.0
    best_sd = None
    best_asym_sd = None
    t0 = time.time()
    for epoch in range(args.epochs):
        model.train()
        if asym is not None:
            asym.train()
        perm = train_idx[torch.randperm(len(train_idx), generator=gen).numpy()]
        tr_ce = 0.0
        tr_v = 0.0
        tr_ent = 0.0
        nb = 0
        for st in range(0, len(perm), args.minibatch):
            idx = perm[st:st + args.minibatch]
            if len(idx) == 0:
                continue
            _, soa_np, fields_np, allowed_np = gather_actions(corpus, idx)
            idx_t = torch.from_numpy(idx)
            soa = torch.from_numpy(soa_np).to(device)
            fields = fields_np.to(device)
            allowed = allowed_np.to(device)
            states_b = torch.cat(
                [states_t[idx_t], torch.zeros(len(idx), ORACLE_DIM)], dim=1
            ).to(device)
            h = model.trunk(states_b)
            logits = model.logits_flat(h, soa, fields, allowed)
            lse = segment_logsumexp(logits, soa, len(idx))
            counts = corpus.ptr[idx + 1] - corpus.ptr[idx]
            starts = np.zeros(len(idx), dtype=np.int64)
            np.cumsum(counts[:-1], out=starts[1:])
            chosen_flat = torch.from_numpy(starts + corpus.chosen[idx]).to(device)
            logp_flat = logits - lse[soa]
            ce = -logp_flat[chosen_flat].mean()
            p_flat = logp_flat.exp()
            ent_flat = torch.where(
                allowed, -p_flat * logp_flat, torch.zeros_like(p_flat)
            )
            entropy = torch.zeros(len(idx), device=device).index_add(0, soa, ent_flat).mean()
            v = model.value(h)
            target_v = ret_t[idx_t].to(device)
            v_loss = 0.5 * ((v - target_v) ** 2).mean()
            # Mild entropy regularisation keeps the BC warm-start stochastic
            # enough for PPO to explore immediately instead of collapsing to 1-hot.
            loss = ce + args.vf_coef * v_loss - args.ent_coef * entropy
            if asym is not None:
                full_b = torch.cat([states_t[idx_t], oracle_t[idx_t]], dim=1).to(device)
                asym_v = asym(full_b)
                loss = loss + args.vf_coef * 0.5 * ((asym_v - target_v) ** 2).mean()
            opt.zero_grad(set_to_none=True)
            loss.backward()
            torch.nn.utils.clip_grad_norm_(bc_params, args.max_grad_norm)
            opt.step()
            tr_ce += float(ce.item())
            tr_v += float(v_loss.item())
            tr_ent += float(entropy.item())
            nb += 1

        val_ce, val_acc, p_pred, p_true = eval_split(val_idx)
        print(
            f"  bc epoch {epoch + 1:2d}/{args.epochs}: "
            f"train_ce={tr_ce / max(nb, 1):.4f} v_loss={tr_v / max(nb, 1):.4f} "
            f"ent={tr_ent / max(nb, 1):.3f} | val_ce={val_ce:.4f} val_acc={val_acc:.3f} "
            f"(pass pred={p_pred:.1%} true={p_true:.1%})"
        )
        if val_acc > best_val_acc:
            best_val_acc = val_acc
            best_sd = {k: v.detach().cpu().clone() for k, v in model.state_dict().items()}
            if asym is not None:
                best_asym_sd = {k: v.detach().cpu().clone() for k, v in asym.state_dict().items()}

    if best_sd is not None:
        model.load_state_dict({k: v.to(device) for k, v in best_sd.items()})
    if asym is not None and best_asym_sd is not None:
        asym.load_state_dict({k: v.to(device) for k, v in best_asym_sd.items()})
        torch.save(asym.state_dict(), args.asym_critic_ckpt)
        print(f"saved BC asymmetric critic to {args.asym_critic_ckpt}")
    elif asym is not None and args.asym_critic_ckpt:
        torch.save(asym.state_dict(), args.asym_critic_ckpt)
        print(f"saved BC asymmetric critic to {args.asym_critic_ckpt}")
    print(f"BC done in {time.time() - t0:.1f}s (best val_acc={best_val_acc:.3f})")
    export_checked(model, args.out)


def build_argparser():
    p = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    p.add_argument("corpus", nargs="+", help="trajectory v6/v7/v8 file(s)")
    p.add_argument(
        "--init",
        help="schema-v11 weights to warm-start from (collector's PPO_SAVE_POLICY output)",
    )
    p.add_argument("--out", default="policy_next.bin", help="exported weights path")
    p.add_argument(
        "--metrics-out",
        default=None,
        help="optional CSV path for per-epoch metrics",
    )
    p.add_argument("--epochs", type=int, default=4)
    p.add_argument("--minibatch", type=int, default=2048)
    p.add_argument("--lr", type=float, default=3e-4)
    p.add_argument("--clip", type=float, default=0.2)
    p.add_argument(
        "--ent-coef", type=float, default=0.01,
        help="entropy bonus (the thing ppo_learn silently never used)",
    )
    p.add_argument("--vf-coef", type=float, default=0.5)
    p.add_argument("--gamma", type=float, default=0.99)
    p.add_argument("--lam", type=float, default=0.95)
    p.add_argument("--target-kl", type=float, default=0.05)
    p.add_argument("--max-grad-norm", type=float, default=0.5)
    p.add_argument("--seed", type=int, default=1)
    p.add_argument("--device", default=None, help="cuda|cpu (default: auto)")
    p.add_argument(
        "--expected-eps", type=float, default=0.0,
        help="eps the collector used (affects parity expectations only)",
    )
    p.add_argument("--no-parity", action="store_true", help="skip the parity abort")
    p.add_argument(
        "--opp-aux",
        action="store_true",
        help="add the opponent-next-action auxiliary head (training-only, "
        "not exported; targets come from the interleaved corpus)",
    )
    p.add_argument(
        "--opp-aux-weight",
        type=float,
        default=0.3,
        help="loss weight for the opponent-action auxiliary head",
    )
    p.add_argument(
        "--oracle-keep",
        type=float,
        default=0.0,
        help="Suphx oracle-guiding keep-probability for the per-step oracle "
        "block (0 = obs-only; annealed by the orchestrator across cycles)",
    )
    p.add_argument(
        "--kl-uniform-weight",
        type=float,
        default=0.0,
        help="weight of the zero-avoiding KL(policy||uniform) regularizer "
        "(0 disables)",
    )
    p.add_argument(
        "--bc",
        action="store_true",
        help="supervised behaviour-cloning warm-start (for PPO_BEHAVIOR=v7/v8 corpora)",
    )
    p.add_argument(
        "--bc-val-frac",
        type=float,
        default=0.1,
        help="fraction of games held out for BC validation",
    )
    p.add_argument(
        "--asym-critic",
        action="store_true",
        help="use a training-only V(s, oracle) critic for GAE advantages",
    )
    p.add_argument(
        "--az-pg-coef",
        type=float,
        default=0.0,
        help="weight of the outcome-based PPO surrogate in --az mode "
        "(0 = pure search distillation)",
    )
    p.add_argument(
        "--az-bssd",
        action="store_true",
        help="shrink noisy search targets toward a pooled advantage model (BSSD)",
    )
    p.add_argument("--bssd-eta", type=float, default=0.5,
                   help="temperature for the BSSD tilted policy target")
    p.add_argument("--bssd-noise-scale", type=float, default=1.0,
                   help="scale on the search-noise proxy 1-max(pi_search)")
    p.add_argument("--bssd-ema", type=float, default=0.95,
                   help="EMA for the pooled model error variance")
    p.add_argument("--bssd-mix", type=float, default=1.0,
                   help="1 = use only the BSSD target, 0 = original search target")
    p.add_argument("--bssd-ckpt", default=None,
                   help="path to save/reload the training-only BSSD advantage model")
    p.add_argument("--az-opp-aux-coef", type=float, default=0.0,
                   help="weight of the opponent-next-action auxiliary head in AZ mode")
    p.add_argument(
        "--asym-critic-ckpt",
        default=None,
        help="path to save/reload the asymmetric critic checkpoint (.pt)",
    )
    p.add_argument(
        "--rnad-ref",
        default=None,
        help="path to an anchor policy for R-NaD KL regularization",
    )
    p.add_argument(
        "--rnad-eta",
        type=float,
        default=0.0,
        help="R-NaD anchor KL regularization weight (0 disables)",
    )
    p.add_argument(
        "--az",
        action="store_true",
        help="Gumbel-AlphaZero search-distillation training mode",
    )
    p.add_argument(
        "--parity-corpus",
        nargs="+",
        default=None,
        help="optional trajectory file(s) for the --init parity gate in --az mode",
    )
    p.add_argument(
        "--az-val-blend",
        type=float,
        default=0.25,
        help="blend between Monte-Carlo game outcome z and search root value",
    )
    p.add_argument(
        "--weight-decay",
        type=float,
        default=1e-4,
        help="AdamW weight decay in --az mode",
    )
    p.add_argument(
        "--max-steps-per-epoch",
        type=int,
        default=0,
        help="optional cap on randomly sampled steps per epoch in --az mode (0 = all)",
    )
    p.add_argument(
        "--cache-corpus",
        action="store_true",
        help="cache parsed trajectory files as .cache.npz for fast replay reload",
    )
    return p


if __name__ == "__main__":
    train(build_argparser().parse_args())
