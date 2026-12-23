use crate::core::constants::CountCast;
use std::fs::File;
use std::io::Read;

use super::encoding::*;

const CARD_EMBED_TABLE_SIZE: usize = 2400;
/// 512, not 256 (obs v2 / schema v8): the trunk now has to digest 2,386 input
/// dims incl. history/belief blocks, and the measured top-bot precedent is
/// that width only pays off WITH those features (the LOCM champion matched
/// our old 256 but had recurrence + 100x data; Jaxcalibur runs 8.5M params).
/// ~4.3M params total — still trivial for the 4 GB card (measured peak at
/// minibatch 32768 on the old width was 1.1 GiB; this roughly doubles it).
const HIDDEN: usize = 512;

/// Width of the pointer head's card key and the state query that meets it.
///
/// Deliberately small. The term exists to give the card a direct multiplicative
/// path into the score, not to carry the model: at 64 the per-action cost is 64
/// MAC against `w1_action`'s 44,288.
pub const CARD_KEY_DIM: usize = 64;

pub struct PolicyNet {
    // Card embedding table [num_cards, 128]
    pub card_embed: Vec<f32>,
    // Zone embedding table [15, 16]
    pub zone_embed: Vec<f32>,
    // Action type embedding table [25, 16]
    pub action_type_embed: Vec<f32>,
    // State trunk: W1_state [HIDDEN, state_dim], b1 [HIDDEN]
    pub w1_state: Vec<f32>,
    pub b1: Vec<f32>,
    // Residual block: W2_state [HIDDEN, HIDDEN], b2 [HIDDEN]. Empty = disabled,
    // so a v5 weights file still loads and behaves exactly as before.
    pub w2_state: Vec<f32>,
    pub b2: Vec<f32>,
    // Action projection: W1_action [HIDDEN, ACTION_ENC_DIM]
    pub w1_action: Vec<f32>,
    // Policy head: W_policy [1, HIDDEN], b_policy [1]
    pub w_policy: Vec<f32>,
    pub b_policy: f32,
    // Value head: W_value [1, HIDDEN], b_value [1]
    pub w_value: Vec<f32>,
    pub b_value: f32,
    // ── Pointer head (schema v7) ────────────────────────────────────────────
    //
    // `logit_i += q(h) · k(card_i) + u(type_i) + v(zone_i) + v(position_i)`.
    //
    // Why: the shipped head scores an action as `w_policy · relu(h + W·enc_i)`,
    // so the card enters only ADDITIVELY into a hidden layer that is then read
    // out with a weight vector shared by every action. "Play X *because* Y is on
    // my stage" therefore has to be learned as a shift of shared hidden units,
    // not as a product of the two facts. A bilinear term makes that product
    // direct: the state produces a query, each card owns a key, and the score is
    // their dot product.
    //
    // Cost is the other reason. `W·enc` is HIDDEN x ACTION_ENC_DIM = 44,288 MAC
    // *per action*; the pointer term is CARD_KEY_DIM = 64 per action, with the
    // query (HIDDEN x 64 = 16,384) paid once per decision. At ~100 legal
    // actions that is 4.4M -> 6.4k.
    //
    // `q_proj` is initialised to a small non-zero scale, so the term is a
    // negligible but live perturbation rather than a dead one; see
    // `init_random` for the measurement that killed the zero-init version.
    pub card_key: Vec<f32>,  // [CARD_EMBED_TABLE_SIZE, CARD_KEY_DIM]
    pub q_proj: Vec<f32>,    // [HIDDEN, CARD_KEY_DIM]
    pub u_type: Vec<f32>,    // [ACTION_TYPE_COUNT]
    pub v_zone: Vec<f32>,    // [NUM_ZONES]
    pub v_pos: Vec<f32>,     // [POSITION_FEATURES]
    /// Schema v10: fixed per-card attribute table [CARD_EMBED_TABLE_SIZE, CARD_ATTR_DIM],
    /// populated from `CardDatabase` via `attach_card_db` and serialized with checkpoints.
    pub card_attrs: Vec<f32>,
    /// Schema v11: signed residual output projections + 2nd residual block + LayerNorms.
    pub w2_out: Vec<f32>,
    pub b2_out: Vec<f32>,
    pub w3_state: Vec<f32>,
    pub b3: Vec<f32>,
    pub w3_out: Vec<f32>,
    pub b3_out: Vec<f32>,
    pub ln1_w: Vec<f32>,
    pub ln1_b: Vec<f32>,
    pub ln2_w: Vec<f32>,
    pub ln2_b: Vec<f32>,
    pub ln3_w: Vec<f32>,
    pub ln3_b: Vec<f32>,
}

impl PolicyNet {
    pub fn new() -> Self {
        let state_dim = EncodedState::state_dim();
        Self {
            card_embed: vec![0.0f32; CARD_EMBED_TABLE_SIZE * CARD_EMBED_DIM],
            zone_embed: vec![0.0f32; NUM_ZONES * ZONE_EMBED_DIM],
            action_type_embed: vec![0.0f32; ACTION_TYPE_COUNT * ACTION_TYPE_EMBED_DIM],
            w1_state: vec![0.0f32; HIDDEN * state_dim],
            b1: vec![0.0f32; HIDDEN],
            // Allocated at FULL size, not empty. Schema v6 writes and reads the
            // residual block unconditionally, so a net built by `new()` used to
            // save a file 65,792 f32 shorter than `load_weights` expects — every
            // checkpoint this project wrote was unloadable, and the panic only
            // surfaced at the last field because the loader had been reading the
            // following arrays at the wrong offsets. All-zero weights make the
            // block the identity, so a fresh net still behaves exactly as before;
            // `init_random` now fills it (it already checked for this length and
            // silently skipped when the vec was empty).
            w2_state: vec![0.0f32; HIDDEN * HIDDEN],
            b2: vec![0.0f32; HIDDEN],
            w1_action: vec![0.0f32; HIDDEN * ACTION_ENC_DIM],
            w_policy: vec![0.0f32; HIDDEN],
            b_policy: 0.0,
            w_value: vec![0.0f32; HIDDEN],
            b_value: 0.0,
            // Inert at init: a zero query makes the whole pointer term 0.
            card_key: vec![0.0f32; CARD_EMBED_TABLE_SIZE * CARD_KEY_DIM],
            q_proj: vec![0.0f32; HIDDEN * CARD_KEY_DIM],
            u_type: vec![0.0f32; ACTION_TYPE_COUNT],
            v_zone: vec![0.0f32; NUM_ZONES],
            v_pos: vec![0.0f32; POSITION_FEATURES],
            card_attrs: vec![0.0f32; CARD_EMBED_TABLE_SIZE * CARD_ATTR_DIM],
            w2_out: vec![0.0f32; HIDDEN * HIDDEN],
            b2_out: vec![0.0f32; HIDDEN],
            w3_state: vec![0.0f32; HIDDEN * HIDDEN],
            b3: vec![0.0f32; HIDDEN],
            w3_out: vec![0.0f32; HIDDEN * HIDDEN],
            b3_out: vec![0.0f32; HIDDEN],
            ln1_w: vec![1.0f32; HIDDEN],
            ln1_b: vec![0.0f32; HIDDEN],
            ln2_w: vec![1.0f32; HIDDEN],
            ln2_b: vec![0.0f32; HIDDEN],
            ln3_w: vec![1.0f32; HIDDEN],
            ln3_b: vec![0.0f32; HIDDEN],
        }
    }

    /// Populate the static per-card attribute table from the active card database.
    pub fn attach_card_db(&mut self, db: &crate::card::CardDatabase) {
        self.card_attrs
            .resize(CARD_EMBED_TABLE_SIZE * CARD_ATTR_DIM, 0.0);
        for cid in 0..CARD_EMBED_TABLE_SIZE {
            let feat = card_attr_features(db, cid as i16);
            let base = cid * CARD_ATTR_DIM;
            self.card_attrs[base..base + CARD_ATTR_DIM].copy_from_slice(&feat);
        }
    }

    /// Xavier/Glorot init for the ReLU trunk.
    ///
    /// `PolicyNet::new()` zeroes everything, which makes every logit identical
    /// and the policy uniform. That is fine for a random baseline and useless
    /// as a training start: the ReLU never activates, so no gradient reaches
    /// anything above the bias. There was no initialiser in this file at all, so
    /// the whole path was unreachable - the net could `load_weights` and nothing
    /// could write them.
    pub fn init_random(&mut self, seed: u64) {
        let mut rng = seed | 1;
        let mut next = || {
            // xorshift64*; deterministic given `seed` so a run reproduces.
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            ((rng >> 11) as f32 / (1u64 << 53) as f32) * 2.0 - 1.0
        };
        let state_dim = crate::bot::encoding::EncodedState::state_dim();
        for row in self.w1_state.chunks_exact_mut(state_dim) {
            let scale = (2.0 / state_dim as f32).sqrt();
            for w in row.iter_mut() {
                *w = next() * scale;
            }
        }
        if self.w2_state.len() == HIDDEN * HIDDEN {
            for row in self.w2_state.chunks_exact_mut(HIDDEN) {
                let scale = (2.0 / HIDDEN as f32).sqrt();
                for w in row.iter_mut() { *w = next() * scale; }
            }
        }
        let res_out_scale = 0.5 * (1.0 / HIDDEN as f32).sqrt();
        for w in self.w2_out.iter_mut() {
            *w = next() * res_out_scale;
        }
        for w in self.w3_state.iter_mut() {
            *w = next() * (2.0 / HIDDEN as f32).sqrt();
        }
        for w in self.w3_out.iter_mut() {
            *w = next() * res_out_scale;
        }
        self.b2_out.fill(0.0);
        self.b3.fill(0.0);
        self.b3_out.fill(0.0);
        self.ln1_w.fill(1.0);
        self.ln1_b.fill(0.0);
        self.ln2_w.fill(1.0);
        self.ln2_b.fill(0.0);
        self.ln3_w.fill(1.0);
        self.ln3_b.fill(0.0);
        for row in self.w1_action.chunks_exact_mut(ACTION_ENC_DIM) {
            let scale = (2.0 / ACTION_ENC_DIM as f32).sqrt();
            for w in row.iter_mut() {
                *w = next() * scale;
            }
        }
        for w in self.w_policy.iter_mut() {
            *w = next() * (1.0 / HIDDEN as f32).sqrt();
        }
        for w in self.w_value.iter_mut() {
            *w = next() * (1.0 / HIDDEN as f32).sqrt();
        }
        // Embeddings feed the trunk, so they need a real scale or the ReLU sees
        // a near-zero input and only the bias path survives.
        for w in self.card_embed.iter_mut() {
            *w = next() * 0.05;
        }
        for w in self.zone_embed.iter_mut() {
            *w = next() * 0.05;
        }
        for w in self.action_type_embed.iter_mut() {
            *w = next() * 0.05;
        }
        // Pointer head. `q_proj` starts at the same Xavier scale as the other
        // matrices, NOT at zero.
        //
        // Zero was tried first, on the theory that an inert term preserves the
        // pre-existing policy exactly. It does - and it also leaves the head
        // dead: with q = 0 the first update only moves `q_proj` (by
        // `dq ⊗ h`, with `dq = Σ coef·k` and k ~ 0.05), landing it at ~8e-7
        // after a full iteration. `card_key`'s update is `d·q`, which at that
        // magnitude is ~1e-13 - below f32 precision at a key value of 0.05, so
        // the keys never move at all. Measured: 0 of 153,600 keys changed over
        // two iterations. Seeding the query puts the term at ~1e-2 from the
        // start, which is small enough to leave the policy alone and large
        // enough to learn.
        for w in self.q_proj.iter_mut() {
            *w = next() * (1.0 / HIDDEN as f32).sqrt();
        }
        for w in self.card_key.iter_mut() {
            *w = next() * 0.05;
        }
    }

    /// Serialise into the exact layout `load_weights` reads, so a trained net
    /// can be handed straight to the arena's `--neural` seat.
    pub fn save_weights(&self, path: &str) -> std::io::Result<()> {
        let mut buf: Vec<u8> = Vec::new();
        let mut push = |v: f32| buf.extend_from_slice(&v.to_le_bytes());
        push(SCHEMA_VERSION);
        for &v in &self.card_embed {
            push(v);
        }
        for &v in &self.zone_embed {
            push(v);
        }
        for &v in &self.action_type_embed {
            push(v);
        }
        for &v in &self.w1_state {
            push(v);
        }
        for &v in &self.b1 {
                push(v);
        }

        for &v in &self.w2_state {
                push(v);
        }

        for &v in &self.b2 {
                push(v);
        }
        for &v in &self.w1_action {
            push(v);
        }
        for &v in &self.w_policy {
            push(v);
        }
        push(self.b_policy);
        for &v in &self.w_value {
            push(v);
        }
        push(self.b_value);
        // Schema v7: the pointer head. Appended rather than interleaved so a v6
        // file still parses (its reader stops after b_value).
        for &v in &self.card_key {
            push(v);
        }
        for &v in &self.q_proj {
            push(v);
        }
        for &v in &self.u_type {
            push(v);
        }
        for &v in &self.v_zone {
            push(v);
        }
        for &v in &self.v_pos {
            push(v);
        }
        // Schema v11: signed residual output projections, 2nd residual block, and LayerNorm params.
        for slice in [
            &self.w2_out,
            &self.b2_out,
            &self.w3_state,
            &self.b3,
            &self.w3_out,
            &self.b3_out,
            &self.ln1_w,
            &self.ln1_b,
            &self.ln2_w,
            &self.ln2_b,
            &self.ln3_w,
            &self.ln3_b,
        ] {
            for &v in slice {
                push(v);
            }
        }
        // Schema v10: fixed per-card attribute table [CARD_EMBED_TABLE_SIZE, CARD_ATTR_DIM].
        for &v in &self.card_attrs {
            push(v);
        }
        std::fs::write(path, buf)
    }

    /// Flat snapshot of every trainable weight, for keeping the best checkpoint.
///
/// `load_weights` round-trips through the on-disk format, which works but is
/// awkward to call per-epoch. This is the same data in memory. The value
/// trainer keeps the best-by-correlation checkpoint rather than the last one,
/// because [P1] showed the best value network in a 64-round iterative loop came
/// from iteration 21, not the last.
pub fn save_to_vec(&self) -> Vec<f32> {
    let mut v = Vec::with_capacity(
        self.w1_state.len() + self.b1.len() + self.w_value.len() + 1,
    );
    v.extend_from_slice(&self.w1_state);
    v.extend_from_slice(&self.b1);
    v.extend_from_slice(&self.w_value);
    v.push(self.b_value);
    v
}

pub fn load_from_vec(&mut self, v: &[f32]) {
    let n1 = self.w1_state.len();
    let nh = self.b1.len();
    let n2 = self.w_value.len();
    if v.len() != n1 + nh + n2 + 1 {
        return;
    }
    self.w1_state.copy_from_slice(&v[..n1]);
    self.b1.copy_from_slice(&v[n1..n1 + nh]);
    self.w_value.copy_from_slice(&v[n1 + nh..n1 + nh + n2]);
    self.b_value = v[n1 + nh + n2];
}

pub fn load_weights(&mut self, path: &str) -> std::io::Result<()> {
        let mut f = File::open(path)?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        let mut pos = 0usize;
        // `Cell`, not a `&mut` capture: the read sites include a nested
        // closure (`read_vec`), and the flag only needs to be set and read.
        let short = core::cell::Cell::new(false);

        let read_f32 = |buf: &[u8], p: &mut usize| -> f32 {
            // `buf[*p..*p + 4]` panicked on a truncated file even though this
            // fn returns io::Result. Record the overrun, keep the call sites
            // unchanged, and report it before returning Ok (see the end).
            let Some(chunk) = buf.get(*p..*p + 4) else {
                short.set(true);
                return 0.0;
            };
            let bytes: [u8; 4] = chunk.try_into().unwrap();
            *p += 4;
            f32::from_le_bytes(bytes)
        };

        let version = read_f32(&buf, &mut pos);
        // Schema v8 changed the TRUNK SHAPE (HIDDEN 256->512, state_dim
        // 2248->2398), so the old "accept one version back" rule would read a
        // v7 file at the wrong strides and overrun the buffer - the graceful
        // fallback is only safe when the DIMS are unchanged, which they are
        // not this time. Fresh lineage: only the current version loads.
        if version != SCHEMA_VERSION {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "unsupported policy schema version {version} (this build \
                     loads schema {SCHEMA_VERSION} only - the obs-v2 lineage \
                     starts fresh)"
                ),
            ));
        }
        // v6 added the residual block. A v5 file has no w2_state/b2 bytes, so it
        // loads with the block absent and behaves exactly as it did before.
        let has_residual = version >= 6.0;

        // card_embed [2400, 128]
        for i in 0..CARD_EMBED_TABLE_SIZE * CARD_EMBED_DIM {
            self.card_embed[i] = read_f32(&buf, &mut pos);
        }

        // zone_embed [15, 16]
        for i in 0..NUM_ZONES * ZONE_EMBED_DIM {
            self.zone_embed[i] = read_f32(&buf, &mut pos);
        }

        // action_type_embed [25, 16]
        for i in 0..ACTION_TYPE_COUNT * ACTION_TYPE_EMBED_DIM {
            self.action_type_embed[i] = read_f32(&buf, &mut pos);
        }

        // w1_state [HIDDEN, state_dim]
        let state_dim = EncodedState::state_dim();
        for i in 0..HIDDEN * state_dim {
            self.w1_state[i] = read_f32(&buf, &mut pos);
        }

        // b1 [HIDDEN]
        for i in 0..HIDDEN {
            self.b1[i] = read_f32(&buf, &mut pos);
        }

        // v6+: w2_state [HIDDEN, HIDDEN] then b2 [HIDDEN]
        if has_residual {
            self.w2_state = vec![0.0f32; HIDDEN * HIDDEN];
            for i in 0..HIDDEN * HIDDEN {
                self.w2_state[i] = read_f32(&buf, &mut pos);
            }
            self.b2 = vec![0.0f32; HIDDEN];
            for i in 0..HIDDEN {
                self.b2[i] = read_f32(&buf, &mut pos);
            }
        } else {
            self.w2_state = vec![0.0f32; 0];
            self.b2 = vec![0.0f32; 0];
        }

        // w1_action [HIDDEN, ACTION_ENC_DIM]
        for i in 0..HIDDEN * ACTION_ENC_DIM {
            self.w1_action[i] = read_f32(&buf, &mut pos);
        }

        // w_policy [HIDDEN]
        for i in 0..HIDDEN {
            self.w_policy[i] = read_f32(&buf, &mut pos);
        }
        self.b_policy = read_f32(&buf, &mut pos);

        // w_value [HIDDEN]
        for i in 0..HIDDEN {
            self.w_value[i] = read_f32(&buf, &mut pos);
        }
        self.b_value = read_f32(&buf, &mut pos);

        // v7: the pointer head. A v6 file ends after `b_value`, so these stay
        // zero and the net behaves exactly as it did - the term is additive and
        // zero-query-inert.
        if version >= 7.0 {
            for i in 0..CARD_EMBED_TABLE_SIZE * CARD_KEY_DIM {
                self.card_key[i] = read_f32(&buf, &mut pos);
            }
            for i in 0..HIDDEN * CARD_KEY_DIM {
                self.q_proj[i] = read_f32(&buf, &mut pos);
            }
            for i in 0..ACTION_TYPE_COUNT {
                self.u_type[i] = read_f32(&buf, &mut pos);
            }
            for i in 0..NUM_ZONES {
                self.v_zone[i] = read_f32(&buf, &mut pos);
            }
            for i in 0..POSITION_FEATURES {
                self.v_pos[i] = read_f32(&buf, &mut pos);
            }
        }

        if version >= 11.0 {
            let mut read_vec = |dst: &mut Vec<f32>, len: usize| {
                dst.resize(len, 0.0);
                for x in dst.iter_mut() {
                    *x = read_f32(&buf, &mut pos);
                }
            };
            read_vec(&mut self.w2_out, HIDDEN * HIDDEN);
            read_vec(&mut self.b2_out, HIDDEN);
            read_vec(&mut self.w3_state, HIDDEN * HIDDEN);
            read_vec(&mut self.b3, HIDDEN);
            read_vec(&mut self.w3_out, HIDDEN * HIDDEN);
            read_vec(&mut self.b3_out, HIDDEN);
            read_vec(&mut self.ln1_w, HIDDEN);
            read_vec(&mut self.ln1_b, HIDDEN);
            read_vec(&mut self.ln2_w, HIDDEN);
            read_vec(&mut self.ln2_b, HIDDEN);
            read_vec(&mut self.ln3_w, HIDDEN);
            read_vec(&mut self.ln3_b, HIDDEN);
        }

        if version >= 10.0 {
            let need = CARD_EMBED_TABLE_SIZE * CARD_ATTR_DIM;
            self.card_attrs.resize(need, 0.0);
            for i in 0..need {
                self.card_attrs[i] = read_f32(&buf, &mut pos);
            }
        }

        if short.get() {
            // The net is partially loaded: the caller must treat this as
            // fatal, never use `self`.
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "policy weights truncated: {} bytes is shorter than schema {} needs",
                    buf.len(),
                    SCHEMA_VERSION
                ),
            ));
        }
        Ok(())
    }

    /// Encode state from observation into flat vector using learned embeddings.
    pub fn encode_state(&self, obs: &super::observation::PublicObservation) -> EncodedState {
        let embed_card = |cid: i16| -> Vec<f32> {
            let idx = cid.max(0).usize_count();
            let base = idx * CARD_EMBED_DIM;
            if base + CARD_EMBED_DIM <= self.card_embed.len() {
                self.card_embed[base..base + CARD_EMBED_DIM].to_vec()
            } else {
                vec![0.0f32; CARD_EMBED_DIM]
            }
        };

        let sum_embeds = |cards: &[i16]| -> Vec<f32> {
            let mut s = vec![0.0f32; CARD_EMBED_DIM];
            for &cid in cards {
                let e = embed_card(cid);
                for i in 0..CARD_EMBED_DIM {
                    s[i] += e[i];
                }
            }
            s
        };

        let stage_enc = |cards: &[i16; 3],
                         waited: &[bool; 3],
                         under: &[Vec<i16>; 3],
                         abilities: &[crate::bot::observation::AbilityFeatures; 3]|
         -> [Vec<f32>; 3] {
            let mut out = [vec![], vec![], vec![]];
            for pos in 0..3 {
                let cid = cards[pos];
                if cid < 0 {
                    out[pos] = vec![
                        0.0f32;
                        CARD_EMBED_DIM + POSITION_FEATURES + STAGE_ABILITY_FEATURES
                    ];
                    continue;
                }
                let mut v = embed_card(cid);
                v.push(if waited[pos] { 0.0 } else { 1.0 });
                v.push(under[pos].len() as f32 / 5.0);
                v.push(pos as f32 / 2.0);
                v.push(1.0);
                let a = &abilities[pos];
                v.extend([
                    a.printed as f32 / 8.0,
                    a.gained as f32 / 4.0,
                    a.activation as f32 / 4.0,
                    a.debut as f32 / 4.0,
                    a.live_start as f32 / 4.0,
                    a.live_success as f32 / 4.0,
                    a.constant as f32 / 4.0,
                    a.auto as f32 / 4.0,
                    a.invalidated as f32 / 4.0,
                    a.usable_activation as f32 / 4.0,
                    a.limited_total as f32 / 4.0,
                    a.limited_used as f32 / 4.0,
                    a.queued as f32 / 4.0,
                ]);
                out[pos] = v;
            }
            out
        };

        let my_stage_enc = stage_enc(
            &obs.me.stage,
            &obs.me.stage_waited,
            &obs.me.under_cards,
            &obs.me.stage_abilities,
        );
        let opp_stage_enc = stage_enc(
            &obs.opp.stage,
            &obs.opp.stage_waited,
            &obs.opp.under_cards,
            &obs.opp.stage_abilities,
        );

        let mut globals = vec![0.0f32; GLOBAL_FEATURES];
        let pi = phase_as_u8(&obs.current_phase) as usize;
        if pi < 13 {
            globals[pi] = 1.0;
        }
        globals[13] = obs.turn_number as f32 / 30.0;
        globals[14] = obs.me.hand_size as f32 / 10.0;
        globals[15] = obs.opp.hand_size as f32 / 10.0;
        globals[16] = obs.me.active_energy_count as f32 / 15.0;
        globals[17] = obs.opp.active_energy_count as f32 / 15.0;
        globals[18] = obs.me.main_deck_size as f32 / 60.0;
        globals[19] = obs.opp.main_deck_size as f32 / 60.0;
        globals[20] = obs.me.features.success_count as f32 / 3.0;
        globals[21] = obs.opp.features.success_count as f32 / 3.0;
        globals[22] = if obs.me.is_first_attacker { 1.0 } else { 0.0 };
        globals[23] = obs.me.energy_zone.len() as f32 / 20.0;
        globals[24] = obs.opp.energy_zone.len() as f32 / 20.0;
        globals[25] = obs.me.live_zone.len() as f32 / 3.0;
        globals[26] = obs.opp.live_zone.len() as f32 / 3.0;
        globals[27] = obs.me.features.active_blades as f32 / 12.0;
        globals[28] = obs.opp.features.active_blades as f32 / 12.0;
        globals[29] = if obs.pending_choice { 1.0 } else { 0.0 };
        globals[30] = if obs.pending_choice_for_viewer { 1.0 } else { 0.0 };
        globals[31] = obs.active_player as f32;
        globals[32] = if obs.can_current_player_act { 1.0 } else { 0.0 };
        let choice_index = match obs.pending_choice_kind.as_deref() {
            Some("SelectCard") => 33,
            Some("SelectTarget") => 34,
            Some("SelectPosition") => 35,
            Some("SelectHeartColor") => 36,
            Some("SelectHeartType") => 37,
            Some("SelectAutoAbility") => 38,
            Some("SelectLiveSuccess") => 39,
            _ => 40,
        };
        if obs.pending_choice_kind.is_some() {
            globals[choice_index] = 1.0;
        }
        globals[40] = obs.live_card_selected_count as f32 / 3.0;
        globals[41] = obs.pending_choice_option_count as f32 / 8.0;
        globals[42] = if obs.pending_choice_allow_skip { 1.0 } else { 0.0 };
        globals[43] = obs.me.features.abilities.printed as f32 / 8.0;
        globals[44] = obs.me.features.abilities.gained as f32 / 4.0;
        globals[45] = obs.me.features.abilities.activation as f32 / 4.0;
        globals[46] = obs.me.features.abilities.live_start as f32 / 4.0;
        globals[47] = obs.me.features.abilities.live_success as f32 / 4.0;
        globals[48] = obs.me.features.abilities.constant as f32 / 4.0;
        globals[49] = obs.me.features.abilities.auto as f32 / 4.0;
        globals[50] = obs.me.features.abilities.usable_activation as f32 / 4.0;
        globals[51] = obs.me.features.abilities.limited_used as f32 / 4.0;
        globals[52] = obs.me.features.abilities.invalidated as f32 / 4.0;
        globals[53] = obs.ability_queue_len as f32 / 8.0;
        globals[54] = if obs.ability_queue_waiting { 1.0 } else { 0.0 };
        globals[55] = obs.me.features.stage_cost as f32 / 30.0;
        globals[56] = obs.opp.features.stage_cost as f32 / 30.0;
        globals[57] = obs.me.features.stage_hearts as f32 / 20.0;
        globals[58] = obs.opp.features.stage_hearts as f32 / 20.0;
        globals[59] = obs.me.features.active_stage_slots as f32 / 3.0;
        globals[60] = obs.opp.features.active_stage_slots as f32 / 3.0;
        globals[61] = obs.me.live_zone.len() as f32 / 3.0;
        globals[62] = obs.opp.live_zone.len() as f32 / 3.0;
        globals[63] = obs.mulligan_selected_count as f32 / 6.0;
        globals[64] = obs
            .ability_queue_current_trigger
            .map_or(0.0, |value| value as f32 / 5.0);
        globals[65] = obs
            .ability_queue_current_ability
            .map_or(0.0, |value| value as f32 / 8.0);
        let math_base = GLOBAL_FEATURES - crate::bot::observation::MATH_FEATURES;
        for (index, value) in obs.math_features.iter().enumerate() {
            globals[math_base + index] = *value;
        }

        let mut card_slots = Vec::with_capacity(CARD_SLOT_ATTR_FEATURES);
        let push_card_attr = |buf: &mut Vec<f32>, cid: i16| {
            if cid >= 0 {
                let base = cid.usize_count() * CARD_ATTR_DIM;
                if base + CARD_ATTR_DIM <= self.card_attrs.len() {
                    buf.extend_from_slice(&self.card_attrs[base..base + CARD_ATTR_DIM]);
                    return;
                }
            }
            buf.resize(buf.len() + CARD_ATTR_DIM, 0.0);
        };
        for i in 0..HAND_ATTR_SLOTS {
            push_card_attr(&mut card_slots, obs.me.hand.get(i).copied().unwrap_or(-1));
        }
        for &cid in &obs.me.stage {
            push_card_attr(&mut card_slots, cid);
        }
        for &cid in &obs.opp.stage {
            push_card_attr(&mut card_slots, cid);
        }
        let in_live_set = matches!(
            obs.current_phase,
            crate::game_state::Phase::LiveCardSetFirstAttacker
                | crate::game_state::Phase::LiveCardSetSecondAttacker
        );
        if obs.me.live_zone.is_empty() && in_live_set && obs.selected_hand_mask != 0 {
            let mut picked = [-1i16; 3];
            let mut count = 0usize;
            for (i, &cid) in obs.me.hand.iter().enumerate() {
                if i < 16 && (obs.selected_hand_mask & (1u16 << i)) != 0 {
                    picked[count] = cid;
                    count += 1;
                    if count == 3 {
                        break;
                    }
                }
            }
            for &cid in &picked {
                push_card_attr(&mut card_slots, cid);
            }
        } else {
            for i in 0..3 {
                push_card_attr(&mut card_slots, obs.me.live_zone.get(i).copied().unwrap_or(-1));
            }
        }
        let selected_hand: Vec<f32> = (0..HAND_ATTR_SLOTS)
            .map(|i| {
                if (obs.selected_hand_mask & (1u16 << i)) != 0 {
                    1.0
                } else {
                    0.0
                }
            })
            .collect();

        EncodedState {
            my_hand: sum_embeds(&obs.me.hand),
            my_stage: my_stage_enc,
            my_energy: sum_embeds(&obs.me.energy_zone),
            my_waitroom: sum_embeds(&obs.me.waitroom),
            my_live: sum_embeds(&obs.me.live_zone),
            my_success: sum_embeds(&obs.me.success_zone),
            my_deck: sum_embeds(&obs.me.main_deck_composition),
            opp_stage: opp_stage_enc,
            opp_energy: sum_embeds(&obs.opp.energy_zone),
            opp_waitroom: sum_embeds(&obs.opp.waitroom),
            opp_live: sum_embeds(&obs.opp.live_zone),
            opp_success: sum_embeds(&obs.opp.success_zone),
            globals,
            damage: obs.damage_features.clone(),
            history: super::encoding::history_features(obs),
            belief: super::encoding::belief_features(obs),
            card_slots,
            selected_hand,
        }
    }

    /// Train-time-only oracle block (Suphx guiding): what the net would see
    /// with the opponent's hand face-up. NEVER called on the exported path —
    /// only `ppo_collect` uses it to append the oracle block to trajectories,
    /// which the trainer then consumes behind an annealed dropout mask.
    pub fn oracle_features(&self, opp_hand: &[i16]) -> Vec<f32> {
        let mut v = vec![0.0f32; ORACLE_DIM];
        let mut count = 0usize;
        for &cid in opp_hand {
            if cid < 0 {
                continue;
            }
            let base = (cid.max(0) as usize) * CARD_EMBED_DIM;
            if base + CARD_EMBED_DIM <= self.card_embed.len() {
                for (i, e) in self.card_embed[base..base + CARD_EMBED_DIM].iter().enumerate() {
                    v[i] += e;
                }
            }
            count += 1;
        }
        v[CARD_EMBED_DIM] = count as f32 / 10.0;
        v
    }

    // The row width comes from EncodedState::state_dim(), which is derived
    // from the encoder's feature counts at runtime  Enot a const, so
    // as_chunks::<N> cannot be used here.
    #[allow(clippy::chunks_exact_to_as_chunks)]
    fn forward_state(&self, state_flat: &[f32]) -> Vec<f32> {
        let state_dim = EncodedState::state_dim();
        let mut h = matvec_sgemm(&self.w1_state, HIDDEN, state_dim, state_flat, &self.b1);
        layer_norm_in_place(&mut h, &self.ln1_w, &self.ln1_b);
        for v in &mut h {
            *v = relu(*v);
        }
        for (w_in, b_in, w_out, b_out, ln_w, ln_b) in [
            (
                &self.w2_state,
                &self.b2,
                &self.w2_out,
                &self.b2_out,
                &self.ln2_w,
                &self.ln2_b,
            ),
            (
                &self.w3_state,
                &self.b3,
                &self.w3_out,
                &self.b3_out,
                &self.ln3_w,
                &self.ln3_b,
            ),
        ] {
            if w_in.len() == HIDDEN * HIDDEN && w_out.len() == HIDDEN * HIDDEN {
                let mut u = matvec_sgemm(w_in, HIDDEN, HIDDEN, &h, b_in);
                for v in &mut u {
                    *v = relu(*v);
                }
                let r = matvec_sgemm(w_out, HIDDEN, HIDDEN, &u, b_out);
                for i in 0..HIDDEN {
                    h[i] += r[i];
                }
                layer_norm_in_place(&mut h, ln_w, ln_b);
            }
        }
        h
    }

    /// The pointer head's query, `q = q_proj · h`, computed ONCE per decision.
    ///
    /// This is where the head pays for itself: the shipped path multiplies every
    /// action by a HIDDEN x ACTION_ENC_DIM matrix, while one query is amortised
    /// over the whole legal set.
    pub fn pointer_query(&self, h_state: &[f32]) -> Vec<f32> {
        let mut q = vec![0.0f32; CARD_KEY_DIM];
        for j in 0..HIDDEN.min(h_state.len()) {
            let h = h_state[j];
            if h == 0.0 {
                continue;
            }
            let row = &self.q_proj[j * CARD_KEY_DIM..(j + 1) * CARD_KEY_DIM];
            for m in 0..CARD_KEY_DIM {
                q[m] += row[m] * h;
            }
        }
        q
    }

    /// `q(h) · k(card) + u(type) + v(zone) + v(position)` for one action.
    pub fn pointer_logit(&self, q: &[f32], act: &ActionEncoding) -> f32 {
        let cid = usize::try_from(act.target_card_id.max(0)).unwrap_or(0);
        let base = cid * CARD_KEY_DIM;
        let mut s = 0.0f32;
        if base + CARD_KEY_DIM <= self.card_key.len() {
            let key = &self.card_key[base..base + CARD_KEY_DIM];
            for m in 0..CARD_KEY_DIM {
                s += q[m] * key[m];
            }
        }
        s + self
            .u_type
            .get(usize::from(act.action_type))
            .copied()
            .unwrap_or(0.0)
            + self
                .v_zone
                .get(usize::from(act.target_zone))
                .copied()
                .unwrap_or(0.0)
            + self
                .v_pos
                .get(usize::from(act.position))
                .copied()
                .unwrap_or(0.0)
    }

    fn state_value(&self, h_state: &[f32]) -> f32 {        let mut v = self.b_value;
        for (w, h_i) in self.w_value.iter().zip(&h_state[..HIDDEN]) {
            v += w * h_i;
        }
        v.tanh()
    }

    /// Compute policy logits and values for a batch of actions.
    /// Public value-only evaluation, for the search leaf.
    ///
    /// `evaluate_actions` exists but also scores actions, which the leaf does
    /// not want: the leaf asks "how good is this position", not "how good is each
    /// action". Returns the tanh-bounded value in [-1, 1].
    pub fn evaluate_state_value(&self, state: &EncodedState) -> f32 {
        let flat = state.flatten();
        let h = self.forward_state(&flat);
        self.state_value(&h)
    }

    pub fn evaluate_actions(
        &self,
        state: &EncodedState,
        actions: &[ActionEncoding],
    ) -> (Vec<f32>, f32) {
        let state_flat = state.flatten();
        let h_state = self.forward_state(&state_flat);
        let value = self.state_value(&h_state);
        let q = self.pointer_query(&h_state);

        if actions.is_empty() {
            return (Vec::new(), value);
        }

        // Batched base head: the per-action path called action_logit (a
        // HIDDEN x ACTION_ENC_DIM matvec) once per action; one sgemm over the
        // stacked encodings does all of them at matrix-multiply speed.
        // pre(n x HIDDEN) = enc(n x ACTION_ENC_DIM) * w1_action^T
        // w1_action is stored row-major as (HIDDEN x ACTION_ENC_DIM); the
        // transposed B matrix is expressed through strides.
        let n = actions.len();
        let mut batch = vec![0.0f32; n * ACTION_ENC_DIM];
        for (a, act) in actions.iter().enumerate() {
            let enc = act.encode_with_attrs(
                &self.card_embed,
                &self.zone_embed,
                &self.action_type_embed,
                &self.card_attrs,
            );
            batch[a * ACTION_ENC_DIM..(a + 1) * ACTION_ENC_DIM].copy_from_slice(&enc);
        }
        let mut pre = vec![0.0f32; n * HIDDEN];
        unsafe {
            matrixmultiply::sgemm(
                n,
                ACTION_ENC_DIM,
                HIDDEN,
                1.0,
                batch.as_ptr(),
                ACTION_ENC_DIM as isize,
                1,
                self.w1_action.as_ptr(),
                1,
                ACTION_ENC_DIM as isize,
                0.0,
                pre.as_mut_ptr(),
                HIDDEN as isize,
                1,
            );
        }

        let mut logits = Vec::with_capacity(n);
        for a in 0..n {
            let row = &pre[a * HIDDEN..(a + 1) * HIDDEN];
            let mut s = self.b_policy;
            for i in 0..HIDDEN {
                s += self.w_policy[i] * relu(h_state[i] + row[i]);
            }
            logits.push(s);
        }
        for (a, act) in actions.iter().enumerate() {
            logits[a] += self.pointer_logit(&q, act);
        }

        (logits, value)
    }

}

impl Default for PolicyNet {
    fn default() -> Self {
        Self::new()
    }
}

fn matvec_sgemm(mat: &[f32], rows: usize, cols: usize, x: &[f32], bias: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0f32; rows];
    unsafe {
        matrixmultiply::sgemm(
            rows,
            cols,
            1,
            1.0,
            mat.as_ptr(),
            cols as isize,
            1,
            x.as_ptr(),
            1,
            1,
            0.0,
            out.as_mut_ptr(),
            1,
            1,
        );
    }
    for i in 0..rows {
        out[i] += bias[i];
    }
    out
}

fn layer_norm_in_place(x: &mut [f32], w: &[f32], b: &[f32]) {
    let n = x.len() as f32;
    let mean = x.iter().copied().sum::<f32>() / n;
    let var = x
        .iter()
        .map(|&v| {
            let d = v - mean;
            d * d
        })
        .sum::<f32>()
        / n;
    let inv_std = 1.0f32 / (var + 1e-5f32).sqrt();
    for i in 0..x.len() {
        x[i] = (x[i] - mean) * inv_std * w[i] + b[i];
    }
}

fn relu(x: f32) -> f32 {
    if x > 0.0 {
        x
    } else {
        0.0
    }
}

fn phase_as_u8(p: &crate::game_state::Phase) -> u8 {
    match p {
        crate::game_state::Phase::RockPaperScissors => 0,
        crate::game_state::Phase::ChooseFirstAttacker => 1,
        crate::game_state::Phase::MulliganFirstAttacker => 2,
        crate::game_state::Phase::MulliganSecondAttacker => 3,
        crate::game_state::Phase::Active => 4,
        crate::game_state::Phase::Energy => 5,
        crate::game_state::Phase::Draw => 6,
        crate::game_state::Phase::Main => 7,
        crate::game_state::Phase::LiveCardSetFirstAttacker => 8,
        crate::game_state::Phase::LiveCardSetSecondAttacker => 9,
        crate::game_state::Phase::FirstAttackerPerformance => 10,
        crate::game_state::Phase::SecondAttackerPerformance => 11,
        crate::game_state::Phase::LiveVictoryDetermination => 12,
    }
}
