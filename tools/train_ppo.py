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

ACTION_ENC_DIM = (
    ACTION_TYPE_EMBED_DIM + CARD_EMBED_DIM + ZONE_EMBED_DIM
    + POSITION_FEATURES + 9  # ACTION_EXTRA_FEATURES
)
# What the RUST net sees (and what the export contains) - no oracle block.
STATE_DIM = (
    10 * CARD_EMBED_DIM
    + 6 * (CARD_EMBED_DIM + POSITION_FEATURES + STAGE_ABILITY_FEATURES)
    + GLOBAL_FEATURES
    + DAMAGE_FEATURES
    + HISTORY_FEATURES
    + BELIEF_FEATURES
)  # 2398
# What the TRAINER'S trunk sees: engine state + the oracle block appended.
TRUNK_INPUT_DIM = STATE_DIM + ORACLE_DIM
SCHEMA_VERSION = 9.0

TRAJECTORY_MAGIC = 0x5242504B
TRAJECTORY_VERSION = 6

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
        # v5: opponent-next-action type per step (255 = none). Present only in
        # v5 corpora; a v4 file (or a v4+v5 mix) degrades to all -1 and the
        # aux head silently trains on zero targets.
        self.opp_next = []        # list of int (255 = none) -> [S]
        self.opp_next_ok = True
        # v7: per-step admissibility mask (bit i = action i was sampled under
        # the behaviour distribution). u64::MAX = unmasked, which is every step
        # except toggle windows. See load_trajectories.
        self.masks = []
        self.mask_ok = True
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
            # Pre-v7 corpus: nothing was masked, so every action was admissible.
            self.masks = np.full(len(self.chosen), np.uint64(2**64 - 1), np.uint64)
        self.ptr = np.zeros(len(self.fields) + 1, dtype=np.int64)
        self.ptr[1:] = np.cumsum([len(f) for f in self.fields])
        self.flat_fields = (
            np.concatenate(self.fields) if self.fields
            else np.zeros((0, 10), dtype=np.int64)
        )
        self.fields = None
        # Per-step slice views for fast minibatch gathering.
        self.step_slices = [
            self.flat_fields[self.ptr[i]:self.ptr[i + 1]]
            for i in range(len(self.ptr) - 1)
        ]
        self.finalized = True

    def __len__(self):
        return len(self.chosen)

    def merge(self, other):
        """Concatenate another corpus, keeping game boundaries intact."""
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
        self.game_ranges.extend(
            (g0 + offset, g1 + offset) for g0, g1 in other.game_ranges
        )
        self.n_games += other.n_games


def load_trajectories(path):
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
    has_opp_next = version >= 5  # one extra u8 per step (255 = none)
    # v7: one u64 per step - the admissibility mask the behaviour policy was
    # sampled under. A toggle window (mulligan / live-set) restricts the action
    # set to progress-making toggles plus the confirm, and the mask depends on
    # the OLD weights' scores over positions this trainer never sees, so it
    # cannot be recomputed. Without it every masked step disagrees with its own
    # recording (measured: 1453 of 6437 steps recorded logp exactly 0.0 against
    # a recomputed -37.3) and the parity gate rejects the corpus forever.
    has_mask = version >= 7
    # v6: per-step oracle block (ORACLE_DIM f32s) + the widened 20-byte header.
    if version >= 6:
        oracle_dim = struct.unpack_from("<I", buf, 16)[0]
        pos = 20
    else:
        raise SystemExit(
            f"{path}: trajectory v5 cannot be trained on with the schema-v8 "
            "net (state_dim mismatch); recollect"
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
            break  # corrupt/corrupt-truncation guard only
        # n_steps == 0 is a legal game: every seat-1 decision was
        # single-action (forced), so nothing was recorded. Breaking here
        # silently dropped every game after the first empty one - 60 games
        # collected, 22 loaded.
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
                # v5: opponent-next-action type for the aux head; 255 = none.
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
            corpus.chosen.append(chosen)
            corpus.old_logp.append(old_logp)
            corpus.old_value.append(old_value)
            corpus.reward.append(reward)
            corpus.done.append(bool(done))
            corpus.seat.append(seat)
        corpus.game_ranges.append((g_start, len(corpus.chosen)))
        corpus.n_games += 1
    # finalize() is deliberately NOT called here: merge() expects the raw
    # list form, and train() finalizes once after all files are merged.
    return corpus


# ── GAE per seat-run inside game boundaries ─────────────────────────────────

def compute_gae(corpus, gamma, lam):
    """GAE-lambda over each seat's own decision sequence within a game.

    Both seats' steps are interleaved in the stream; walking i+1 would mix
    the opponent's states into the bootstrap. Group by seat per game instead.
    Value bootstrap uses the behaviour policy's stored `old_value` (standard
    CleanRL uses rollout values); `done` bootstraps to 0 (true terminal).
    """
    S = len(corpus)
    adv = np.zeros(S, dtype=np.float32)
    ret = np.zeros(S, dtype=np.float32)
    V = corpus.old_value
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
            setattr(self, name, nn.Parameter(torch.zeros(shape), requires_grad=True))

    def trunk(self, states_full):
        """states_full: [B, TRUNK_INPUT_DIM] = engine state ++ masked oracle."""
        h1 = F.relu(F.linear(states_full, self.w1_state, self.b1))
        return h1 + F.relu(F.linear(h1, self.w2_state, self.b2))

    def value(self, h):
        # w_value/b_value are 1-D vectors in the Rust layout; plain matmul
        # (F.linear would demand a 2-D weight and the old squeeze(1) crashed
        # on the 1-D result).
        return torch.tanh(h @ self.w_value + self.b_value)

    def encode_actions(self, fields):
        """Exact port of ActionEncoding::encode (vectorised).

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

        a_emb = self.action_type_embed[atype.clamp(0, ACTION_TYPE_COUNT - 1)]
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
                (flags & 1).float(),
                (flags & 2).float(),
                (flags & 4).float(),
                (flags & 8).float(),
                torch.where(fcost == 255, zero_f(fcost), fcost.float() / 12.0),
            ],
            dim=1,
        )
        return torch.cat([a_emb, c_emb, z_emb, extras], dim=1)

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

    Deliberately NOT part of WEIGHT_LAYOUT: the schema-v7 export (and every
    Rust binary) is untouched; this head lives and dies with the trainer.
    """

    def __init__(self):
        super().__init__()
        self.fc = torch.nn.Linear(HIDDEN, ACTION_TYPE_COUNT)

    def forward(self, h):
        return self.fc(h)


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
    fields = torch.from_numpy(np.concatenate([corpus.step_slices[i] for i in idx]))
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

    corpus = Corpus()
    for path in args.corpus:
        corpus.merge(load_trajectories(path))
    corpus.finalize()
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

    # ── Parity gate ─────────────────────────────────────────────────────
    idx_all = np.arange(S)
    logp0, val0 = evaluate_logp_value(model, corpus, device, idx_all)
    dlogp = np.abs(logp0 - corpus.old_logp)
    dval = np.abs(val0 - corpus.old_value)
    print(
        f"parity: |dlogp| mean={dlogp.mean():.2e} max={dlogp.max():.2e}  "
        f"|dvalue| mean={dval.mean():.2e} max={dval.max():.2e}"
    )
    if not args.no_parity:
        # The MEAN is the port-fidelity signal; a real break (swapped flags,
        # wrong sentinel guard, masked-pointer mistake) shifts it by ~0.1+
        # because hundreds of steps move together. The MAX is a tail
        # statistic: it grows with corpus size and policy sharpness (sharp
        # policies take actions at very low probability, where f32 softmax
        # noise amplifies), measured 0.50 on a PROVABLY-correct port at 10k
        # steps - so max alone false-alarms and silently deadlocks a run
        # (learn fails -> no promotion -> same weights recollected -> same
        # failure, 35 cycles burned). Gate on the mean; keep a very wide max
        # as a sanity net. Since the Rust net switched to sgemm (different
        # - legitimate - f32 summation order), the noise floor moved: mean
        # 8.5e-3..1.1e-2 observed on provably-correct ports (the decisive
        # correctness evidence: |dvalue| ~1e-7 - the value head reads the
        # same trunk, so a wrong trunk would show there first), max 2.34 at
        # ~30k steps. Real port breaks measured 0.1+ on the mean - the mean
        # gate is 0.03 (3x margin over the new floor), the max net 4.0.
        #
        # 2026-11-02 recalibration: after ~50 accumulated cycles the pointer
        # logits spread until tail rows (p ~ 1e-4, a handful per 205k-row
        # corpus) crossed 4.0: max 4.31 with mean STILL 1.5e-2 and |dvalue|
        # 2.3e-7 - the exact benign signature (mean stable, value perfect).
        # The old 4.0 net then false-alarmed 6 cycles and fail-fast aborted.
        # Max net raised to 8.0; p99.9 and the >4.0 row count are now printed
        # permanently so the next recalibration has the distribution, not
        # just the extreme.
        p999 = float(np.quantile(dlogp, 0.999))
        n_over4 = int((dlogp > 4.0).sum())
        print(
            f"  parity tail: p99.9={p999:.2e}  rows>4.0={n_over4}/{S}"
        )
        if dlogp.mean() > 0.03 or dlogp.max() > 8.0 or dval.max() > 0.05:
            raise SystemExit(
                "PARITY FAILURE: the torch reimplementation of the network "
                "diverges from the Rust weights on this corpus. refusing to "
                "train on top of a broken port. check encode order (flags, "
                "unguarded choice/16, sentinel guards, pointer masking). "
                "pass --no-parity only if you know why this is expected"
            )
        if args.expected_eps > 1e-6:
            print(
                f"note: collection used eps={args.expected_eps}; recorded "
                "behaviour logp includes the uniform-mixture correction"
            )

    # ── GAE + advantage normalisation (once, over the whole batch) ──────
    adv, ret = compute_gae(corpus, args.gamma, args.lam)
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

    params = list(model.parameters()) + (
        list(opp_head.parameters()) if opp_head is not None else []
    )
    opt = torch.optim.Adam(params, lr=args.lr)
    gen = torch.Generator().manual_seed(args.seed + 1)

    model.train()
    t0 = time.time()
    stats = {
        "pg": 0.0, "v": 0.0, "ent": 0.0, "kl": 0.0, "clip": 0.0, "gn": 0.0, "n": 0,
        "aux": 0.0, "aux_acc": 0.0, "aux_n": 0,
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

        epoch_kl = stats["kl"] / max(stats["n"], 1)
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

    # NaN guard before export: a NaNed net in the league archive poisons
    # every later cycle (measured: divergence cascaded through checkpoints).
    for name, p in model.named_parameters():
        if not torch.isfinite(p).all():
            raise SystemExit(f"REFUSING EXPORT: {name} has non-finite values")
    if opp_head is not None:
        for name, p in opp_head.named_parameters():
            if not torch.isfinite(p).all():
                raise SystemExit(f"REFUSING EXPORT: opp head {name} has non-finite values")

    nbytes = export_weights_bin(model, args.out)
    torch.save(model.state_dict(), args.out + ".pt")
    print(f"exported {args.out} ({nbytes:,} bytes, schema v{int(SCHEMA_VERSION)}) + {args.out}.pt")


def train_bc(args, model, corpus, device):
    """Supervised behaviour-cloning warm-start from teacher demonstrations.

    Trains the policy head by cross-entropy on the teacher's chosen actions
    (under the same monotonic window mask PPO uses) and the value head by MSE
    against discounted game returns (clamped to [-1, 1]). Splits by game so
    holdout top-1 accuracy is an honest generalisation check, and exports the
    best validation checkpoint.
    """
    S = len(corpus)
    # Monte-Carlo discounted returns per seat within each game (lam=1, V=0).
    ret = np.zeros(S, dtype=np.float32)
    for g0, g1 in corpus.game_ranges:
        for seat in (0, 1):
            idx = [i for i in range(g0, g1) if corpus.seat[i] == seat]
            g = 0.0
            for i in reversed(idx):
                g = float(corpus.reward[i]) + (0.0 if corpus.done[i] else args.gamma * g)
                ret[i] = g
    ret = np.clip(ret, -1.0, 1.0)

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
    ret_t = torch.from_numpy(ret)
    opt = torch.optim.Adam(model.parameters(), lr=args.lr)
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
    t0 = time.time()
    for epoch in range(args.epochs):
        model.train()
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
            v_loss = 0.5 * ((v - ret_t[idx_t].to(device)) ** 2).mean()
            # Mild entropy regularisation keeps the BC warm-start stochastic
            # enough for PPO to explore immediately instead of collapsing to 1-hot.
            loss = ce + args.vf_coef * v_loss - args.ent_coef * entropy
            opt.zero_grad(set_to_none=True)
            loss.backward()
            torch.nn.utils.clip_grad_norm_(model.parameters(), args.max_grad_norm)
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

    if best_sd is not None:
        model.load_state_dict({k: v.to(device) for k, v in best_sd.items()})
    print(f"BC done in {time.time() - t0:.1f}s (best val_acc={best_val_acc:.3f})")

    for name, p in model.named_parameters():
        if not torch.isfinite(p).all():
            raise SystemExit(f"REFUSING EXPORT: {name} has non-finite values")
    nbytes = export_weights_bin(model, args.out)
    torch.save(model.state_dict(), args.out + ".pt")
    print(f"exported {args.out} ({nbytes:,} bytes, schema v{int(SCHEMA_VERSION)}) + {args.out}.pt")


def build_argparser():
    p = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter
    )
    p.add_argument("corpus", nargs="+", help="trajectory v4 file(s)")
    p.add_argument(
        "--init",
        help="schema-v7 weights to warm-start from (collector's PPO_SAVE_POLICY output)",
    )
    p.add_argument("--out", default="policy_next.bin", help="exported weights path")
    p.add_argument(
        "--metrics-out",
        default=None,
        help="optional CSV path for per-epoch pg/value/entropy/KL metrics",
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
        default=0.01,
        help="weight of the zero-avoiding KL(policy||uniform) regularizer "
        "(Jaxcalibur pattern; 0 disables)",
    )
    p.add_argument(
        "--bc",
        action="store_true",
        help="supervised behaviour-cloning warm-start (for PPO_BEHAVIOR=v7 corpora)",
    )
    p.add_argument(
        "--bc-val-frac",
        type=float,
        default=0.1,
        help="fraction of games held out for BC validation",
    )
    return p


if __name__ == "__main__":
    train(build_argparser().parse_args())
