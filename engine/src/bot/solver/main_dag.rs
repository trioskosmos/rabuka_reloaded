//! Stage 3+ Exact 1-Turn Main-Phase Transposition DAG (`docs/MATH_SOLVER_DESIGN.md` §3.1).
//!
//! Improvements over initial Stage 3:
//! 1. **Exact Next-Turn Baton-Ladder Reachability**: explicitly checks whether
//!    `next_energy + max_stage_cost` unlocks higher-cost members actually in
//!    hand or in own deck (fixes the `4 -> 9 -> 15` Baton ladder automatically).
//! 2. **Variance-Free Deck Evaluation for Mill/Draw/Look**: when a simulated
//!    action removes cards from `main_deck` without triggering a refresh,
//!    `live_v` is evaluated against the root's unperturbed deck multiset so
//!    single-sample shuffled-clone noise never causes spurious `mill-3` spam
//!    or underplays `look-top-5`.
//! 3. **Unbiased Pass 2 Ordering**: ranks follow-ups by real board stats
//!    instead of artificially boosting `UseAbility` over high-blade beaters.

use std::cell::RefCell;
use std::collections::HashSet;

use crate::bot::neural::PolicyNet;
use crate::bot::observation::PublicObservation;
use crate::bot::v8_model::{self, RngGuard};
use crate::card::{CardDatabase, CardType};
use crate::game_setup::{self, Action, ActionType};
use crate::game_state::{GameState, Phase};

thread_local! {
    /// Root development value for the current 3-pass DAG, used to apply a
    /// ROOT-CENTRED continuation discount on match-point turns.
    static ROOT_DEV: RefCell<Option<f64>> = const { RefCell::new(None) };
}

use super::live_solver;
use super::variant::{self, GenGuard, GEN_V14, GEN_V15, GEN_V16};

// Cached once per process: these are env-arm toggles, read in hot state-key
// and DAG-expansion code where a per-call `std::env::var` would be measurable.
static HAND_KEY_IDENTITY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
static DAG_WIDE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
/// `V15_FAST=1` keeps all three DAG passes but narrows each one (Pass 2 5->3,
/// follow-ups 5->3, depth-3 roots 3->2, depth-3 follow-ups 4->2). Unlike
/// `V11_NO_MAIN_DAG` it preserves the shape of v15's search, so it is a usable
/// cheap surrogate for deck-search screens. Default OFF: v15 is unchanged.
static DAG_FAST: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
/// `V15_FASTER=1` additionally prunes PASS 1, which still evaluates EVERY
/// distinct root action with a full leaf call and dominates the DAG cost.
/// It keeps the 8 highest static-priority roots plus the 2 cheapest deploys,
/// 2 abilities and Pass, so curve setup is not thrown away. Default OFF.
static DAG_FASTER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
/// `V15_DOUBLE_BATON=1` enables the two-anchor next-turn reachability term.
/// Paired A/B on three decks was neutral (p = 1.00 / 0.85 / 0.25), so the
/// shipped policy stays unchanged and this remains a re-runnable arm.
static DOUBLE_BATON_REACH: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

fn hand_key_identity() -> bool {
    *HAND_KEY_IDENTITY.get_or_init(|| variant::env_flag("V16_HAND_KEY"))
}

fn dag_wide() -> bool {
    *DAG_WIDE.get_or_init(|| variant::env_flag("V16_DAG_WIDE"))
}

fn dag_fast() -> bool {
    // Shipped ON (2026-12-21): the narrowed 3-pass DAG costs 281 vs 699 ms of
    // `dag::leaf` time on the profiling build (2.5x) at statistically neutral
    // strength - 81-119 vs the 83-117 baseline, p = 0.86. It keeps the same
    // evaluators (live-start pricing intact); it only narrows the widths.
    // `V15_FULL_WIDTH=1` restores the full-width DAG.
    *DAG_FAST.get_or_init(|| !variant::env_flag("V15_FULL_WIDTH"))
}

/// `V16_DAG_DEPTH4=1`: a fourth DAG pass over the top depth-3 states, so
/// 4-action turns are planned end-to-end instead of greedily. Default OFF.
static DAG_DEPTH4: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

fn dag_depth4() -> bool {
    *DAG_DEPTH4.get_or_init(|| variant::env_flag("V16_DAG_DEPTH4"))
}

fn dag_faster() -> bool {
    *DAG_FASTER.get_or_init(|| variant::env_flag("V15_FASTER"))
}

/// `V15_MATCHPOINT=1` (measured neutral, default OFF). Hoisted to a function so
/// `run_dag_world` can preserve the arm's exact double-evaluation order while the
/// shipped path evaluates the root leaf once.
fn matchpoint_on() -> bool {
    static MATCHPOINT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *MATCHPOINT.get_or_init(|| variant::env_flag("V15_MATCHPOINT"))
}

/// Pass 1 evaluates every distinct root action with a full leaf call. Keep the
/// 8 highest static-priority roots plus the 2 cheapest deploys, 2 abilities and
/// Pass, so cheap curve setup and hand-recovery are still considered.
fn narrow_dag_roots(
    roots: &[usize],
    actions: &[Action],
    db: &CardDatabase,
    pass_idx: Option<usize>,
) -> Vec<usize> {
    if roots.len() <= 12 {
        return roots.to_vec();
    }
    let prio = |i: usize| -> i32 {
        let score = actions[i]
            .parameters
            .as_ref()
            .and_then(|p| p.card_id)
            .and_then(|cid| db.get_card(cid))
            .map(|c| i32::from(c.cost.unwrap_or(0)) + i32::from(c.blade) * 2)
            .unwrap_or(0);
        if actions[i].action_type == ActionType::UseAbility {
            score + 6
        } else {
            score
        }
    };
    let cost = |i: usize| -> i32 {
        actions[i]
            .parameters
            .as_ref()
            .and_then(|p| p.card_id)
            .and_then(|cid| db.get_card(cid))
            .and_then(|c| c.cost)
            .unwrap_or(0) as i32
    };
    let mut ranked = roots.to_vec();
    ranked.sort_unstable_by(|&a, &b| prio(b).cmp(&prio(a)));
    let mut keep: Vec<usize> = ranked.into_iter().take(8).collect();

    let mut cheap: Vec<(i32, usize)> = roots
        .iter()
        .copied()
        .filter(|&i| {
            !matches!(actions[i].action_type, ActionType::Pass | ActionType::UseAbility)
        })
        .map(|i| (cost(i), i))
        .collect();
    cheap.sort_unstable();
    keep.extend(cheap.into_iter().take(2).map(|(_, i)| i));

    let mut abilities: Vec<usize> = roots
        .iter()
        .copied()
        .filter(|&i| actions[i].action_type == ActionType::UseAbility)
        .collect();
    abilities.truncate(2);
    keep.extend(abilities);
    if let Some(p) = pass_idx {
        keep.push(p);
    }
    keep.sort_unstable();
    keep.dedup();
    keep
}

/// `(w_power, w_cost, w_color)` development-term weights of the end-of-Main
/// leaf (`V14_W_POWER` / `V14_W_COST` / `V14_W_COLOR`), read once per process.
fn leaf_weights() -> (f64, f64, f64) {
    variant::env_once!(
        (f64, f64, f64),
        {
            let read = |k: &str, d: f64| -> f64 {
                std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
            };
            (
                read("V14_W_POWER", 0.034),
                read("V14_W_COST", 0.020),
                read("V14_W_COLOR", 0.045),
            )
        }
    )
}

// Phase 2: a fitted continuation value for the end-of-Main leaf. Default OFF:
// `V15_LEARNED_VALUE` names a `value_train` weights file, and
// `V15_LEARNED_VALUE_W` scales its tanh output into the leaf's win-probability
// units. The hand-set `dev_v + hand_v` terms are replaced (not added to) when
// the term is active, so the arm is a single-variable change against v15.
static LEARNED_VALUE_NET: std::sync::OnceLock<Option<PolicyNet>> = std::sync::OnceLock::new();
static LEARNED_VALUE_W: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
/// `V15_LEARNED_BLEND=1` ADDS the fitted term to the existing `dev_v` instead
/// of replacing it. Use this when the net was trained on `outcome - leaf`
/// (a residual): replacing the leaf would then double-count nothing but would
/// throw away the hand-built term the residual was fitted on top of.
static LEARNED_BLEND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Tiny 120 -> 32 -> 16 -> 1 residual evaluator (4,417 f32 weights). Unlike
/// the 512x2940 net this topology was validated offline on the SAME compact
/// feature slice it reads here: leaf proxy r=0.398, leaf+residual r=0.496.
/// `learned_value_net` is still required as the encoder; the small net only
/// supplies the leaf value.
struct CompactNet {
    w1: [[f32; 120]; 32],
    b1: [f32; 32],
    w2: [[f32; 16]; 32],
    b2: [f32; 16],
    w3: [f32; 16],
    b3: f32,
}

static COMPACT_VALUE: std::sync::OnceLock<Option<CompactNet>> = std::sync::OnceLock::new();

fn compact_net() -> Option<&'static CompactNet> {
    COMPACT_VALUE
        .get_or_init(|| {
            let path = std::env::var("V15_COMPACT_VALUE").ok()?;
            if path.is_empty() {
                return None;
            }
            let bytes = match std::fs::read(&path) {
                Ok(bytes) => bytes,
                Err(e) => {
                    // Same reason as V15_PAIR_RESIDUAL: a typo'd path used to
                    // disable the compact value net without a word.
                    eprintln!("V15_COMPACT_VALUE={path}: cannot read ({e}); disabled");
                    return None;
                }
            };
            let vals: Vec<f32> = bytes
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            if vals.len() != 4417 {
                eprintln!(
                    "V15_COMPACT_VALUE={path}: expected 4417 f32 weights, got {}; disabled",
                    vals.len()
                );
                return None;
            }
            let mut it = vals.into_iter();
            let mut net = CompactNet {
                w1: [[0.0; 120]; 32],
                b1: [0.0; 32],
                w2: [[0.0; 16]; 32],
                b2: [0.0; 16],
                w3: [0.0; 16],
                b3: 0.0,
            };
            for row in &mut net.w1 {
                for w in row {
                    *w = it.next().unwrap();
                }
            }
            for v in &mut net.b1 {
                *v = it.next().unwrap();
            }
            for row in &mut net.w2 {
                for w in row {
                    *w = it.next().unwrap();
                }
            }
            for v in &mut net.b2 {
                *v = it.next().unwrap();
            }
            for v in &mut net.w3 {
                *v = it.next().unwrap();
            }
            net.b3 = it.next().unwrap();
            eprintln!("v15 compact value loaded from {path}");
            Some(net)
        })
        .as_ref()
}

fn compact_value_term(sim: &GameState, me: u8, db: &CardDatabase) -> Option<f64> {
    let net = compact_net()?;
    let encoder = learned_value_net(db)?;
    let obs = PublicObservation::from_state(sim, me);
    let flat = encoder.encode_state(&obs).flatten();
    let feat = flat.get(2150..2270)?; // globals[0..98] + damage[12] + belief[10]
    let mut h = [0.0f32; 32];
    for (i, h_i) in h.iter_mut().enumerate() {
        let mut s = net.b1[i];
        for (w, x) in net.w1[i].iter().zip(feat) {
            s += w * x;
        }
        *h_i = s.max(0.0);
    }
    let mut u = [0.0f32; 16];
    for (j, u_j) in u.iter_mut().enumerate() {
        let mut s = net.b2[j];
        for (w, x) in net.w2[j].iter().zip(h) {
            s += w * x;
        }
        *u_j = s.max(0.0);
    }
    let mut v = net.b3;
    for (w, x) in net.w3.iter().zip(u) {
        v += w * x;
    }
    v.is_finite().then_some(f64::from(v))
}

fn learned_value_net(db: &CardDatabase) -> Option<&'static PolicyNet> {
    LEARNED_VALUE_NET
        .get_or_init(|| {
            let Ok(path) = std::env::var("V15_LEARNED_VALUE") else {
                return None;
            };
            if path.is_empty() {
                return None;
            }
            let mut net = PolicyNet::new();
            match net.load_weights(&path) {
                Ok(()) => {
                    // `value_train` cold-starts a net with a ZERO card-attribute
                    // table (the trajectory already stores encoded states),
                    // while `ppo_collect` attached the real DB before encoding
                    // those states. Reattach here or inference encodes a
                    // different input from the one the head was fitted on.
                    if net.card_attrs.iter().all(|&x| x == 0.0) {
                        net.attach_card_db(db);
                    }
                    eprintln!("v15 learned value loaded from {path}");
                    Some(net)
                }
                Err(e) => {
                    eprintln!("V15_LEARNED_VALUE={path} load failed: {e}; leaf term disabled");
                    None
                }
            }
        })
        .as_ref()
}

fn learned_value_weight() -> f64 {
    *LEARNED_VALUE_W.get_or_init(|| {
        std::env::var("V15_LEARNED_VALUE_W")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|w| w.is_finite())
            .unwrap_or(0.5)
    })
}

/// Fitted continuation term for an end-of-Main position, or `None` when the
/// flag is off (the hand-set development term then remains in force).
fn learned_value_term(sim: &GameState, me: u8, db: &CardDatabase) -> Option<f64> {
    let w = learned_value_weight();
    if w == 0.0 {
        return None;
    }
    let v = if compact_net().is_some() {
        compact_value_term(sim, me, db)?
    } else {
        let net = learned_value_net(db)?;
        let obs = PublicObservation::from_state(sim, me);
        let encoded = net.encode_state(&obs);
        f64::from(net.evaluate_state_value(&encoded))
    };
    if !v.is_finite() {
        return None;
    }
    let term = w * v;
    log::debug!(
        "v15 learned_value v={:.4} w={:.3} term={:.4} turn={}",
        v,
        w,
        term,
        sim.turn_number
    );
    Some(term)
}

/// RAII guard selecting `v14`'s zero-`v8_live` leaf evaluator
/// (`evaluate_live_phase_value_v14`) inside `evaluate_end_of_main` for the
/// current thread's `BotKind::V14` decision.
pub struct V14LiveGuard(#[allow(dead_code)] GenGuard);

impl V14LiveGuard {
    pub fn enter() -> Self {
        Self(GenGuard::enter(GEN_V14))
    }
}

/// RAII guard for `BotKind::V15` — `v14`'s unified solver with the lookahead
/// rerank off. The count-conditioned opponent model and the First-Attacker
/// response exist as env arms, both measured negative and default OFF.
pub struct V15LiveGuard(#[allow(dead_code)] GenGuard);

impl V15LiveGuard {
    pub fn enter() -> Self {
        Self(GenGuard::enter(GEN_V15))
    }
}

/// RAII guard for `BotKind::V16` — `v15` plus the policy-consistent T+1 value.
pub struct V16LiveGuard(#[allow(dead_code)] GenGuard);

impl V16LiveGuard {
    pub fn enter() -> Self {
        Self(GenGuard::enter(GEN_V16))
    }
}

/// Deterministically permute `me`'s `main_deck.cards` so simulated draw/mill/look
/// abilities inside Main search CANNOT peek at the real top of deck, while
/// keeping the exact remaining-deck multiset intact for hypergeometric DP.
pub(crate) fn make_fair_search_root(gs: &GameState, me: u8) -> GameState {
    let mut sim = take_pooled_sim(gs);
    shuffle_fair_deck(&mut sim, gs, me);
    sim
}

thread_local! {
    /// Recycled speculative `GameState`s. `GameState` is `#[derive(Clone)]`, so
    /// `clone_from` reuses each field's `Vec`/`HashMap` capacity instead of
    /// allocating a fresh set. The Live-Phase projection takes one of these per
    /// portfolio (≈2 per leaf, ≈12 leaves per Main decision), which made it the
    /// single largest allocation site in the solver.
    ///
    /// The pool is capped at 4: deeper nesting (a projection inside a
    /// projection) is rare, and an unbounded pool would just pin memory.
    static SIM_POOL: RefCell<Vec<GameState>> = const { RefCell::new(Vec::new()) };
}

/// Pooled clone WITHOUT bookkeeping bounding: pop-or-clone, then
/// `clone_from` for full value equality with `gs.clone()`. Reusing a
/// pooled state's allocations, when the pool is warm, is the whole
/// point; on a cold pool this is exactly one clone (the previous
/// fallback cloned twice via sim_clone + clone_from).
pub(crate) fn take_pooled_raw(gs: &GameState) -> GameState {
    match SIM_POOL.with(|p| p.borrow_mut().pop()) {
        Some(mut sim) => {
            sim.clone_from(gs);
            sim
        }
        None => gs.clone(),
    }
}

pub(crate) fn take_pooled_sim(gs: &GameState) -> GameState {
    let mut sim = take_pooled_raw(gs);
    sim.bound_sim_bookkeeping();
    sim
}

/// Hand a speculative state back for reuse. Callers that cannot recycle simply
/// drop it; the pool then refills on the next `take`.
pub(crate) fn recycle_sim(sim: GameState) {
    SIM_POOL.with(|p| {
        let mut b = p.borrow_mut();
        if b.len() < 4 {
            b.push(sim);
        }
    });
}

/// Deterministically permute `me`'s `main_deck.cards` inside `sim` so simulated
/// draw/mill/look abilities cannot peek at the real top of deck, while keeping
/// the exact remaining-deck multiset intact for the hypergeometric DP.
///
/// During toggle-based selection phases (`LiveCardSet*` / `Mulligan*`), each
/// click increments `gs.action_history.len()`; mixing `action_history.len()`
/// into the seed changes the deck permutation on every click and can oscillate
/// `emit_live_set` into an infinite select/deselect loop (engine repetition
/// draw). Use a phase-invariant seed there (`V15_OLD_FAIR_SEED=1` restores the
/// old behavior for ablation).
fn shuffle_fair_deck(sim: &mut GameState, gs: &GameState, me: u8) {
    let old_seed = variant::env_once!(bool, variant::env_flag("V15_OLD_FAIR_SEED"));
    let step_salt: u64 = if !old_seed
        && matches!(
            gs.current_phase,
            Phase::LiveCardSetFirstAttacker
                | Phase::LiveCardSetSecondAttacker
                | Phase::MulliganFirstAttacker
                | Phase::MulliganSecondAttacker
        ) {
        ((gs.current_phase as u64) << 16) ^ (gs.seat_player(me).main_deck.cards.len() as u64)
    } else {
        gs.action_history.len() as u64
    };
    let mut state = (u64::from(gs.turn_number) << 32)
        ^ (u64::from(me) << 24)
        ^ step_salt.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ 0xD1B5_4A32_D192_ED03;
    let next_u64 = |s: &mut u64| -> u64 {
        *s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = *s;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        x ^ (x >> 31)
    };
    let deck = &mut sim.seat_player_mut(me).main_deck.cards;
    for i in (1..deck.len()).rev() {
        let j = (next_u64(&mut state) as usize) % (i + 1);
        deck.swap(i, j);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct MainStateKey {
    stage: [i16; 3],
    wait_mask: u8,
    active_energy: u8,
    total_energy: u8,
    hand_len: u8,
    hand_lives: u8,
    cannot_live: bool,
    waitroom_len: u8,
    /// Content hash of the active heart/blade modifiers, not their count:
    /// one +2 blade on a different member (or a +2 heart replacing a +2
    /// blade) must not collapse into the same transposition node.
    score_mods: u64,
    hand_sig: u64,
    // `V15_STATE_KEY_FULL` only: deck length (BP08 `deck >= N` conditions),
    // effective stage cost total (`bp8-002/020` thresholds) and the opponent's
    // public stage (locks / position-dependent effects).
    deck_len: u8,
    stage_cost_total: u16,
    opp_stage: [i16; 3],
    opp_success: u8,
}

fn state_key(gs: &GameState, me: u8, db: &CardDatabase) -> MainStateKey {
    let p = gs.seat_player(me);
    let mut wait_mask = 0u8;
    for (i, &cid) in p.stage.stage.iter().enumerate() {
        if cid >= 0 && gs.mods.get_orientation_modifier(cid) == Some("wait") {
            wait_mask |= 1 << i;
        }
    }
    let hand_lives = p
        .hand
        .cards
        .iter()
        .filter(|&&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
        .count() as u8;
    // `V16_HAND_KEY=1` (measured as a separate arm, default OFF): the shipped
    // key tracks only hand LENGTH and live count, so two branches holding
    // different cards collapse into one transposition node. Adding an
    // order-independent identity hash keeps those branches distinct.
    let hand_sig = if hand_key_identity() {
        let mut ids: Vec<i16> = p.hand.cards.iter().copied().collect();
        ids.sort_unstable();
        let mut h = 1469598103934665603u64;
        for id in ids {
            h = (h ^ u64::from(id as u16)).wrapping_mul(1099511628211);
        }
        h
    } else {
        0
    };
    static FULL_KEY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let full = *FULL_KEY.get_or_init(|| variant::env_flag("V15_STATE_KEY_FULL"));
    let deck_len = if full {
        p.main_deck.cards.len().min(u8::MAX as usize) as u8
    } else {
        0
    };
    let stage_cost_total = if full {
        v8_model::stage_cost(gs, me, db).clamp(0, u16::MAX as i32) as u16
    } else {
        0
    };
    let opp = gs.seat_player(1 - me);
    let opp_stage = if full { opp.stage.stage } else { [-1, -1, -1] };
    let opp_success = if full {
        opp.success_live_card_zone.cards.len().min(u8::MAX as usize) as u8
    } else {
        0
    };

    // CONTENT, not count (the old field was `heart.len() + blade.len()`): XOR
    // of per-entry mixes is order-independent, so the key is stable across
    // HashMap iteration order while still separating different modifiers.
    let mut score_mods = 0u64;
    {
        let mut mix = |cid: i16, kind: u64, e: &crate::core::game_modifiers::ModifierEntry| {
            let mut x = (cid as u16 as u64)
                | (kind << 16)
                | ((e.additive as u16 as u64) << 32)
                | ((e.set as u16 as u64) << 48);
            x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
            x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            score_mods ^= x ^ (x >> 31);
        };
        for (&cid, e) in gs.mods.blade_modifiers.iter() {
            mix(cid, 1, e);
        }
        for (&cid, by_color) in gs.mods.heart_modifiers.iter() {
            for (&color, e) in by_color.iter() {
                mix(cid, 2 + color as u64, e);
            }
        }
    }

    MainStateKey {
        stage: p.stage.stage,
        wait_mask,
        active_energy: p.energy_zone.active_count() as u8,
        total_energy: p.energy_zone.cards.len() as u8,
        hand_len: p.hand.cards.len() as u8,
        hand_lives,
        hand_sig,
        cannot_live: gs.cannot_live_players.contains(&p.id),
        waitroom_len: p.waitroom.cards.len() as u8,
        score_mods,
        deck_len,
        stage_cost_total,
        opp_stage,
        opp_success,
    }
}

/// Evaluate a terminal end-of-Main board state `sim` (optionally referencing
/// `root_deck` so single-sample mill/draw noise never perturbs `FlipSampler`).
pub fn evaluate_end_of_main(
    sim: &GameState,
    root_deck: Option<&[i16]>,
    root_refreshed: bool,
    me: u8,
    db: &CardDatabase,
) -> f64 {
    let (live_v, dev_v, hand_v) =
        evaluate_end_of_main_parts(sim, root_deck, root_refreshed, me, db);
    live_v + dev_v + hand_v + value_head_leaf_term(sim, me)
}

/// `V16_VALUE_HEAD_LEAF=<weight>`: blend the persisted value head into the
/// leaf as `weight * head.predict(observation, 0)`.
///
/// The head is an ACTION-value model and a leaf has no action, so this uses a
/// fixed index 0 - only its board features contribute. That makes it a weak
/// but honest leaf term: it tests whether the head's board signal adds
/// anything to the board proxy, not whether the full action model transfers.
#[cfg(feature = "serde_support")]
fn value_head_leaf_term(sim: &GameState, me: u8) -> f64 {
    let Some(weight) = std::env::var("V16_VALUE_HEAD_LEAF")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
    else {
        return 0.0;
    };
    if weight == 0.0 {
        return 0.0;
    }
    let Some(head) = value_head() else {
        return 0.0;
    };
    let observation = crate::bot::observation::PublicObservation::from_state(sim, me);
    weight * head.predict(&observation, 0)
}

#[cfg(not(feature = "serde_support"))]
fn value_head_leaf_term(_sim: &GameState, _me: u8) -> f64 {
    0.0
}

/// Same evaluation as [`evaluate_end_of_main`], but restore the unperturbed
/// root deck by swapping the field in place instead of cloning the whole
/// `GameState`. Only the branch that used to clone (`main_deck` shrank without
/// a refresh) takes the swap; every other leaf takes the unchanged path.
pub fn evaluate_end_of_main_rooted(
    sim: &mut GameState,
    root_deck: &[i16],
    root_refreshed: bool,
    me: u8,
    db: &CardDatabase,
) -> f64 {
    let (live_v, dev_v, hand_v) =
        evaluate_end_of_main_rooted_parts(sim, root_deck, root_refreshed, me, db);
    live_v + dev_v + hand_v
}

/// Parts-returning twin of [`evaluate_end_of_main_rooted`] (S1): the DAG
/// records `(live_v, dev_v, hand_v)` at score time so
/// `ranked_main_candidates` never re-evaluates leaves it already scored.
/// Identical computation — the deck-swap branch evaluates the swapped sim,
/// exactly as the total-only form did via `evaluate_end_of_main`.
pub fn evaluate_end_of_main_rooted_parts(
    sim: &mut GameState,
    root_deck: &[i16],
    root_refreshed: bool,
    me: u8,
    db: &CardDatabase,
) -> (f64, f64, f64) {
    let _t = crate::timer::Timer::start("dag::leaf");
    let crossed_refresh = sim.seat_player(me).deck_refreshed_this_turn && !root_refreshed;
    if !crossed_refresh && sim.seat_player(me).main_deck.cards.len() < root_deck.len() {
        let real = core::mem::replace(
            &mut sim.seat_player_mut(me).main_deck.cards,
            root_deck.to_vec().into(),
        );
        let out = evaluate_end_of_main_parts(sim, Some(root_deck), root_refreshed, me, db);
        sim.seat_player_mut(me).main_deck.cards = real;
        out
    } else {
        evaluate_end_of_main_parts(sim, Some(root_deck), root_refreshed, me, db)
    }
}

/// Signed quality of a gained ability, keyed by the exact `full_text` string
/// stored in `GameState::gained_abilities`. The table is built once by scanning
/// the decoded ability store, so the per-leaf lookup is a hash probe.
pub(crate) fn gained_ability_quality(text: &str) -> f64 {
    static TABLE: std::sync::OnceLock<std::collections::HashMap<String, f64>> =
        std::sync::OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let mut m = std::collections::HashMap::new();
        for i in 0..crate::ability::abilities_gen::NUM_ABILITIES {
            crate::ability::ability_store::AbilityRef::index(i as u16).with_ability(|a| {
                if a.full_text.is_empty() {
                    return;
                }
                let mut score = 0.0f64;
                effect_quality(a.effect.as_deref(), &mut score, 0);
                m.insert(a.full_text.clone(), score);
            });
        }
        m
    });
    table.get(text).copied().unwrap_or(0.0)
}

fn effect_quality(e: Option<&crate::card::AbilityEffect>, score: &mut f64, depth: u8) {
    if depth > 3 {
        return;
    }
    let Some(e) = e else { return };
    use crate::ability::enums::ActionType as A;
    match e.action {
        A::GainResource | A::ModifyScore | A::DrawCard | A::DrawUntilCount
        | A::GainAbility | A::GainAbilityFromSource | A::ActivateAbility
        | A::ModifyCost | A::SetBladeCount | A::ModifyRequiredHeartsSuccess => *score += 1.0,
        A::Restriction | A::ActivationRestriction | A::DiscardCard | A::PayEnergy
        | A::InvalidateAbility | A::SuppressAbilityTrigger => *score -= 1.0,
        _ => {}
    }
    if let Some(steps) = &e.effect_steps {
        for s in steps {
            effect_quality(Some(s), score, depth + 1);
        }
    }
    if let Some(c) = &e.compound {
        for x in [
            &c.look_action, &c.select_action, &c.primary_effect,
            &c.followup_action, &c.optional_action, &c.conditional_action,
        ] {
            if let Some(x) = x {
                effect_quality(Some(x), score, depth + 1);
            }
        }
        if let Some(acts) = &c.actions {
            for x in acts {
                effect_quality(Some(x), score, depth + 1);
            }
        }
    }
}

/// Printed-ability quality of one staged member, on the same scale as
/// [`gained_ability_quality`]. Abilities the leaf already prices are excluded:
/// Live-Start text is simulated by the live evaluator, and a pure Debut
/// trigger has already resolved by the time the end-of-Main leaf runs.
pub fn stage_ability_quality(card: &crate::card::Card) -> f64 {
    let mut q = 0.0f64;
    let mut has_live_start = false;
    let mut has_unspent = false;
    for ab in &card.abilities {
        ab.with_ability(|a| {
            let text: &str = &a.full_text;
            if text.contains("ライブ開始時") {
                has_live_start = true;
            }
            // A Debut-only trigger has fired by leaf time; kidou / constant /
            // auto text still has option value on stage.
            if !text.contains("登場")
                || text.contains("起動")
                || text.contains("常時")
                || text.contains("自動")
            {
                has_unspent = true;
            }
            effect_quality(a.effect.as_deref(), &mut q, 0);
        });
    }
    if has_live_start || !has_unspent {
        return 0.0;
    }
    q.clamp(-2.0, 2.0)
}

/// Sum of [`stage_ability_quality`] over `stage`, scaled by `weight`.
///
/// `v8`-only arm (`V8_LEAF_ABILITY`): the shared leaf prices a staged member by
/// hearts/blades/cost only, so equal-stat cards with different abilities tie
/// exactly (the TIE class in docs/BOT_GAME_ANALYSIS.md). Gated by the v8 leaf
/// scope because a shared term would help both sides of a v8-vs-v15 mirror
/// equally and could never beat the v15 baseline.
pub fn stage_ability_term(stage: &[i16; 3], db: &CardDatabase, weight: f64) -> f64 {
    weight
        * stage
            .iter()
            .filter(|&&cid| cid >= 0)
            .filter_map(|&cid| db.get_card(cid))
            .map(stage_ability_quality)
            .sum::<f64>()
}

/// Like `evaluate_end_of_main`, returning the `(live_v, dev_v, hand_v)`
/// decomposition so the UI Bot Eval overlay can show *why* a move is ranked.
pub fn evaluate_end_of_main_parts(
    sim: &GameState,
    root_deck: Option<&[i16]>,
    root_refreshed: bool,
    me: u8,
    db: &CardDatabase,
) -> (f64, f64, f64) {
    let p = sim.seat_player(me);
    let crossed_refresh = p.deck_refreshed_this_turn && !root_refreshed;

    // If a stochastic mill/look/draw shrunk the deck without refreshing, evaluate
    // `live_v` against the unperturbed root deck multiset to eliminate 1-sample
    // deck-density jitter (stops spurious `mill-3` spam).
    let use_v14_live = variant::use_v14_live();
    // One board fold set serves leaf::live (inside v14), JunkCtx, AND
    // the leaf::board section below — computed once per leaf instead
    // of 3–4×. The rooted `clean` clone only swaps the deck, so the
    // same stats stay valid for it.
    let board_st = if use_v14_live {
        Some(super::live_game::board_stats(sim, me, db))
    } else {
        None
    };
    let eval_live = |st: &GameState| -> (f64, f64) {
        // `V16_LEAF_NOSIM=1` (default OFF): skip the Live-Start simulation at
        // the leaf while keeping the exact pass DP, multi-live and projection
        // breadth. Measured on the profiling build: `dag::leaf` 175 -> 85 ms
        // (-51%), strength 88-112 vs the 83-117 baseline (p = 0.267). NOT
        // shipped: the simulation is what prices Live-Start effects at the
        // leaf, and `leaf_prices_two_baton_discount_for_kokon` pins that.
        static LEAF_NOSIM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let nosim = *LEAF_NOSIM.get_or_init(|| variant::env_flag("V16_LEAF_NOSIM"));
        if let Some(ref bs) = board_st {
            super::live_game::evaluate_live_phase_value_v14_ext_with(st, me, db, bs)
        } else if nosim {
            (live_solver::evaluate_live_phase_value_nosim(st, me, db), 1.0)
        } else {
            (live_solver::evaluate_live_phase_value(st, me, db), 1.0)
        }
    };
    let (live_v, live_p_cont) = {
        let _t = crate::timer::Timer::start("leaf::live");
        if let Some(rd) = root_deck {
            if !crossed_refresh && p.main_deck.cards.len() < rd.len() {
                let mut clean = take_pooled_sim(sim);
                clean.seat_player_mut(me).main_deck.cards = rd.to_vec().into();
                let v = eval_live(&clean);
                recycle_sim(clean);
                v
            } else {
                eval_live(sim)
            }
        } else {
            eval_live(sim)
        }
    };

    let (hearts, board_hearts, blades, stage_cost, opp_blades, total_energy) = {
        let _t = crate::timer::Timer::start("leaf::board");
        if let Some(ref bs) = board_st {
            (
                bs.my_hearts as f64,
                bs.my_pool,
                bs.my_blades as f64,
                v8_model::stage_cost(sim, me, db) as f64,
                bs.opp_blades as f64,
                p.energy_zone.cards.len() as f64,
            )
        } else {
            // One `stage_hearts` fold serves both the scalar heart total and the
            // 8-slot pool the colour-match term below needs; they used to be two
            // separate folds of the same map.
            let (hearts, pool) = v8_model::hearts_and_pool(sim, me, db);
            (
                hearts as f64,
                pool,
                v8_model::active_blades(sim, me, db) as f64,
                v8_model::stage_cost(sim, me, db) as f64,
                v8_model::active_blades(sim, 1 - me, db) as f64,
                p.energy_zone.cards.len() as f64,
            )
        }
    };

    // Exact next-turn Baton-ladder reachability:
    // Each member on stage with cost `c` unlocks `next_energy + c` next turn.
    // A double-baton card (e.g. 22-cost 平安名すみれ, or the pb2 duos) may
    // instead replace TWO members, so it unlocks `next_energy + c1 + c2`.
    // Both anchors must survive from this turn (Q194), which the next-turn
    // advance already guarantees by clearing `deployed_this_turn`.
    // Top-2 in one pass (stage holds ≤3 members; no Vec + sort).
    let (mut max_stage_cost, mut second_stage_cost) = (0i32, 0i32);
    for &c in p.stage.stage.iter().filter(|&&c| c >= 0) {
        if let Some(cost) = db.get_card(c).and_then(|card| card.cost).map(i32::from) {
            if cost > max_stage_cost {
                second_stage_cost = max_stage_cost;
                max_stage_cost = cost;
            } else if cost > second_stage_cost {
                second_stage_cost = cost;
            }
        }
    }
    let next_energy = p.energy_zone.cards.len() as i32 + 1;
    let single_budget = next_energy + max_stage_cost;
    // Flag first: the hand+deck substring scan (~45 searches) only runs
    // when the mechanism is enabled (default OFF).
    let double_baton_reach = *DOUBLE_BATON_REACH.get_or_init(|| variant::env_flag("V15_DOUBLE_BATON"))
        && {
            let deck_for_double = root_deck.unwrap_or(&p.main_deck.cards);
            p.hand.cards.iter().chain(deck_for_double.iter()).any(|&cid| {
                db.get_card(cid)
                    .is_some_and(|c| c.ability.contains("2人のメンバーとバトンタッチ"))
            })
        };
    let next_budget = if double_baton_reach {
        single_budget + second_stage_cost
    } else {
        single_budget
    };

    // Check highest-cost member in HAND that this stage actually unlocks next turn!
    let has_multi_live_payoff = p.stage.stage.iter().any(|&cid| {
        cid >= 0
            && db
                .get_card(cid)
                .is_some_and(|c| c.ability.contains("ライブ中のカードが"))
    }) || p.hand.cards.iter().any(|&cid| {
        db.get_card(cid)
            .is_some_and(|c| c.ability.contains("ライブ中のカードが"))
    });
    let live_cap = if has_multi_live_payoff { 3 } else { 2 };

    let no_nh_mods = sim.mods.need_heart_modifiers.is_empty();
    let color_match_ratio = |cid: i16, card: &crate::card::Card| -> f64 {
        let mut total_req = 0i32;
        let mut covered = 0i32;
        if no_nh_mods {
            if let Some(ref nh) = card.need_heart {
                for &(hc, cnt) in &nh.hearts {
                    let idx = hc.index();
                    if (1..=6).contains(&idx) {
                        let req = i32::from(cnt);
                        total_req += req;
                        covered += req.min(i32::from(board_hearts[idx].max(0)));
                    }
                }
            }
        } else {
            let need = v8_model::life_need(sim, cid);
            for c in 1..=6 {
                let req = i32::from(need[c].max(0));
                total_req += req;
                covered += req.min(i32::from(board_hearts[c].max(0)));
            }
        }
        if total_req <= 0 {
            return 0.0;
        }
        let rem = (total_req - covered).max(0);
        covered += rem.min(i32::from(board_hearts[7].max(0)));
        covered as f64 / total_req as f64
    };

    // Shipped default ON (D43): paired A/B vs v8, aqours_cup seed 11,
    // 2400 games — +1.21pp (82.4% -> 83.6%), discordant 64-35,
    // McNemar p=0.0046, no measurable gps cost. Flat hand-Live pricing
    // is restored by V15_OLD_HAND_LIVE_QUALITY=1 (the tree's ablation
    // convention); V15_HAND_LIVE_QUALITY=1 is now a no-op.
    static HAND_LIVE_QUALITY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let use_live_quality =
        *HAND_LIVE_QUALITY.get_or_init(|| !variant::env_flag("V15_OLD_HAND_LIVE_QUALITY"));

    let mut best_unlocked_hand_cost = 0i32;
    let mut lives = 0usize;
    let mut hand_v = 0.0f64;
    // `V8_LEAF_HAND_PASS` (default OFF): price hand lives by their EXACT pass
    // probability against this board (stage pool + this deck's yell
    // distribution + blades) instead of the coverage-ratio proxy. v8-only via
    // the leaf scope - see `variant::V8HandPassArmGuard`.
    let hand_pass_sampler = if super::variant::v8_hand_pass_arm_active() {
        let _t = crate::timer::Timer::start("leaf::hand_pass");
        Some(crate::bot::v8_model::FlipSampler::build(sim, me, db))
    } else {
        None
    };
    for &cid in &p.hand.cards {
        let Some(card) = db.get_card(cid) else { continue };
        match card.card_type {
            CardType::Live => {
                lives += 1;
                if use_live_quality {
                    let sc = f64::from(card.get_score().max(0)).min(8.0);
                    let cm = match &hand_pass_sampler {
                        Some(s) if lives <= live_cap => {
                            let need = v8_model::life_need(sim, cid);
                            if v8_model::has_unpassable_icon(&need) {
                                color_match_ratio(cid, card)
                            } else {
                                super::exact_pass::exact_pass_probability(s, &board_hearts, &need)
                            }
                        }
                        _ => color_match_ratio(cid, card),
                    };
                    let base = if lives <= live_cap { 0.035 } else { 0.010 };
                    hand_v += base + 0.004 * sc * (0.4 + 0.6 * cm);
                } else {
                    hand_v += if lives <= live_cap { 0.045 } else { 0.012 };
                }
            }
            CardType::Member => {
                let c = i32::from(card.cost.unwrap_or(0));
                if c > max_stage_cost && c <= next_budget && c > best_unlocked_hand_cost {
                    best_unlocked_hand_cost = c;
                }
                let ab = if card.ability.trim().is_empty() { 0.0 } else { 0.004 };
                hand_v += 0.004 + ab;
            }
            CardType::Energy => {
                hand_v += 0.020;
            }
        }
    }

    // `V15_HAND_LIVE_SCARCE=1`: a unique live burned as discard fodder was
    // priced at only ~0.037 over a member above, so the bot paid its only
    // live for draw-1 effects while cost-2 fodder sat in hand (corpus
    // mining: 139 unique-live burns / 1,136 mandatory discards, 19 of
    // them the hand's only live). Extra scarcity value for the first
    // `live_cap` lives plus a penalty at zero lives in hand.
    static HAND_LIVE_SCARCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *HAND_LIVE_SCARCE.get_or_init(|| variant::env_flag("V15_HAND_LIVE_SCARCE")) {
        hand_v += 0.045 * (lives.min(live_cap) as f64);
        if lives == 0 {
            hand_v -= 0.045;
        }
    }

    // Also check own deck's Baton breakpoints so even before drawing the 9/11/13-cost,
    // playing a 4-cost anchor on T1 (unlocking 9-costs in deck) beats a 2-cost (stranding them).
    let mut deck_unlocked_weight = 0.0f64;
    let deck_ref = root_deck.unwrap_or(&p.main_deck.cards);
    if !deck_ref.is_empty() && next_budget < 13 {
        let mut unlocked_high = 0usize;
        for &cid in deck_ref {
            if let Some(card) = db.get_card(cid) {
                if card.card_type == CardType::Member {
                    let c = i32::from(card.cost.unwrap_or(0));
                    if c > max_stage_cost && c > next_energy && c <= next_budget {
                        unlocked_high += 1;
                    }
                }
            }
        }
        deck_unlocked_weight = (unlocked_high as f64 / deck_ref.len() as f64) * 0.095;
    }

    // `V15_BP8_COND=1`: several BP08 live cards score +1/+2 only while the
    // main deck stays above a printed size threshold (e.g. `デッキにカードが
    // 35枚以上`). The flat leaf cannot see that condition, so it happily mills
    // the deck down on the turn the bonus was about to pay.
    static BP8_COND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let bp8_cond_bonus = if *BP8_COND.get_or_init(|| variant::env_flag("V15_BP8_COND")) {
        let has_deck_size_live = p.hand.cards.iter().chain(deck_ref.iter())
            .filter_map(|&cid| db.get_card(cid))
            .any(|c| c.card_type == CardType::Live && c.ability.contains("デッキにカードが"));
        if has_deck_size_live && p.main_deck.cards.len() >= 35 {
            0.02
        } else {
            0.0
        }
    } else {
        0.0
    };

    let hand_unlock_bonus = if best_unlocked_hand_cost > next_energy {
        // Directly rewards unlocking a member in hand that would otherwise be unplayable next turn!
        0.0075 * (best_unlocked_hand_cost as f64)
    } else {
        0.0
    };
    // A two-anchor unlock is only possible via double baton; reward it even
    // when the single-anchor budget cannot reach that cost (the 22-cost line).
    let double_baton_unlock_bonus = if double_baton_reach
        && second_stage_cost > 0
        && best_unlocked_hand_cost > single_budget
        && best_unlocked_hand_cost <= next_budget
    {
        0.005 * (best_unlocked_hand_cost as f64)
    } else {
        0.0
    };

    // Color-aware board synergy: reward stage heart colors that actually match
    // the specific colored requirements of lives in hand (and remaining deck)
    // so multi-color decks build toward passable live colors for next turn.
    let mut best_hand_color_match = 0.0f64;
    for &cid in &p.hand.cards {
        if let Some(card) = db.get_card(cid) {
            if card.card_type == CardType::Live {
                best_hand_color_match = best_hand_color_match.max(color_match_ratio(cid, card));
            }
        }
    }
    let mut deck_color_sum = 0.0f64;
    let mut deck_live_cnt = 0usize;
    for &cid in deck_ref {
        if let Some(card) = db.get_card(cid) {
            if card.card_type == CardType::Live {
                deck_color_sum += color_match_ratio(cid, card);
                deck_live_cnt += 1;
            }
        }
    }
    let deck_color_match = if deck_live_cnt > 0 {
        deck_color_sum / deck_live_cnt as f64
    } else {
        0.0
    };

    // `V15_WAITROOM=1`: a waitroom holding recoverable cheap members is a
    // real next-turn resource for 登場/起動 engines; the flat leaf otherwise
    // prices every waiting card identically.
    static WAITROOM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let waitroom_recover = if *WAITROOM.get_or_init(|| variant::env_flag("V15_WAITROOM")) {
        p.waitroom
            .cards
            .iter()
            .filter_map(|&cid| db.get_card(cid))
            .filter(|c| c.card_type == CardType::Member && c.cost.unwrap_or(0) <= 4)
            .count() as f64
            * 0.004
    } else {
        0.0
    };

    // `V15_CENTER_SETUP=1`: with a Center-gated finisher in hand/deck, reward
    // keeping our Baton anchor in Center (slot 1) inside `dev_v` itself so
    // Pass 1 actually breaks slot ties toward Center instead of slot 0.
    static CENTER_SETUP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let center_setup_bonus = if *CENTER_SETUP.get_or_init(|| variant::env_flag("V15_CENTER_SETUP")) {
        let center_cid = p.stage.stage[1];
        if center_cid >= 0 {
            let center_gated = p
                .hand
                .cards
                .iter()
                .chain(deck_ref.iter())
                .any(|&cid| db.get_card(cid).is_some_and(|c| c.ability.contains("センター")));
            if center_gated {
                let c_cost = db
                    .get_card(center_cid)
                    .and_then(|c| c.cost)
                    .unwrap_or(0) as f64;
                0.006 + 0.0005 * c_cost
            } else {
                0.0
            }
        } else {
            0.0
        }
    } else {
        0.0
    };

    // `V15_REALIZED_PAYOFF=1` (default OFF): price payoffs that only exist AFTER
    // a pending cost choice resolves. The flat leaf sees hearts/blades/cost but
    // not a stolen 登場 ability (bp8-004) nor a stage member re-entered by the
    // bp8-008 bounce (which re-triggers bp6-007-P's auto-weight). Both are real
    // state facts on a settled clone, so credit them directly rather than
    // guessing from the printed ability text.
    static REALIZED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // `V15_REALIZED_W` scales both realized credits. The original flat +0.05
    // overrode many decisions with gaps far larger than the 0.0028–0.0088
    // near-ties it was meant to resolve; a tiebreak-sized weight (0.005–0.01)
    // can be calibrated against the V15VAL trace before any arena run.
    static REALIZED_W: std::sync::OnceLock<f64> =
        std::sync::OnceLock::new();
    // `V15_REALIZED_QUALITY=1` prices a gained ability by its PARSED effect
    // instead of by mere presence. The flat arm credited `bp8-005-R`'s stolen
    // 登場, which is a `cannot_play` restriction plus a self-bounce — the V15VAL
    // trace shows the theft choice selecting exactly that card. A positive
    // effect (energy / score / draw / gain-ability) earns credit; a restriction,
    // discard, self-cost or ability suppression earns none.
    static REALIZED_QUALITY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let realized_payoff = if *REALIZED.get_or_init(|| variant::env_flag("V15_REALIZED_PAYOFF")) {
        let w = *REALIZED_W.get_or_init(|| variant::env_f64("V15_REALIZED_W", 0.05, 0.0, 1.0));
        let quality = *REALIZED_QUALITY.get_or_init(|| variant::env_flag("V15_REALIZED_QUALITY"));
        let mut v = 0.0f64;
        for &cid in p.stage.stage.iter().filter(|&&c| c >= 0) {
            if let Some(texts) = sim.gained_abilities.get(&cid) {
                for text in texts {
                    let q = if quality {
                        gained_ability_quality(text).min(2.0)
                    } else {
                        1.0
                    };
                    if q > 0.0 {
                        v += w * q;
                    }
                }
            }
            if sim.recently_moved_cards().is_some_and(|m| m.contains(&cid)) {
                v += 0.6 * w;
            }
        }
        v
    } else {
        0.0
    };

    // `V15_DECK_PROFILE=1`: 100% card-ID-free structural deck play-pattern
    // adjustments grounded in Japanese Loveca doctrine (Aggro / RampBig /
    // Midrange, hand-size cost-scaling members, and paid LiveStart reservation).
    static DECK_PROFILE_ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let deck_profile_adj = if *DECK_PROFILE_ON.get_or_init(|| variant::env_flag("V15_DECK_PROFILE")) {
        let prof = super::deck_profile::profile_for_player(sim, me, db);
        let mut adj = 0.0f64;
        match prof.archetype {
            super::deck_profile::DeckArchetype::RampBig => {
                adj += 0.015 * total_energy;
                if best_unlocked_hand_cost > next_energy {
                    adj += 0.0025 * (best_unlocked_hand_cost as f64);
                }
            }
            super::deck_profile::DeckArchetype::Aggro => {
                adj -= 0.003 * stage_cost;
            }
            super::deck_profile::DeckArchetype::Midrange => {}
        }
        // Hand-size cost-scaling members in hand (e.g. `手札1枚につき` -1 cost):
        // each other card in hand directly saves 1 energy when deploying it.
        if prof.hand_cost_scale_count > 0
            && p.hand.cards.iter().any(|&cid| {
                db.get_card(cid).is_some_and(|c| {
                    c.card_type == CardType::Member
                        && (c.ability.contains("手札1枚につき")
                            || c.ability.contains("手札１枚につき"))
                })
            })
        {
            adj += 0.012 * (p.hand.cards.len().saturating_sub(1) as f64);
        }
        // Paid LiveStart energy reservation: when a staged active member carries
        // a paid `ライブ開始時` ability and `me` holds a Live, reward keeping at
        // least 1 active energy instead of spending down to 0 on a marginal body.
        if prof.live_start_energy_count > 0 && lives > 0 && p.energy_zone.active_count() >= 1 {
            let has_paid_ls_on_stage = p.stage.stage.iter().any(|&cid| {
                cid >= 0
                    && sim.mods.get_orientation_modifier(cid) != Some("wait")
                    && db.get_card(cid).is_some_and(|c| {
                        c.ability.contains("ライブ開始時") && c.ability.contains("icon_energy")
                    })
            });
            if has_paid_ls_on_stage {
                adj += 0.018;
            }
        }
        adj
    } else {
        0.0
    };

    // `V15_LS_ENERGY_RESERVE=1`: when a staged active member carries a paid
    // `ライブ開始時` ability (`icon_energy`) and `me` holds a Live, reward
    // keeping at least 1 active energy instead of spending down to 0 on a
    // marginal body (directly targets `game_001.txt` L64-69 `insufficient_energy`).
    static LS_ENERGY_RES: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let ls_energy_reserve = if *LS_ENERGY_RES.get_or_init(|| variant::env_flag("V15_LS_ENERGY_RESERVE"))
        && lives > 0
        && p.energy_zone.active_count() >= 1
    {
        let has_paid_ls_on_stage = p.stage.stage.iter().any(|&cid| {
            cid >= 0
                && sim.mods.get_orientation_modifier(cid) != Some("wait")
                && db.get_card(cid).is_some_and(|c| {
                    c.ability.contains("ライブ開始時") && c.ability.contains("icon_energy")
                })
        });
        if has_paid_ls_on_stage { 0.018 } else { 0.0 }
    } else {
        0.0
    };

    // `V15_RAMP_PROFILE=1`: isolated `DeckArchetype::RampBig` energy + Baton-ladder
    // weight from `deck_profile.rs` (without `hand_cost_scale` hoarding).
    static RAMP_PROFILE_ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let ramp_profile_adj = if *RAMP_PROFILE_ON.get_or_init(|| variant::env_flag("V15_RAMP_PROFILE"))
    {
        let prof = super::deck_profile::profile_for_player(sim, me, db);
        if prof.archetype == super::deck_profile::DeckArchetype::RampBig {
            let mut adj = 0.015 * total_energy;
            if best_unlocked_hand_cost > next_energy {
                adj += 0.0025 * (best_unlocked_hand_cost as f64);
            }
            adj
        } else {
            0.0
        }
    } else {
        0.0
    };

    // Board power in score-band units (hearts + 0.75 * blades) + stage cost ladder
    // + Baton reachability + color synergy with hand/deck lives.
    // `V8_LEAF_ABILITY` (default OFF): v8-only ability option value on the
    // stage, see `stage_ability_term`. The v8 scope keeps the term out of
    // v15's identical search, so the paired screen measures v8 alone.
    static V8_LEAF_ABILITY_W: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    let v8_leaf_ability = if super::variant::v8_leaf_arm_active() {
        let w = *V8_LEAF_ABILITY_W
            .get_or_init(|| super::variant::env_f64("V8_LEAF_ABILITY_W", 0.004, 0.0, 0.05));
        stage_ability_term(&p.stage.stage, db, w)
    } else {
        0.0
    };
    let board_power = hearts + 0.75 * blades;
    let (w_power, w_cost, w_color) = leaf_weights();
    let dev_v = w_power * board_power
        + w_cost * stage_cost
        + 0.010 * (max_stage_cost as f64)
        + hand_unlock_bonus
        + bp8_cond_bonus
        + double_baton_unlock_bonus
        + deck_unlocked_weight
        + w_color * best_hand_color_match
        + 0.025 * deck_color_match
        + 0.065 * total_energy
        + waitroom_recover
        + center_setup_bonus
        + realized_payoff
        + deck_profile_adj
        + ls_energy_reserve
        + ramp_profile_adj
        + v8_leaf_ability
        - 0.020 * opp_blades;

    if let Some(learned) = learned_value_term(sim, me, db) {
        if *LEARNED_BLEND.get_or_init(|| variant::env_flag("V15_LEARNED_BLEND")) {
            return (live_v, dev_v + learned, hand_v);
        }
        return (live_v, learned, 0.0);
    }
    let pair_res = if super::pair_residual::is_active() {
        super::pair_residual::eval_pair_residual(sim, me, db, live_v, dev_v, hand_v)
    } else {
        0.0
    };
    let dev_v = dev_v + pair_res;
    // `V15_MATCHPOINT=1`: at 千秋楽 the game often ends this turn, so price
    // next-turn development only by the ROOT-CENTRED delta and only when the
    // game actually continues (uncentred weighting failed in §4.9).
    static MATCHPOINT: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *MATCHPOINT.get_or_init(|| matchpoint_on()) {
        let my_succ = sim.seat_player(me).success_live_card_zone.cards.len();
        let opp_succ = sim.seat_player(1 - me).success_live_card_zone.cards.len();
        if my_succ >= 2 || opp_succ >= 2 {
            if let Some(root_dev) = ROOT_DEV.with(|r| *r.borrow()) {
                return (live_v, live_p_cont * (dev_v - root_dev), 0.0);
            }
        }
    }
    (live_v, dev_v, hand_v)
}

/// Decision-bearing action identity for candidate dedup (X5 canonical
/// helper — `choice_eval`'s candidate loops route here too; previously
/// each spelled this key and its own seen-set). Modal choices carry
/// `card_id=None`, so every decision-bearing field is in the key.
type DecisionActionKey = (
    Option<u8>,
    Option<i16>,
    Option<u8>,
    Option<usize>,
    Option<smallvec::SmallVec<[usize; 2]>>,
    Option<usize>,
    Option<bool>,
    Option<bool>,
);

fn decision_action_key(act: &Action) -> DecisionActionKey {
    let p = act.parameters.as_ref();
    (
        crate::bot::encoding::action_type_index(&act.action_type),
        p.and_then(|x| x.card_id),
        p.and_then(|x| x.stage_area_index),
        p.and_then(|x| x.card_index),
        p.and_then(|x| x.card_indices.as_ref())
            .map(|v| v.iter().copied().collect::<smallvec::SmallVec<[usize; 2]>>()),
        p.and_then(|x| x.ability_index),
        act.selected,
        p.and_then(|x| x.use_baton_touch),
    )
}

/// First-occurrence indices of distinct actions under
/// `decision_action_key`, capped at `cap`. Inline SmallVec scan:
/// candidate sets are ≤12 by construction at every call site.
pub(crate) fn dedup_action_indices_capped(actions: &[Action], cap: usize) -> Vec<usize> {
    let mut seen: smallvec::SmallVec<[DecisionActionKey; 12]> = smallvec::SmallVec::new();
    let mut out = Vec::with_capacity(actions.len().min(cap));
    for (idx, act) in actions.iter().enumerate() {
        let key = decision_action_key(act);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(idx);
        if out.len() >= cap {
            break;
        }
    }
    out
}

/// Distinct legal options for a pending Main-phase choice, keeping every
/// field that changes the decision (modal choices carry `card_id=None`).
fn dedup_choice_indices(actions: &[Action], cap: usize) -> Vec<usize> {
    dedup_action_indices_capped(actions, cap)
}

/// Cheap ordering score for Pass 2/3 follow-ups. `V15_FOLLOWUP_ORDER=1`
/// keeps curve/ability bias but also credits recovery, look/dig, untap and
/// ramp abilities so cheap engine pieces are not pruned before evaluation.
fn followup_priority(action: &Action, db: &CardDatabase) -> i32 {
    static ENGINE_BIAS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let card = action
        .parameters
        .as_ref()
        .and_then(|p| p.card_id)
        .and_then(|cid| db.get_card(cid));
    let mut prio = card
        .map(|c| i32::from(c.cost.unwrap_or(0)) + i32::from(c.blade) * 2)
        .unwrap_or(0);
    if action.action_type == ActionType::UseAbility {
        prio += 6;
    }
    if *ENGINE_BIAS.get_or_init(|| variant::env_flag("V15_FOLLOWUP_ORDER")) {
        if let Some(c) = card {
            let ab: &str = &c.ability;
            if ["手札に加える", "上から", "アクティブにする", "控え室から", "エネルギーデッキから"]
                .iter()
                .any(|kw| ab.contains(kw))
            {
                prio += 4;
            }
            if c.cost.unwrap_or(0) <= 2 {
                prio += 2;
            }
        }
    }
    prio
}

/// Run `v15`'s exact 3-pass Main DAG and return all distinct root actions
/// ranked best-first with `(action_idx, total, live_v, dev_v, hand_v)`.
pub fn ranked_main_candidates(
    gs: &GameState,
    actions: &[Action],
    me: u8,
) -> Vec<(usize, f64, f64, f64, f64)> {
    if actions.is_empty() || gs.current_phase != Phase::Main || gs.has_pending_choice() {
        return Vec::new();
    }
    let _v15 = V15LiveGuard::enter();
    let _rng = RngGuard::new();
    let db = &gs.card_database;
    let fair_root = make_fair_search_root(gs, me);
    // S1: scalars are recorded at score time — no tracked states, no
    // post-hoc leaf re-evaluation per root candidate.
    let world = run_dag_world(&fair_root, actions, me, db, false);
    let mut out = world.root_scores;
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// Like [`ranked_main_candidates`], returning `(root_act_idx, total, end_of_main_state)`
/// so `v19` whole-turn CRN search can roll out from each root action's completed
/// 3-pass end-of-Main board instead of burning rollout budget finishing Turn `T`.
pub fn ranked_main_candidates_with_end_state(
    gs: &GameState,
    actions: &[Action],
    me: u8,
) -> Vec<(usize, f64, GameState)> {
    if actions.is_empty() || gs.current_phase != Phase::Main || gs.has_pending_choice() {
        return Vec::new();
    }
    let _v15 = V15LiveGuard::enter();
    let _rng = RngGuard::new();
    let db = &gs.card_database;
    let fair_root = make_fair_search_root(gs, me);
    let world = run_dag_world(&fair_root, actions, me, db, true);
    let mut out = world.root_best;
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// Like [`ranked_main_candidates`], also returning the 48-dim ID-free feature
/// vector of each root candidate's settled end-of-Main board for `v18` pairwise
/// `ΔQ` distillation (`V18_LOG_PAIRS`).
pub fn ranked_main_candidates_with_feats(
    gs: &GameState,
    actions: &[Action],
    me: u8,
) -> Vec<(usize, f64, [f32; super::pair_residual::FEAT_DIM])> {
    if actions.is_empty() || gs.current_phase != Phase::Main || gs.has_pending_choice() {
        return Vec::new();
    }
    let _v15 = V15LiveGuard::enter();
    let _rng = RngGuard::new();
    let db = &gs.card_database;
    let fair_root = make_fair_search_root(gs, me);
    // States still tracked (feature extraction reads the board), but
    // the parts come from the score-time record (S1) — `root_scores`
    // and `root_best` share first-recorded order, so zipping aligns.
    let world = run_dag_world(&fair_root, actions, me, db, true);
    let mut out: Vec<(usize, f64, [f32; super::pair_residual::FEAT_DIM])> = world
        .root_scores
        .into_iter()
        .zip(world.root_best.iter())
        .map(|((idx, total, lv, dv, hv), (best_idx, _, st))| {
            debug_assert_eq!(idx, *best_idx, "root_scores/root_best order diverged");
            let feat = super::pair_residual::extract_features(st, me, db, lv, dv, hv);
            (idx, total, feat)
        })
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// O(1) non-recursive `v15`-aligned choice scorer for in-DAG `Debut`/`Activation`
/// prompts (`V15_FAST_CHOICE=1`, `V15_SMART_PICK=1`, and `v17` rollouts):
/// extends the leaf's hand-card usefulness model (live score × passability/color
/// match, member Baton-ladder unlock + immediate playability) directly to card
/// selection, avoiding both `strategy_v6`'s blind spots and the 30x recursive
/// leaf explosion of calling `choose_main_choice_action`.
pub fn choose_fast_in_dag_choice(sim: &GameState, acts: &[Action], me: u8) -> Action {
    let db = &sim.card_database;
    let p = sim.seat_player(me);
    let has_select = acts.iter().any(|a| a.action_type == ActionType::ChoiceSelect);
    if !has_select {
        return crate::bot::strategy_v8::choose_action(sim, acts, me);
    }

    // Determine whether this SelectCard prompt is a discard/cost (pick WORST)
    // or a gain/recovery/tutor (pick BEST) using the engine's typed Zone parser
    // (waitroom recovery arrives as ZoneId::Discard or ZoneId::Waitroom).
    // Stage/energy target prompts (buff/bounce/rest) delegate to strategy_v8.
    let is_discard = match sim.get_pending_choice() {
        Some(crate::ability::types::Choice::SelectCard { zone, .. }) => {
            use crate::ability::enums::ZoneId;
            match ZoneId::from_str(zone) {
                Some(
                    ZoneId::Discard
                    | ZoneId::Waitroom
                    | ZoneId::LookedAt
                    | ZoneId::Deck
                    | ZoneId::RevealedCards,
                ) => false,
                Some(ZoneId::Hand) => true,
                _ => return crate::bot::strategy_v8::choose_action(sim, acts, me),
            }
        }
        _ => return crate::bot::strategy_v8::choose_action(sim, acts, me),
    };

    let (total_hearts, board_hearts) = v8_model::hearts_and_pool(sim, me, db);
    let blades = v8_model::active_blades(sim, me, db);
    let active_energy = p.energy_zone.active_count() as i32;
    let max_stage_cost = p
        .stage
        .stage
        .iter()
        .filter(|&&c| c >= 0)
        .filter_map(|&c| db.get_card(c).and_then(|card| card.cost))
        .map(i32::from)
        .max()
        .unwrap_or(0);
    let next_budget = p.energy_zone.cards.len() as i32 + 1 + max_stage_cost;
    let hand_lives = p
        .hand
        .cards
        .iter()
        .filter(|&&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
        .count();

    let mut best_idx: Option<usize> = None;
    let mut best_score = f64::NEG_INFINITY;
    for (i, a) in acts.iter().enumerate() {
        if a.action_type != ActionType::ChoiceSelect {
            continue;
        }
        let Some(params) = a.parameters.as_ref() else {
            continue;
        };
        if params.disabled == Some(true) {
            continue;
        }
        let Some(cid) = params.card_id else {
            continue;
        };
        let Some(card) = db.get_card(cid) else { continue };
        let util = match card.card_type {
            CardType::Live => {
                // Price lives by printed score × passability on our current board
                // (hearts + yell blades) + colored heart match, matching what
                // `live_solver` and `evaluate_end_of_main_parts` reward.
                let need = v8_model::life_need(sim, cid);
                let mut total_req = 0i32;
                let mut color_req = 0i32;
                let mut color_cov = 0i32;
                for c in 1..=6 {
                    let req = i32::from(need[c].max(0));
                    color_req += req;
                    color_cov += req.min(i32::from(board_hearts[c].max(0)));
                }
                for c in 0..=7 {
                    total_req += i32::from(need[c].max(0));
                }
                let rem_color = (color_req - color_cov).max(0);
                color_cov += rem_color.min(i32::from(board_hearts[7].max(0)));
                let color_match = if color_req > 0 {
                    color_cov as f64 / color_req as f64
                } else {
                    1.0
                };
                // Heart deficit: both total-heart shortfall and unfulfilled colored hearts.
                let total_def = (total_req - total_hearts).max(0);
                let color_def = (color_req - color_cov).max(0);
                let deficit = total_def.max(color_def);
                let pass_factor = if deficit <= 0 {
                    1.0
                } else if deficit <= blades {
                    (1.0 - 0.55 * (deficit as f64 / blades.max(1) as f64)).clamp(0.25, 0.95)
                } else {
                    0.12 + 0.15 * color_match
                };
                let sc = f64::from(card.get_score().max(1)).min(8.0);
                // When discarding from hand with only 1 live left, protect it
                // strongly (never burn the last live in hand, matching v6).
                let live_base = if is_discard && hand_lives <= 1 {
                    2.0
                } else if hand_lives == 0 {
                    0.85
                } else if hand_lives == 1 {
                    0.55
                } else {
                    0.20
                };
                // Score × passability dominates choice between competing lives:
                // e.g. passable 6pt (+0.60) >> passable 1pt (+0.10) >> unpassable 8pt (+0.15).
                live_base + 0.11 * sc * pass_factor + 0.06 * color_match
            }
            CardType::Energy => 0.45,
            CardType::Member => {
                let c = i32::from(card.cost.unwrap_or(0));
                let has_ab = !card.ability.trim().is_empty();
                let mut u = if c > max_stage_cost && c <= next_budget {
                    // Directly unlocks our next-turn Baton ladder: prefer higher-cost boss.
                    0.85 + 0.015 * (c as f64) + if has_ab { 0.08 } else { 0.0 }
                } else if c <= active_energy && c > 2 {
                    // Immediately playable this turn for real board upgrade.
                    0.60 + 0.015 * (c as f64) + 0.02 * f64::from(card.blade)
                } else if c > next_budget && c <= next_budget + 4 {
                    0.45 + 0.010 * (c as f64)
                } else if c <= max_stage_cost && !has_ab {
                    0.12 + 0.01 * (c as f64)
                } else {
                    0.30 + 0.015 * (c as f64) + 0.02 * f64::from(card.blade)
                };
                if has_ab {
                    u += 0.05;
                }
                u
            }
        };
        let mut sc = if is_discard { -util } else { util };
        // Z6: keep the in-DAG cost choice aligned with the top-level one.
        // Without this, the leaf values a theft action as if v15 were going
        // to discard its cheapest card, so the gained 登場 ability stays
        // invisible even though the top-level choice would take it.
        if is_discard {
            sc += super::choice_eval::cost_condition_bonus(sim, a);
        }
        if sc > best_score {
            best_score = sc;
            best_idx = Some(i);
        }
    }
    if let Some(idx) = best_idx {
        acts[idx].clone()
    } else {
        crate::bot::strategy_v8::choose_action(sim, acts, me)
    }
}

/// Search clone: display/debug logs dominate clone cost at depth
/// (hundreds of strings copied per node) and no evaluator reads them.
/// Clearing them on the clone keeps every gameplay field identical
/// while descendants inherit the empty logs. Loop-detection history
/// (`game_state_history`) and `action_history` are deliberately kept:
/// execution semantics and observation features read them.
fn clone_for_search(gs: &GameState) -> GameState {
    // Pooled raw clone (value-identical to gs.clone() + log clears):
    // `game_state_history` is KEPT, unlike bound_sim_bookkeeping,
    // because execution semantics read it (see doc above).
    let mut c = take_pooled_raw(gs);
    c.rule_log.clear();
    c.structured_log.clear();
    c.debug_trace.clear();
    // C4: same speculative-history drops as bound_sim_bookkeeping
    // (game_state_history kept here by design, see above).
    c.performance_snapshots.clear();
    c.last_ability_trace = None;
    c
}

/// Runaway guard for choice settlement, not a budget: a legitimate compound
/// ability can chain well over 8 prompts, and the old `for _ in 0..8` silently
/// stopped there, leaving the clone mid-choice with no diagnostic.
const MAX_SETTLE_STEPS: usize = 64;

/// Always-fast O(1) choice settlement for inner `v17` rollout steps.
pub(crate) fn settle_main_clone_fast(sim: &mut GameState, me: u8) {
    for step in 0..MAX_SETTLE_STEPS {
        if !sim.has_pending_choice() {
            return;
        }
        let acts = game_setup::generate_possible_actions(sim);
        if acts.is_empty() {
            log::debug!("[SETTLE] pending choice but no legal actions; leaving it");
            return;
        }
        let act = choose_fast_in_dag_choice(sim, &acts, me);
        if let Err(e) = crate::bin_common::execute_and_settle(sim, &act) {
            // Retrying the same pending choice could only repeat the error.
            log::debug!(
                "[SETTLE] action {} failed ({e}); leaving the clone as it was",
                act.action_type
            );
            return;
        }
        if step + 1 == MAX_SETTLE_STEPS {
            log::debug!(
                "[SETTLE] hit the {MAX_SETTLE_STEPS}-step runaway guard with a choice still pending"
            );
        }
    }
}

/// Settle any immediate `Debut` / `Activation` pending choices on a clone inside
/// Main search using the fast O(1) choice handler (default ON; set
/// `V15_FAST_CHOICE=0` to restore legacy `strategy_v8` clone-bruteforce).
/// Measured 2026-12-14: 3.44x faster in profiler work (455k inner
/// `resume_with_choice` calls eliminated) and +2.67pp stronger over 450 paired
/// games across aqours_cup (+4.67pp), nijigaku_cup (+5.33pp), 5CP3Z idou (-2.00pp).
pub(crate) fn settle_main_clone(sim: &mut GameState, me: u8) {
    static FAST_CHOICE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static SMART_PICK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let use_fast = *FAST_CHOICE
        .get_or_init(|| std::env::var("V15_FAST_CHOICE").as_deref() != Ok("0"));
    let use_smart = *SMART_PICK.get_or_init(|| variant::env_flag("V15_SMART_PICK"));
    for step in 0..MAX_SETTLE_STEPS {
        if !sim.has_pending_choice() {
            return;
        }
        let acts = game_setup::generate_possible_actions(sim);
        if acts.is_empty() {
            log::debug!("[SETTLE] pending choice but no legal actions; leaving it");
            return;
        }
        let act = if use_fast
            || (use_smart && acts.iter().any(|a| a.action_type == ActionType::ChoiceSelect))
        {
            choose_fast_in_dag_choice(sim, &acts, me)
        } else {
            crate::bot::strategy_v8::choose_action(sim, &acts, me)
        };
        if let Err(e) = crate::bin_common::execute_and_settle(sim, &act) {
            log::debug!(
                "[SETTLE] action {} failed ({e}); leaving the clone as it was",
                act.action_type
            );
            return;
        }
        if step + 1 == MAX_SETTLE_STEPS {
            log::debug!(
                "[SETTLE] hit the {MAX_SETTLE_STEPS}-step runaway guard with a choice still pending"
            );
        }
    }
}

fn deduplicate_main_actions(actions: &[Action]) -> Vec<usize> {
    // `V15_DEDUP_BATON=1` (default OFF): the shipped key omits `use_baton_touch`
    // and `card_index`, so a free baton-touch deploy of the same card can be
    // collapsed into its full-cost twin (or vice versa). `dedup_choice_indices`
    // already keeps these fields; make root dedup consistent under this arm.
    static FULL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *FULL.get_or_init(|| variant::env_flag("V15_DEDUP_BATON")) {
        // Linear SmallVec scan (≤48 actions): cheaper than hashing +
        // allocating a HashSet per DAG expansion/root call.
        let mut full_seen: smallvec::SmallVec<
            [(
                Option<u8>,
                Option<i16>,
                Option<u8>,
                Option<usize>,
                Option<bool>,
                Option<usize>,
            ); 16],
        > = smallvec::SmallVec::new();
        let mut full_keep: Vec<usize> = Vec::with_capacity(actions.len());
        for (idx, act) in actions.iter().enumerate() {
            let p = act.parameters.as_ref();
            let key = (
                crate::bot::encoding::action_type_index(&act.action_type),
                p.and_then(|x| x.card_id),
                p.and_then(|x| x.stage_area_index),
                p.and_then(|x| x.ability_index),
                p.and_then(|x| x.use_baton_touch),
                p.and_then(|x| x.card_index),
            );
            if full_seen.contains(&key) {
                continue;
            }
            full_seen.push(key);
            full_keep.push(idx);
        }
        return full_keep;
    }
    // Linear SmallVec scan (≤48 actions) instead of a fresh HashSet
    // allocation + hashing per DAG expansion/root call.
    let mut seen: smallvec::SmallVec<[(Option<u8>, Option<i16>, Option<u8>, Option<usize>); 16]> =
        smallvec::SmallVec::new();
    let mut keep: Vec<usize> = Vec::with_capacity(actions.len());
    for (idx, act) in actions.iter().enumerate() {
        let p = act.parameters.as_ref();
        let key = (
            crate::bot::encoding::action_type_index(&act.action_type),
            p.and_then(|x| x.card_id),
            p.and_then(|x| x.stage_area_index),
            p.and_then(|x| x.ability_index),
        );
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        keep.push(idx);
    }
    keep
}

/// Collapse duplicate empty-slot placements for the same slot-agnostic member
/// card (preferring Center slot 1 when empty; keeping all slots for cards whose
/// ability mentions `センター`/`左`/`右`). Eliminates 2x-3x wasted work on T1-T3,
/// prevents identical slot copies from crowding Pass-2/3 beams, and stops `v18`
/// from wasting its top-K CRN rollouts comparing the same card across empty slots.
fn collapse_empty_slot_actions(
    gs: &GameState,
    actions: &[Action],
    keep: Vec<usize>,
    me: u8,
    db: &CardDatabase,
) -> Vec<usize> {
    let stage = gs.seat_player(me).stage.stage;
    let empty_count = stage.iter().filter(|&&c| c < 0).count();
    if empty_count <= 1 {
        return keep;
    }
    let center_empty = stage[1] < 0;
    let mut seen_empty_card: smallvec::SmallVec<[i16; 8]> = smallvec::SmallVec::new();
    let mut filtered = Vec::with_capacity(keep.len());
    for idx in keep {
        let act = &actions[idx];
        if act.action_type == ActionType::PlayMemberToStage {
            if let (Some(cid), Some(slot)) = (
                act.parameters.as_ref().and_then(|p| p.card_id),
                act.parameters.as_ref().and_then(|p| p.stage_area_index),
            ) {
                let s_idx = usize::from(slot);
                if s_idx < 3 && stage[s_idx] < 0 {
                    let slot_sensitive = db.get_card(cid).is_some_and(|c| {
                        c.ability.contains("センター")
                            || c.ability.contains("左")
                            || c.ability.contains("右")
                    });
                    if !slot_sensitive {
                        if center_empty && s_idx != 1 {
                            continue;
                        }
                        if seen_empty_card.contains(&cid) {
                            continue;
                        }
                        seen_empty_card.push(cid);
                    }
                }
            }
        }
        filtered.push(idx);
    }
    filtered
}

fn dag_empty_slot_dedup() -> bool {
    variant::env_once!(bool, !variant::env_flag("V15_OLD_EMPTY_DEDUP"))
}

/// Advance an end-of-Main clone cleanly to the start of `me`'s NEXT turn Main
/// phase (without peeking at the unknown next-turn draw): increments turn,
/// resets once-per-turn / deployed-this-turn flags so members played this turn
/// become legal Baton targets, reactivates stage + energy, adds +1 energy, and
/// refreshes Constant abilities.
fn advance_to_next_turn_main(sim: &GameState, me: u8) -> GameState {
    let mut next = clone_for_search(sim);
    next.turn_number = next.turn_number.saturating_add(1);
    next.reset_keyword_tracking();
    // reset_keyword_tracking no longer clears baton history (it runs twice
    // per round in the real engine); this helper is already a true turn
    // rollover, so keep the previous no-stale-baton behaviour for the solver.
    next.clear_baton_touch_tracking();
    {
        let p = next.seat_player_mut(me);
        p.deployed_this_turn.clear();
        p.debut_count_this_turn = 0;
        p.activate_all_energy_exclude(0);
        let _ = p.draw_energy();
    }
    let stage_ids = next.seat_player(me).stage.stage;
    for cid in stage_ids {
        if cid >= 0 {
            next.mods.add_orientation_modifier(cid, "active");
        }
    }
    next.current_phase = Phase::Main;
    crate::turn::TurnEngine::check_timing(&mut next);
    next
}

/// Richer O(1) rollout board score (`V18_RICH_FAST_LEAF=1`): adds `v15`'s
/// `hand_v` (live/member card advantage for draw/tutor/recovery engines),
/// `hand_unlock_bonus` (4->9->13->15 Baton ladder reachability), and
/// `-0.020 * opp_blades` disruption to `cheap_next_board_score` at ~0.2 us cost.
fn rich_fast_board_score(sim: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let p = sim.seat_player(me);
    let (hearts_i, board_hearts) = v8_model::hearts_and_pool(sim, me, db);
    let hearts = hearts_i as f64;
    let blades = v8_model::active_blades(sim, me, db) as f64;
    let opp_blades = v8_model::active_blades(sim, 1 - me, db) as f64;
    let stage_cost = v8_model::stage_cost(sim, me, db) as f64;
    let total_energy = p.energy_zone.cards.len() as f64;
    let next_energy = (p.energy_zone.cards.len() as i32 + 1).min(12);
    let max_stage_cost = p
        .stage
        .stage
        .iter()
        .filter(|&&c| c >= 0)
        .filter_map(|&c| db.get_card(c).and_then(|card| card.cost))
        .map(i32::from)
        .max()
        .unwrap_or(0);
    let next_budget = next_energy + max_stage_cost;

    let mut best_color_match = 0.0f64;
    let mut best_unlocked_hand_cost = 0i32;
    let mut lives = 0usize;
    let mut hand_v = 0.0f64;
    for &cid in &p.hand.cards {
        let Some(card) = db.get_card(cid) else { continue };
        match card.card_type {
            CardType::Live => {
                lives += 1;
                hand_v += if lives <= 2 { 0.045 } else { 0.012 };
                let need = v8_model::life_need(sim, cid);
                let mut total_req = 0i32;
                let mut covered = 0i32;
                for c in 1..=6 {
                    let req = i32::from(need[c].max(0));
                    total_req += req;
                    covered += req.min(i32::from(board_hearts[c].max(0)));
                }
                if total_req > 0 {
                    let rem = (total_req - covered).max(0);
                    covered += rem.min(i32::from(board_hearts[7].max(0)));
                    best_color_match = best_color_match.max(covered as f64 / total_req as f64);
                }
            }
            CardType::Member => {
                let c = i32::from(card.cost.unwrap_or(0));
                if c > max_stage_cost && c <= next_budget && c > best_unlocked_hand_cost {
                    best_unlocked_hand_cost = c;
                }
                let ab = if card.ability.trim().is_empty() { 0.0 } else { 0.004 };
                hand_v += 0.004 + ab;
            }
            CardType::Energy => {
                hand_v += 0.020;
            }
        }
    }

    let hand_unlock_bonus = if best_unlocked_hand_cost > next_energy {
        0.0075 * (best_unlocked_hand_cost as f64)
    } else {
        0.0
    };

    let (w_power, w_cost, w_color) = leaf_weights();
    w_power * (hearts + 0.75 * blades)
        + w_cost * stage_cost
        + 0.010 * (max_stage_cost as f64)
        + 0.065 * total_energy
        + w_color * best_color_match
        + hand_unlock_bonus
        + hand_v
        - 0.020 * opp_blades
}

fn cheap_next_board_score(sim: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let p = sim.seat_player(me);
    let hearts = v8_model::supply_hearts(sim, me, db) as f64;
    let blades = v8_model::active_blades(sim, me, db) as f64;
    let stage_cost = v8_model::stage_cost(sim, me, db) as f64;
    let total_energy = p.energy_zone.cards.len() as f64;
    let max_stage_cost = p
        .stage
        .stage
        .iter()
        .filter(|&&c| c >= 0)
        .filter_map(|&c| db.get_card(c).and_then(|card| card.cost))
        .map(i32::from)
        .max()
        .unwrap_or(0) as f64;

    let board_hearts = v8_model::board_pool(sim, me, db);
    let mut best_color_match = 0.0f64;
    for &cid in &p.hand.cards {
        if db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live) {
            let need = v8_model::life_need(sim, cid);
            let mut total_req = 0i32;
            let mut covered = 0i32;
            for c in 1..=6 {
                let req = i32::from(need[c].max(0));
                total_req += req;
                covered += req.min(i32::from(board_hearts[c].max(0)));
            }
            if total_req > 0 {
                let rem = (total_req - covered).max(0);
                covered += rem.min(i32::from(board_hearts[7].max(0)));
                best_color_match = best_color_match.max(covered as f64 / total_req as f64);
            }
        }
    }

    let (w_power, w_cost, w_color) = leaf_weights();

    w_power * (hearts + 0.75 * blades)
        + w_cost * stage_cost
        + 0.010 * max_stage_cost
        + 0.065 * total_energy
        + w_color * best_color_match
}

/// Which evaluator the 2-turn lookahead applies to the simulated NEXT turn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NextTurnEval {
    /// `v11` default: a scalar board-stat proxy (`cheap_next_board_score`).
    /// Ignores whether the next-turn board can actually pass its live check.
    BoardProxy,
    /// `v13`: the exact end-of-Main leaf (`evaluate_end_of_main`) — exact
    /// `live_solver` pass probability + yell-score distribution on the simulated
    /// T+1 board, plus board development. Zero rollout noise.
    ExactLive,
}

/// Which 2-turn rerank the current generation uses, with an explicit env
/// override taking precedence so every arm stays a single-variable A/B.
///
/// `0` = `v14`'s `val1 + w*next_v`; `1` = `v15`'s difference form (measured
/// bit-identical no-op); `2` = rerank off (`v15` default); `3` = `v16`'s
/// policy-consistent T+1 continuation value.
pub fn lookahead_mode() -> u8 {
    if let Some(mode) = std::env::var("V15_LA_MODE")
        .ok()
        .and_then(|v| v.parse::<u8>().ok())
        .filter(|m| *m <= 3)
    {
        return mode;
    }
    let gen = variant::current();
    // `== GEN_V16`, not `>=`: v16's policy lookahead is a measured-negative
    // ablation seat, and later generations (v17) build on v15, not on it.
    if gen == GEN_V16 {
        3
    } else if gen >= GEN_V15 {
        2
    } else {
        0
    }
}

/// Fast 2-step greedy simulation of `me`'s NEXT turn Main phase (using only
/// known cards already in hand/waitroom/stage) to measure real 2-turn Baton
/// chains, energy-untap combos (e.g. 4->7 Emma->2), and recovery payoffs.
fn simulate_next_turn_value(
    sim: &GameState,
    me: u8,
    db: &CardDatabase,
    eval: NextTurnEval,
) -> f64 {
    let mut cur = advance_to_next_turn_main(sim, me);
    // The T+1 start-of-Main deck multiset. `advance_to_next_turn_main` only
    // draws an energy card, so this is the exact T+1 deck; feeding it back as
    // the root deck keeps any simulated draw/mill inside the greedy search
    // from perturbing the hypergeometric pass DP.
    let next_deck = cur.seat_player(me).main_deck.cards.clone();
    let next_refreshed = cur.seat_player(me).deck_refreshed_this_turn;

    let score_of = |st: &GameState| -> f64 {
        match eval {
            NextTurnEval::BoardProxy => cheap_next_board_score(st, me, db),
            NextTurnEval::ExactLive => {
                evaluate_end_of_main(st, Some(&next_deck), next_refreshed, me, db)
            }
        }
    };

    let mut best_score = score_of(&cur);

    for _step in 0..2 {
        if cur.current_phase != Phase::Main || cur.has_pending_choice() {
            break;
        }
        let acts = game_setup::generate_possible_actions(&cur);
        let keep = deduplicate_main_actions(&acts);
        let mut ranked: Vec<(usize, i32)> = keep
            .into_iter()
            .filter(|&i| acts[i].action_type != ActionType::Pass)
            .map(|i| {
                let p = acts[i].parameters.as_ref();
                let card_score = p
                    .and_then(|x| x.card_id)
                    .and_then(|cid| db.get_card(cid))
                    .map(|c| i32::from(c.cost.unwrap_or(0)) * 2 + i32::from(c.blade) * 2)
                    .unwrap_or(0);
                let prio = if acts[i].action_type == ActionType::UseAbility {
                    card_score + 6
                } else {
                    card_score
                };
                (i, prio)
            })
            .collect();
        if ranked.is_empty() {
            break;
        }
        ranked.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        ranked.truncate(6);

        let mut step_best_state: Option<GameState> = None;
        let mut step_best_score = best_score;
        for (a_idx, _) in ranked {
            let mut child = clone_for_search(&cur);
            if crate::bin_common::execute_and_settle(&mut child, &acts[a_idx]).is_err() {
                continue;
            }
            settle_main_clone(&mut child, me);
            let sc = score_of(&child);
            if sc > step_best_score + 1e-6 {
                step_best_score = sc;
                step_best_state = Some(child);
            }
        }
        if let Some(next_s) = step_best_state {
            cur = next_s;
            best_score = step_best_score;
        } else {
            break;
        }
    }

    best_score
}

/// `v16` policy-consistent T+1 value.
///
/// The greedy rollout above ranks T+1 actions by `cost*2 + blade*2` and then
/// re-optimises from scratch, so it converges to the same board from different
/// T roots (v15 proved this: the difference-form rerank was bit-identical at
/// three weights). Here the T+1 turn is instead played by the SAME DAG value
/// function that decides the real turn — `top_root_candidates` scores every
/// T+1 root action with `evaluate_end_of_main` — and only the resulting
/// terminal board is scored. That makes `next_v` conditional on the T root's
/// board instead of washing the root's effect away.
fn simulate_next_turn_policy_value(state: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let mut cur = advance_to_next_turn_main(state, me);
    let next_deck = cur.seat_player(me).main_deck.cards.clone();
    let next_refreshed = cur.seat_player(me).deck_refreshed_this_turn;
    let score = |st: &GameState| evaluate_end_of_main(st, Some(&next_deck), next_refreshed, me, db);

    if cur.current_phase != Phase::Main || cur.has_pending_choice() {
        return score(&cur);
    }
    let acts = game_setup::generate_possible_actions(&cur);
    if acts.len() <= 1 {
        return score(&cur);
    }

    let best = top_root_candidates(&cur, &acts, me, 1).into_iter().next();
    match best {
        Some((idx, best_val)) if idx < acts.len() => {
            // Never score an unexecutable T+1 action on the untouched board:
            // that was exactly how an illegal 渡辺曜 起動 won a root vote and
            // then failed in the arena (audit_1SMJT2 g3 d42).
            let mut next = clone_for_search(&cur);
            if crate::bin_common::execute_and_settle(&mut next, &acts[idx]).is_err() {
                return score(&cur);
            }
            cur = next;
            settle_main_clone(&mut cur, me);
            let terminal = score(&cur);
            log::debug!(
                "v16 policy_la t{} me{} acts={} t1_idx={} t1_val={:.4} terminal={:.4}",
                cur.turn_number,
                me,
                acts.len(),
                idx,
                best_val,
                terminal,
            );
            terminal
        }
        other => {
            log::debug!(
                "v16 policy_la t{} me{} acts={} no_candidate={}",
                cur.turn_number,
                me,
                acts.len(),
                other.is_none(),
            );
            score(&cur)
        }
    }
}

/// Exact 1-turn transposition-deduplicated Main-phase solver (with 2-turn
/// lookahead on the top-4 root branches during turns 1..=5).
/// Worlds from `V16_DAG_WORLD_FILE` whose root matches the current decision.
///
/// A world set is produced for one decision; applying it to a different one
/// would search the wrong position. The gate is the turn, the phase and the
/// acting seat's hand - exact identity of the information set we can check
/// cheaply. The file is read once per process.
#[cfg(feature = "serde_support")]
fn world_file_matching(gs: &GameState, me: u8) -> Option<Vec<crate::bot::reach::WeightedWorld>> {
    use std::sync::OnceLock;
    static CACHE: OnceLock<Option<Vec<crate::bot::reach::WeightedWorld>>> = OnceLock::new();
    let all = CACHE.get_or_init(|| {
        let path = std::env::var("V16_DAG_WORLD_FILE").ok()?;
        crate::bot::reach::read_world_set(std::path::Path::new(&path)).ok()
    });
    let all = all.as_ref()?;
    let same_hand = |a: &[i16], b: &[i16]| -> bool {
        if a.len() != b.len() {
            return false;
        }
        let mut x = a.to_vec();
        let mut y = b.to_vec();
        x.sort_unstable();
        y.sort_unstable();
        x == y
    };
    let my_hand = &gs.seat_player(me).hand.cards;
    let matching: Vec<_> = all
        .iter()
        .filter(|w| {
            w.state.turn_number == gs.turn_number
                && w.state.current_phase == gs.current_phase
                && same_hand(&w.state.seat_player(me).hand.cards, my_hand)
        })
        .cloned()
        .collect();
    if let Some(first) = all.first() {
        log::debug!(
            "V16 world-file: file_worlds={} gs(turn={} me={} phase={:?} hand={}) world(turn={} phase={:?} hand={}) turn_eq={} phase_eq={} hand_eq={} matched={}",
            all.len(),
            gs.turn_number,
            me,
            gs.current_phase,
            my_hand.len(),
            first.state.turn_number,
            first.state.current_phase,
            first.state.seat_player(me).hand.cards.len(),
            first.state.turn_number == gs.turn_number,
            first.state.current_phase == gs.current_phase,
            same_hand(&first.state.seat_player(me).hand.cards, my_hand),
            matching.len()
        );
    }
    if matching.len() >= 2 {
        Some(matching)
    } else {
        None
    }
}

/// `V16_VALUE_HEAD`: a persisted linear value head over public features,
/// loaded once per process. `V16_VALUE_HEAD_ONLY=1` makes it the Main policy
/// (a distilled, much faster stand-in for the DAG) - that is the A/B arm, not
/// the shipped default.
#[cfg(feature = "serde_support")]
fn value_head() -> Option<&'static crate::bot::reach::LinearValueHead> {
    use std::sync::OnceLock;
    static HEAD: OnceLock<Option<crate::bot::reach::LinearValueHead>> = OnceLock::new();
    HEAD.get_or_init(|| {
        let path = std::env::var("V16_VALUE_HEAD").ok()?;
        crate::bot::reach::read_value_head(std::path::Path::new(&path)).ok()
    })
    .as_ref()
}

/// `V16_POLICY_HEAD`: a persisted linear policy head trained by cross-entropy
/// on regret-matched DAG root values. `V16_POLICY_HEAD_ONLY=1` makes it the
/// Main policy - the P5 A/B arm, not the shipped default.
#[cfg(feature = "serde_support")]
fn policy_head() -> Option<&'static crate::bot::reach::LinearPolicyHead> {
    use std::sync::OnceLock;
    static HEAD: OnceLock<Option<crate::bot::reach::LinearPolicyHead>> = OnceLock::new();
    HEAD.get_or_init(|| {
        let path = std::env::var("V16_POLICY_HEAD").ok()?;
        crate::bot::reach::read_policy_head(std::path::Path::new(&path)).ok()
    })
    .as_ref()
}

pub fn choose_main_action(gs: &GameState, actions: &[Action], me: u8) -> Action {
    // `V16_VALUE_HEAD_PRIOR`: order root actions by the persisted head's
    // prediction, using each action's ORIGINAL index (the head was trained on
    // that ordering). The action SET is unchanged, so the exact DAG still
    // decides the value; only exploration order and near-tie resolution move.
    #[cfg(feature = "serde_support")]
    let prior_ordered: Vec<Action>;
    #[cfg(feature = "serde_support")]
    let actions: &[Action] = if std::env::var_os("V16_VALUE_HEAD_PRIOR").is_some() {
        if let Some(head) = value_head() {
            let observation = crate::bot::observation::PublicObservation::from_state(gs, me);
            let mut idx: Vec<usize> = (0..actions.len()).collect();
            idx.sort_by(|&a, &b| {
                head.predict(&observation, b)
                    .total_cmp(&head.predict(&observation, a))
            });
            // `V16_VALUE_HEAD_TOP=k`: keep the head's top-k roots, plus Pass
            // (dropping Pass would remove the option to stop playing at all).
            let keep: usize = std::env::var("V16_VALUE_HEAD_TOP")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(usize::MAX);
            if keep < idx.len() {
                let pass_pos = actions.iter().position(|a| a.action_type == ActionType::Pass);
                idx.truncate(keep);
                if let Some(p) = pass_pos {
                    if !idx.contains(&p) {
                        idx.push(p);
                    }
                }
            }
            prior_ordered = idx.iter().map(|&i| actions[i].clone()).collect();
            &prior_ordered
        } else {
            actions
        }
    } else {
        actions
    };
    choose_main_action_with(gs, actions, me, NextTurnEval::BoardProxy)
}

/// Fast-width 3-pass `v15` Main-phase DAG (3x3x2 instead of 5x5x4) for inner
/// rollout steps inside `v18`. Preserves exact `v15` `evaluate_end_of_main`
/// leaves and multi-step Baton/ability combos at ~2.5x lower cost.
pub fn choose_main_action_narrow(gs: &GameState, actions: &[Action], me: u8) -> Action {
    if actions.len() <= 1 || gs.current_phase != Phase::Main || gs.has_pending_choice() {
        return crate::bot::strategy_v8::choose_action(gs, actions, me);
    }
    let _rng = RngGuard::new();
    let db = &gs.card_database;
    let fair_root = make_fair_search_root(gs, me);
    let world0 = run_dag_world_inner(&fair_root, actions, me, db, false, true);
    actions[world0.best_root_idx].clone()
}

/// `v13`: identical DAG, but the 2-turn lookahead prices the simulated next
/// turn with the exact `live_solver` check EV instead of a board proxy.
pub fn choose_main_action_exact(gs: &GameState, actions: &[Action], me: u8) -> Action {
    choose_main_action_with(gs, actions, me, NextTurnEval::ExactLive)
}

fn choose_main_action_with(
    gs: &GameState,
    actions: &[Action],
    me: u8,
    next_eval: NextTurnEval,
) -> Action {
    if actions.len() <= 1 || gs.current_phase != Phase::Main || gs.has_pending_choice() {
        return crate::bot::strategy_v8::choose_action(gs, actions, me);
    }

    let _rng = RngGuard::new();
    let db = &gs.card_database;
    // Permanent diagnostic: `V15_TRACE_VALUES=1` + RUST_LOG=debug prints the
    // root candidate values and decomposition for one decision. Off by default.
    static TRACE_VALUES: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *TRACE_VALUES.get_or_init(|| variant::env_flag("V15_TRACE_VALUES")) {
        for &(idx, total, lv, dv, hv) in ranked_main_candidates(gs, actions, me).iter().take(8) {
            let a = actions.get(idx);
            let cno = a
                .and_then(|x| x.parameters.as_ref())
                .and_then(|p| p.card_id)
                .and_then(|cid| db.get_card(cid))
                .map(|c| c.card_no.to_string())
                .unwrap_or_else(|| "-".into());
            // eprintln (not log::debug): SearchQuietGuard silences log macros
            // on this path. Diagnostic only; env-gated, never shipped ON.
            eprintln!(
                "V15VAL t{} me{} idx={} act={} card={} total={:.4} live={:.4} dev={:.4} hand={:.4}",
                gs.turn_number,
                me,
                idx,
                a.map(|x| format!("{:?}", x.action_type)).unwrap_or_else(|| "?".into()),
                cno,
                total, lv, dv, hv
            );
        }
    }
    let fair_root = make_fair_search_root(gs, me);
    let root_hand_len = fair_root.seat_player(me).hand.cards.len();

    let need_root_states = gs.turn_number <= 5
        && lookahead_mode() != 2
        && !variant::env_once!(bool, std::env::var("V11_NO_LOOKAHEAD").as_deref() == Ok("1"));
    let world0 = run_dag_world(&fair_root, actions, me, db, need_root_states);

    // Head-only arm: the persisted value head picks the root action instead of
    // the DAG. It was trained on root values, so this is the semantically
    // correct place to use it.
    #[cfg(feature = "serde_support")]
    if std::env::var_os("V16_VALUE_HEAD_ONLY").is_some() {
        if let Some(head) = value_head() {
            let observation = crate::bot::observation::PublicObservation::from_state(gs, me);
            if let Some(best) = (0..actions.len()).max_by(|&a, &b| {
                head.predict(&observation, a)
                    .total_cmp(&head.predict(&observation, b))
            }) {
                log::debug!(
                    "V16 value-head pick={} of {} (turn {})",
                    best,
                    actions.len(),
                    gs.turn_number
                );
                return actions[best].clone();
            }
        }
    }

    // P5 head-only arm: the policy head trained on regret-matched root values
    // picks the root action. Same placement as the value-head arm.
    #[cfg(feature = "serde_support")]
    if std::env::var_os("V16_POLICY_HEAD_ONLY").is_some() {
        if let Some(head) = policy_head() {
            let observation = crate::bot::observation::PublicObservation::from_state(gs, me);
            let key = |a: usize| crate::bot::reach::ActionKey {
                action_type: crate::bot::encoding::action_type_index(&actions[a].action_type)
                    .unwrap_or(crate::bot::encoding::ACTION_TYPE_UNENCODED),
                card_cost: actions[a]
                    .parameters
                    .as_ref()
                    .and_then(|p| p.card_id)
                    .and_then(|cid| db.get_card(cid))
                    .and_then(|c| c.cost)
                    .map(i16::from)
                    .unwrap_or(-1),
            };
            if let Some(best) = (0..actions.len()).max_by(|&a, &b| {
                head.score(&observation, key(a))
                    .total_cmp(&head.score(&observation, key(b)))
            }) {
                log::debug!(
                    "V16 policy-head pick={} of {} (turn {})",
                    best,
                    actions.len(),
                    gs.turn_number
                );
                return actions[best].clone();
            }
        }
    }

    // P3 target capture: the root scores ARE the search's counterfactual
    // values for each action, so a supervised value head can be trained on the
    // distribution the search actually visits. Appended, never read here.
    #[cfg(feature = "serde_support")]
    if let Ok(path) = std::env::var("V16_VALUE_TARGETS") {
        if !world0.root_scores.is_empty() {
            use std::sync::atomic::{AtomicU32, Ordering};
            static DECISION_ID: AtomicU32 = AtomicU32::new(0);
            let decision_id = DECISION_ID.fetch_add(1, Ordering::Relaxed);
            let observation = crate::bot::observation::PublicObservation::from_state(gs, me);
            let targets: Vec<crate::bot::reach::ValueTarget> = world0
                .root_scores
                .iter()
                .map(|&(idx, total, _, _, _)| crate::bot::reach::ValueTarget {
                    decision_id,
                    observation: observation.clone(),
                    action_index: idx,
                    action_type: actions
                        .get(idx)
                        .and_then(|a| crate::bot::encoding::action_type_index(&a.action_type))
                        .unwrap_or(crate::bot::encoding::ACTION_TYPE_UNENCODED),
                    card_cost: actions
                        .get(idx)
                        .and_then(|a| a.parameters.as_ref())
                        .and_then(|p| p.card_id)
                        .and_then(|cid| db.get_card(cid))
                        .and_then(|c| c.cost)
                        .map(i16::from)
                        .unwrap_or(-1),
                    value: total,
                })
                .collect();
            let _ =
                crate::bot::reach::append_value_targets(std::path::Path::new(&path), &targets);
        }
    }

    if !need_root_states {
        // `V16_DAG_WORLD_FILE`: evaluate a fixed set of determinized worlds
        // (with their reach weights) instead of sampling fresh ones, so a
        // uniform-vs-weighted comparison sees the SAME worlds in both arms.
        // `V16_DAG_WORLD_UNIFORM=1` overrides the weights to uniform.
        #[cfg(feature = "serde_support")]
        if std::env::var_os("V16_DAG_WORLD_FILE").is_some() {
            let matched = world_file_matching(gs, me);
            log::debug!(
                "V16 world-file branch turn={} me={} matched={}",
                gs.turn_number,
                me,
                matched.as_ref().map_or(0, Vec::len)
            );
            if let Some(worlds) = matched {
            let uniform = std::env::var_os("V16_DAG_WORLD_UNIFORM").is_some();
            let weights: Vec<f64> = worlds
                .iter()
                .map(|w| if uniform { 1.0 } else { w.weight })
                .collect();
            let per_world: Vec<Vec<(usize, f64)>> = worlds
                .iter()
                .map(|w| {
                    run_dag_world(&w.state, actions, me, db, false)
                        .root_scores
                        .iter()
                        .map(|&(idx, total, _, _, _)| (idx, total))
                        .collect()
                })
                .collect();
            let averaged = crate::bot::reach::weighted_average(&per_world, &weights);
            if let Some((idx, _)) = averaged.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
                if *idx < actions.len() {
                    log::debug!(
                        "V16 world-file worlds={} uniform={} pick={}",
                        worlds.len(),
                        uniform,
                        idx
                    );
                    return actions[*idx].clone();
                }
            }
            }
        }
        // `V16_DAG_WORLDS=k` (2..=3): average the root values over k fair
        // determinization worlds instead of trusting one. The measured
        // flatness (58% of decisions within 0.05) is partly SAMPLING noise
        // from a single world; averaging trades k x leaf cost for a
        // lower-noise value. Default 1 - the shipped path is unchanged.
        static DAG_WORLDS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let worlds_n = *DAG_WORLDS.get_or_init(|| {
            std::env::var("V16_DAG_WORLDS")
                .ok()
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, 3)
        });
        if worlds_n <= 1 {
            return actions[world0.best_root_idx].clone();
        }
        let mut sums: Vec<(usize, f64, u32)> = Vec::new();
        let mut fold = |world: &DagWorld, sums: &mut Vec<(usize, f64, u32)>| {
            for &(idx, total, _, _, _) in &world.root_scores {
                if let Some(e) = sums.iter_mut().find(|e| e.0 == idx) {
                    e.1 += total;
                    e.2 += 1;
                } else {
                    sums.push((idx, total, 1));
                }
            }
        };
        fold(&world0, &mut sums);
        for _ in 1..worlds_n {
            let fr = make_fair_search_root(gs, me);
            let w = run_dag_world(&fr, actions, me, db, false);
            fold(&w, &mut sums);
        }
        let best = sums
            .iter()
            .map(|e| (e.0, e.1 / f64::from(e.2)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|e| e.0)
            .unwrap_or(world0.best_root_idx);
        return actions[best].clone();
    }
    let best_root_idx = apply_lookahead(
        gs,
        actions,
        me,
        next_eval,
        &fair_root,
        world0.root_best,
        world0.best_root_idx,
        root_hand_len,
    );
    actions[best_root_idx].clone()
}

/// One fair-permutation world's 3-pass Main DAG.
struct DagWorld {
    /// Best end-of-Main `(root_action_idx, value, state)` reached under each
    /// distinct root action, in first-recorded order. Populated only when
    /// the caller requested tracked states.
    root_best: Vec<(usize, f64, GameState)>,
    /// `(root_action_idx, total, live_v, dev_v, hand_v)` per distinct root,
    /// best total per root, first-recorded order — recorded
    /// UNCONDITIONALLY at score time (S1), so scalar consumers never pay
    /// for state clones or a second leaf evaluation. `total` may exceed
    /// the parts sum only under `V15_RECOVER_LIVE` (bonus is total-only).
    root_scores: Vec<(usize, f64, f64, f64, f64)>,
    /// `v15`'s pick: first strictly-better (`> +1e-6`) root in exploration order.
    best_root_idx: usize,
}

fn run_dag_world(
    fair_root: &GameState,
    actions: &[Action],
    me: u8,
    db: &CardDatabase,
    track_root_states: bool,
) -> DagWorld {
    run_dag_world_inner(fair_root, actions, me, db, track_root_states, false)
}

fn run_dag_world_inner(
    fair_root: &GameState,
    actions: &[Action],
    me: u8,
    db: &CardDatabase,
    track_root_states: bool,
    force_fast: bool,
) -> DagWorld {
    // Everything below operates on a determinized clone, never the real game:
    // world code legitimately reuses one id for several copies (see
    // `zones::SimGuard`), so the conservation probe must stay quiet here.
    let _sim = crate::core::zones::SimGuard::enter();
    let root_deck = fair_root.seat_player(me).main_deck.cards.clone();
    let root_refreshed = fair_root.seat_player(me).deck_refreshed_this_turn;

    let pass_idx = actions
        .iter()
        .position(|a| a.action_type == ActionType::Pass);

    // One leaf evaluation, used twice. This used to be two identical calls
    // (`evaluate_end_of_main_parts` for the root dev value and
    // `evaluate_end_of_main` for the root's own score), i.e. a whole extra
    // Live-Set solve per Main decision — the single most expensive leaf in the
    // turn, paid twice for no reason. Same numbers, one call.
    let root_parts = {
        let _t = crate::timer::Timer::start("dag::root_leaf");
        let mut parts = evaluate_end_of_main_parts(fair_root, Some(&root_deck), root_refreshed, me, db);
        // Same head term the child leaves get, so the root and the leaves are
        // priced consistently under `V16_VALUE_HEAD_LEAF`.
        parts.2 += value_head_leaf_term(fair_root, me);
        parts
    };
    let root_dev = root_parts.1;
    ROOT_DEV.with(|r| *r.borrow_mut() = Some(root_dev));

    let root_keep_all = if dag_empty_slot_dedup() {
        collapse_empty_slot_actions(fair_root, actions, deduplicate_main_actions(actions), me, db)
    } else {
        deduplicate_main_actions(actions)
    };
    let root_keep = if dag_faster() {
        narrow_dag_roots(&root_keep_all, actions, db, pass_idx)
    } else {
        root_keep_all
    };
    let mut best_root_idx = pass_idx.unwrap_or(root_keep[0]);
    // `V15_MATCHPOINT=1` reads `ROOT_DEV` inside the leaf, and the original code
    // evaluated the root twice ON PURPOSE under that arm: the first call (with
    // the previous decision's root dev still installed) produced the new
    // `root_dev`, the second (with it installed) produced the centred score. Keep
    // that order exactly when the arm is on; the shipped path takes the single
    // call and simply sums the parts, which is what the second call computed.
    let mut best_root_val = if matchpoint_on() {
        ROOT_DEV.with(|r| *r.borrow_mut() = Some(root_dev));
        evaluate_end_of_main(fair_root, Some(&root_deck), root_refreshed, me, db)
    } else {
        root_parts.0 + root_parts.1 + root_parts.2
    };

    // Track the best end-of-Main (val, state) achieved under each distinct root
    // action only when a caller needs per-root terminal states (lookahead / UI).
    // `v15` skips this completely, saving dozens of `GameState::clone()`s per turn.
    let mut root_best: Vec<(usize, f64, GameState)> = if track_root_states {
        let mut rb = Vec::with_capacity(root_keep.len() + 1);
        rb.push((best_root_idx, best_root_val, clone_for_search(&fair_root)));
        rb
    } else {
        Vec::new()
    };
    // Scalars recorded unconditionally (S1); states cloned only when
    // tracking was requested. Both vecs share first-recorded order and
    // the strictly-greater update rule, so positions stay aligned.
    // The Pass entry's parts are `root_parts` (first root evaluation) —
    // under `V15_MATCHPOINT` its total is the second, centred call,
    // matching what the old post-hoc re-evaluation reported.
    let mut root_scores: Vec<(usize, f64, f64, f64, f64)> =
        vec![(best_root_idx, best_root_val, root_parts.0, root_parts.1, root_parts.2)];
    let record_root = |rb: &mut Vec<(usize, f64, GameState)>,
                       scores: &mut Vec<(usize, f64, f64, f64, f64)>,
                       r: usize,
                       v: f64,
                       parts: (f64, f64, f64),
                       s: &GameState| {
        if let Some(entry) = scores.iter_mut().find(|(idx, _, _, _, _)| *idx == r) {
            if v > entry.1 {
                *entry = (r, v, parts.0, parts.1, parts.2);
            }
        } else {
            scores.push((r, v, parts.0, parts.1, parts.2));
        }
        // `DAG_DEBUG` leaf-state dump: the parts alone cannot distinguish "two
        // different cards really are symmetric" from "two orderings converged
        // on the same end state" or "a stat was never counted". One line per
        // recorded root update carries the whole priced board, so a tie can be
        // judged from the dump instead of re-deriving it. Off by default.
        if std::env::var_os("DAG_DEBUG").is_some() {
            let pl = s.seat_player(me);
            let stage: Vec<i16> = pl.stage.stage.iter().copied().filter(|&c| c >= 0).collect();
            let (h, pool) = crate::bot::v8_model::hearts_and_pool(s, me, db);
            let bl = crate::bot::v8_model::active_blades(s, me, db);
            eprintln!(
                "DAGDBG-STATE root={} act={:?} v={:.3} stage={:?} hearts={} pool={:?} blades={} energy={}/{} waitroom={:?} hand={:?}",
                r,
                actions[r].action_type,
                v,
                stage,
                h,
                pool,
                bl,
                pl.energy_zone.active_count(),
                pl.energy_zone.cards.len(),
                pl.waitroom.cards,
                pl.hand.cards,
            );
        }
        if !track_root_states {
            return;
        }
        if let Some(entry) = rb.iter_mut().find(|(idx, _, _)| *idx == r) {
            if v > entry.1 {
                entry.1 = v;
                entry.2 = clone_for_search(s);
            }
        } else {
            rb.push((r, v, clone_for_search(s)));
        }
    };

    let mut visited: HashSet<MainStateKey> = HashSet::with_capacity(64);
    visited.insert(state_key(&fair_root, me, db));

    // Pass 1: evaluate EVERY distinct non-Pass root action at depth 1.
    let mut root_children: Vec<(usize, f64, GameState)> = Vec::with_capacity(root_keep.len());
    for &r_idx in &root_keep {
        if actions[r_idx].action_type == ActionType::Pass {
            continue;
        }
        // `V15_CHOICE_BRANCH=1`: a root action that opens a choice is expanded
        // into several distinct choice branches instead of being collapsed to
        // one v8 pick. This is the BP08 ability-theft / modal-登場 lever.
        static CHOICE_BRANCH: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let choice_branch = *CHOICE_BRANCH.get_or_init(|| variant::env_flag("V15_CHOICE_BRANCH"));

        let mut base_child = {
            let _t = crate::timer::Timer::start("dag::p1_clone");
            clone_for_search(&fair_root)
        };
        {
            let _t = crate::timer::Timer::start("dag::p1_exec");
            // An unexecutable root must not be scored on the untouched fair
            // root — that would let the bot vote for an action the engine
            // refuses (audit_1SMJT2 g3 d42).
            if crate::bin_common::execute_and_settle(&mut base_child, &actions[r_idx]).is_err() {
                continue;
            }
        }

        let mut branch_states: Vec<GameState> = Vec::new();
        let mut explicitly_branched = false;
        if choice_branch && base_child.has_pending_choice() {
            let choice_acts = game_setup::generate_possible_actions(&base_child);
            for ci in dedup_choice_indices(&choice_acts, 4) {
                let mut branch = take_pooled_raw(&base_child);
                if crate::bin_common::execute_and_settle(&mut branch, &choice_acts[ci]).is_err() {
                    continue;
                }
                settle_main_clone(&mut branch, me);
                if branch.current_phase == Phase::Main && !branch.has_pending_choice() {
                    branch_states.push(branch);
                    explicitly_branched = true;
                }
            }
        }
        if !explicitly_branched {
            settle_main_clone(&mut base_child, me);
            branch_states.push(base_child);
        }

        for mut child in branch_states {
            let c_key = {
                let _t = crate::timer::Timer::start("dag::state_key");
                state_key(&child, me, db)
            };
            let parts = {
                let _t = crate::timer::Timer::start("dag::p1_leaf");
                evaluate_end_of_main_rooted_parts(&mut child, &root_deck, root_refreshed, me, db)
            };
            let mut val = parts.0 + parts.1 + parts.2;
            // `V15_RECOVER_LIVE=1` (default OFF): the sacrifice-to-recover 起動
            // family (pb2-035, pb2-016, PR-026, sd1-009, bp8-017, …) is offered
            // ~200 times across the BP08 audits and taken only ~20. The leaf
            // sees the lost stage body but the recovered live card is worth
            // only 0.012 in hand_v. Credit ONLY a live card that actually
            // reached hand in this simulated child, so a failed recovery gets
            // nothing (unlike the old static V15_WAITROOM arm, which hurt 2K).
            static RECOVER_LIVE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
            if *RECOVER_LIVE.get_or_init(|| variant::env_flag("V15_RECOVER_LIVE"))
                && actions[r_idx].action_type == ActionType::UseAbility
            {
                let is_live = |cid: i16| {
                    db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live)
                };
                let root_lives = fair_root
                    .seat_player(me)
                    .hand
                    .cards
                    .iter()
                    .copied()
                    .filter(|&cid| is_live(cid))
                    .count();
                let child_lives = child
                    .seat_player(me)
                    .hand
                    .cards
                    .iter()
                    .copied()
                    .filter(|&cid| is_live(cid))
                    .count();
                if child_lives > root_lives {
                    val += 0.03 * f64::from((child_lives - root_lives) as u32);
                }
            }
            // Insert UNCONDITIONALLY: `explicitly_branched || visited.insert(c_key)`
            // short-circuits, so branched states were never recorded and a
            // later non-branched state with the same key was not skipped either
            // (and the branched state could be double-counted in Pass 2).
            let seen = visited.insert(c_key);
            let is_new = explicitly_branched || seen;
            record_root(&mut root_best, &mut root_scores, r_idx, val, parts, &child);
            if val > best_root_val + 1e-6 {
                best_root_val = val;
                best_root_idx = r_idx;
            }
            if is_new && child.current_phase == Phase::Main && !child.has_pending_choice() {
                root_children.push((r_idx, val, child));
            }
        }
    }

    // Pass 2: expand top-5 root branches purely by Pass-1 value, PLUS up to 2
    // net-energy-efficient setup plays (e.g. Baton into energy-untapping 7-cost
    // Emma), PLUS up to 2 hand-gaining `UseAbility` branches (e.g. 2-cost
    // sacrifice-to-recover from waitroom whose raw Pass-1 board score dips
    // before the recovered card or freed slot is used).
    let root_active_energy = fair_root.seat_player(me).energy_zone.active_count();
    let root_stage_cost = v8_model::stage_cost(&fair_root, me, db);
    let root_hand_len = fair_root.seat_player(me).hand.cards.len();
    root_children.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut pass2_nodes: Vec<(usize, f64, GameState)> = Vec::with_capacity(9);
    let mut extra_setup = 0usize;
    let mut extra_recover = 0usize;
    // `V16_DAG_WIDE=1` spends part of v15's freed budget on a wider in-turn
    // DAG. Default OFF so v15 stays bit-reproducible.
    let fast = force_fast || dag_fast();
    let wide = dag_wide() && !fast;
    let pass2_top = if fast { 3 } else if wide { 7 } else { 5 };
    for (idx, item) in root_children.into_iter().enumerate() {
        if idx < pass2_top {
            pass2_nodes.push(item);
        } else {
            let child_e = item.2.seat_player(me).energy_zone.active_count();
            let child_sc = v8_model::stage_cost(&item.2, me, db);
            let child_h = item.2.seat_player(me).hand.cards.len();
            let is_recover = actions[item.0].action_type == ActionType::UseAbility
                && child_h > root_hand_len;
            if is_recover && extra_recover < 2 {
                pass2_nodes.push(item);
                extra_recover += 1;
            } else if extra_setup < 2
                && child_e + 1 >= root_active_energy
                && child_sc > root_stage_cost
            {
                pass2_nodes.push(item);
                extra_setup += 1;
            }
        }
    }

    let max_followups = if fast { 3 } else if wide { 7 } else { 5 };
    let mut depth2_children: Vec<(usize, f64, GameState)> = Vec::with_capacity(35);
    for (r_idx, _, node) in pass2_nodes {
        let next_acts = {
            let _t = crate::timer::Timer::start("dag::gen_actions");
            game_setup::generate_possible_actions(&node)
        };
        let next_keep = if dag_empty_slot_dedup() {
            collapse_empty_slot_actions(&node, &next_acts, deduplicate_main_actions(&next_acts), me, db)
        } else {
            deduplicate_main_actions(&next_acts)
        };
        let mut scored_next: Vec<(usize, i32)> = next_keep
            .into_iter()
            .filter(|&i| next_acts[i].action_type != ActionType::Pass)
            .map(|i| (i, followup_priority(&next_acts[i], db)))

            .collect();
        scored_next.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        scored_next.truncate(max_followups);

        for (n_idx, _) in scored_next {
            let mut next_state = clone_for_search(&node);
            if crate::bin_common::execute_and_settle(&mut next_state, &next_acts[n_idx]).is_err() {
                continue;
            }
            settle_main_clone(&mut next_state, me);

            let n_key = state_key(&next_state, me, db);
            if !visited.insert(n_key) {
                continue;
            }
            let parts =
                evaluate_end_of_main_rooted_parts(&mut next_state, &root_deck, root_refreshed, me, db);
            let val = parts.0 + parts.1 + parts.2;
            record_root(&mut root_best, &mut root_scores, r_idx, val, parts, &next_state);
            if val > best_root_val + 1e-6 {
                best_root_val = val;
                best_root_idx = r_idx;
            }
            if next_state.current_phase == Phase::Main && !next_state.has_pending_choice() {
                depth2_children.push((r_idx, val, next_state));
            }
        }
    }

    // Pass 3: expand top-3 depth-2 states (up to 4 followups each) to depth 3
    // so 3-action turns (e.g. deploy -> baton -> deploy/activate on 6+ energy)
    // are planned end-to-end instead of greedily.
    depth2_children.sort_by(|a, b| b.1.total_cmp(&a.1));
    depth2_children.truncate(if fast { 2 } else if wide { 4 } else { 3 });

    // `V16_DAG_DEPTH4=1`: keep the depth-3 states so a fourth pass can expand
    // them (4-action turns). Off by default - keeping them costs a full
    // GameState per depth-3 node.
    let depth4 = dag_depth4();
    let mut depth3_children: Vec<(usize, f64, GameState)> = Vec::new();
    let max_depth3_followups = if fast { 2 } else if wide { 5 } else { 4 };
    for (r_idx, _, node) in depth2_children {
        let next_acts = {
            let _t = crate::timer::Timer::start("dag::gen_actions");
            game_setup::generate_possible_actions(&node)
        };
        let next_keep = if dag_empty_slot_dedup() {
            collapse_empty_slot_actions(&node, &next_acts, deduplicate_main_actions(&next_acts), me, db)
        } else {
            deduplicate_main_actions(&next_acts)
        };
        let mut scored_next: Vec<(usize, i32)> = next_keep
            .into_iter()
            .filter(|&i| next_acts[i].action_type != ActionType::Pass)
            .map(|i| (i, followup_priority(&next_acts[i], db)))
            .collect();
        scored_next.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        scored_next.truncate(max_depth3_followups);

        for (n_idx, _) in scored_next {
            let mut next_state = clone_for_search(&node);
            if crate::bin_common::execute_and_settle(&mut next_state, &next_acts[n_idx]).is_err() {
                continue;
            }
            settle_main_clone(&mut next_state, me);

            let n_key = state_key(&next_state, me, db);
            if !visited.insert(n_key) {
                continue;
            }
            let parts =
                evaluate_end_of_main_rooted_parts(&mut next_state, &root_deck, root_refreshed, me, db);
            let val = parts.0 + parts.1 + parts.2;
            record_root(&mut root_best, &mut root_scores, r_idx, val, parts, &next_state);
            if val > best_root_val + 1e-6 {
                best_root_val = val;
                best_root_idx = r_idx;
            }
            if depth4 && next_state.current_phase == Phase::Main && !next_state.has_pending_choice()
            {
                depth3_children.push((r_idx, val, next_state));
            }
        }
    }

    // Pass 4 (`V16_DAG_DEPTH4=1`): expand the top-2 depth-3 states with up to 3
    // followups, so 4-action turns are planned end-to-end. Same shape as the
    // passes above; the transposition set is shared, so nothing is re-priced.
    if depth4 {
        depth3_children.sort_by(|a, b| b.1.total_cmp(&a.1));
        depth3_children.truncate(2);
        for (r_idx, _, node) in depth3_children {
            let next_acts = {
                let _t = crate::timer::Timer::start("dag::gen_actions");
                game_setup::generate_possible_actions(&node)
            };
            let next_keep = if dag_empty_slot_dedup() {
                collapse_empty_slot_actions(
                    &node,
                    &next_acts,
                    deduplicate_main_actions(&next_acts),
                    me,
                    db,
                )
            } else {
                deduplicate_main_actions(&next_acts)
            };
            let mut scored_next: Vec<(usize, i32)> = next_keep
                .into_iter()
                .filter(|&i| next_acts[i].action_type != ActionType::Pass)
                .map(|i| (i, followup_priority(&next_acts[i], db)))
                .collect();
            scored_next.sort_unstable_by(|a, b| b.1.cmp(&a.1));
            scored_next.truncate(3);
            for (n_idx, _) in scored_next {
                let mut next_state = clone_for_search(&node);
                if crate::bin_common::execute_and_settle(&mut next_state, &next_acts[n_idx]).is_err()
                {
                    continue;
                }
                settle_main_clone(&mut next_state, me);
                let n_key = state_key(&next_state, me, db);
                if !visited.insert(n_key) {
                    continue;
                }
                let parts = evaluate_end_of_main_rooted_parts(
                    &mut next_state,
                    &root_deck,
                    root_refreshed,
                    me,
                    db,
                );
                let val = parts.0 + parts.1 + parts.2;
                record_root(&mut root_best, &mut root_scores, r_idx, val, parts, &next_state);
                if val > best_root_val + 1e-6 {
                    best_root_val = val;
                    best_root_idx = r_idx;
                }
            }
        }
    }

    ROOT_DEV.with(|r| *r.borrow_mut() = None);
    // `DAG_DEBUG=1`: the exact DAG's own per-root values. The replay's recorded
    // `score` column is v7's one-ply static score, so a decision like "pass with
    // unspent energy" can only be judged against THESE numbers.
    if std::env::var_os("DAG_DEBUG").is_some() {
        eprintln!(
            "DAGDBG-BEGIN t{} me{} roots={}",
            fair_root.turn_number,
            me,
            root_scores.len()
        );
        for &(idx, total, live_v, dev_v, hand_v) in &root_scores {
            let a = &actions[idx];
            eprintln!(
                "DAGDBG t{} me{} root={} act={:?} card={:?} total={:.3} live={:.3} dev={:.3} hand={:.3} chosen={}",
                fair_root.turn_number,
                me,
                idx,
                a.action_type,
                a.parameters.as_ref().and_then(|p| p.card_id),
                total,
                live_v,
                dev_v,
                hand_v,
                idx == best_root_idx
            );
        }
    }
    // `V16_TIEBREAK_LIVE=1`: exact ties are 17% of Main decisions (measured
    // over 127 hand-read ones), and the shipped rule keeps whichever root
    // filled the slot first - effectively index order. Break the tie on the
    // LIVE component instead (win probability is live-driven), never picking
    // the Pass entry. A switch, not the default: it must beat the baseline
    // in the arena like everything else.
    static TIEBREAK: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static TIEBREAK_OFF: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static TIEBREAK_COLOR: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    // Shipped default (2026-12-21): multi-key tie-break among exact ties,
    // lexicographic on (live, dev, hand). Pooled over 400 paired games against
    // the v15 baseline: discordant 30 vs 53, exact McNemar p = 0.0152
    // (deck 10003 p = 0.037, dl_0004 p = 0.289, both positive).
    // `V16_TIEBREAK_LIVE=1` restores the live-only arm (measured neutral,
    // 81-119); `V16_NO_TIEBREAK=1` restores plain index order.
    // `V16_TIEBREAK_COLOR=1` adds a card-identity tertiary key: among roots
    // still tied, prefer the card whose heart colours match the lives in hand.
    let tb_off = *TIEBREAK_OFF.get_or_init(|| variant::env_flag("V16_NO_TIEBREAK"));
    let tb_live_only = *TIEBREAK.get_or_init(|| variant::env_flag("V16_TIEBREAK_LIVE"));
    let tb_color = *TIEBREAK_COLOR.get_or_init(|| variant::env_flag("V16_TIEBREAK_COLOR"));
    // `V16_TIEBREAK_WINDOW=<eps>` widens the tie window from exact (1e-6) to
    // `eps`, so near-ties (58% of decisions are within 0.05) also get the
    // multi-key comparison. Default 0 = exact ties only, unchanged.
    static TIEBREAK_WINDOW: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    let tb_eps = (*TIEBREAK_WINDOW.get_or_init(|| {
        std::env::var("V16_TIEBREAK_WINDOW")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|w: &f64| w.is_finite() && *w >= 0.0 && *w <= 0.05)
            .unwrap_or(0.0)
    }))
    .max(1e-6);
    let mut best_root_idx = best_root_idx;
    if !tb_off {
        let best_total = root_scores
            .iter()
            .filter(|r| Some(r.0) != pass_idx)
            .map(|r| r.1)
            .fold(f64::NEG_INFINITY, f64::max);
        let cur = root_scores
            .iter()
            .find(|r| r.0 == best_root_idx)
            .map(|r| r.1)
            .unwrap_or(f64::NEG_INFINITY);
        if (cur - best_total).abs() <= tb_eps {
            // Card-identity key: how well a candidate member's printed hearts
            // cover the colour requirements of the lives in hand. Cheap (only
            // tied roots) and only computed under `V16_TIEBREAK_COLOR`.
            let colour_key = |idx: usize| -> i32 {
                if !tb_color {
                    return 0;
                }
                let Some(cid) = actions
                    .get(idx)
                    .and_then(|a| a.parameters.as_ref())
                    .and_then(|p| p.card_id)
                else {
                    return 0;
                };
                let Some(bh) = db.get_card(cid).and_then(|c| c.base_heart.as_ref()) else {
                    return 0;
                };
                let mut k = 0i32;
                for &lc in &fair_root.seat_player(me).hand.cards {
                    let Some(l) = db.get_card(lc) else { continue };
                    if l.card_type != crate::card::CardType::Live {
                        continue;
                    }
                    let Some(nh) = l.need_heart.as_ref() else { continue };
                    for (hc, cnt) in &nh.hearts {
                        if let Some(h) = bh.hearts.get(hc) {
                            k += i32::from(*h) * i32::from(*cnt);
                        }
                    }
                }
                k
            };
            let tied = root_scores
                .iter()
                .filter(|r| (r.1 - best_total).abs() <= tb_eps);
            let pick = if tb_live_only {
                tied.max_by(|a, b| a.2.total_cmp(&b.2))
            } else {
                tied.max_by(|a, b| {
                    a.2.total_cmp(&b.2)
                        .then(a.3.total_cmp(&b.3))
                        .then(a.4.total_cmp(&b.4))
                        .then(colour_key(a.0).cmp(&colour_key(b.0)))
                })
            };
            if let Some(t) = pick {
                best_root_idx = t.0;
            }
        }
    }
    DagWorld {
        root_best,
        root_scores,
        best_root_idx,
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_lookahead(
    gs: &GameState,
    actions: &[Action],
    me: u8,
    next_eval: NextTurnEval,
    fair_root: &GameState,
    mut root_best: Vec<(usize, f64, GameState)>,
    mut best_root_idx: usize,
    root_hand_len: usize,
) -> usize {
    let db = &gs.card_database;

    // 2-Turn Lookahead Reranking (turns 1..=5): simulate next turn's Main phase
    // on the top-4 root branches PLUS up to 2 hand-gaining `UseAbility` branches
    // (e.g. sacrifice 2-cost to recover a boss member for next turn's Baton).
    //
    // `V15_LA_MODE` (see the block below): 2 disables the whole rerank, which is
    // not the same as "score every branch identically" — the rerank's rollouts
    // are the only thing that touches the RNG/state between Pass-1 and the
    // returned action, so skipping it is the honest form of "off".
    let la_mode = lookahead_mode();
    if gs.turn_number <= 5
        && root_best.len() > 1
        && la_mode != 2
        && std::env::var("V11_NO_LOOKAHEAD").as_deref() != Ok("1")
    {
        root_best.sort_by(|a, b| b.1.total_cmp(&a.1));
        let mut la_candidates: Vec<(usize, f64, GameState)> = Vec::with_capacity(6);
        let mut la_recover = 0usize;
        for (idx, item) in root_best.into_iter().enumerate() {
            if idx < 4 {
                la_candidates.push(item);
            } else if la_recover < 2
                && actions[item.0].action_type == ActionType::UseAbility
                && item.2.seat_player(me).hand.cards.len() > root_hand_len
            {
                la_candidates.push(item);
                la_recover += 1;
            }
        }
        let mut best_la_idx = best_root_idx;
        let mut best_la_val = f64::NEG_INFINITY;
        let pre_la_idx = best_root_idx;
        // `V11_TRACE_LA=1` prints the per-branch 2-turn-lookahead table. This is
        // how a lookahead change is shown to actually move decisions instead of
        // being assumed to (an `eprintln!` in the policy path is UNTRACED, so it
        // is a defect finder, never a source of numbers).
        let trace_la = std::env::var("V11_TRACE_LA").as_deref() == Ok("1");
        // Combination rule for the 2-turn lookahead.
        //
        // `BoardProxy` (v11) SUMS `val1 + 0.35 * next_v`. The two terms are in
        // different units there — `val1` is a win-probability-scale end-of-Main
        // value, `next_v` a board-score proxy — so the 0.35 is a units fudge
        // tuned by measurement.
        //
        // `ExactLive` puts both terms on the same scale, and then summing them
        // double-counts: `next_v` is already the value of the T+1 state and
        // subsumes most of `val1`, so `val1 + 0.35*next_v` ends up ordering
        // branches almost entirely by the next turn. `V13_BLEND_W=w` blends
        // instead, `(1-w)*val1 + w*next_v`, which is the scale-correct form.
        let blend_w: Option<f64> = std::env::var("V13_BLEND_W")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|w| (0.0..=1.0).contains(w));
        // ## `v15`: DIFFERENCE-FORM lookahead (measured NO-OP — kept as proof)
        //
        // `val1 + w * next_v` sums two different units: `val1` is a
        // win-probability-scale end-of-Main value (branch spread ≈ 0.1) and
        // `next_v` a raw board score (level ≈ 1.5). Subtracting the root's own
        // T+1 rollout, `val1 + w * (next_v - next_v_root)`, was built to strip
        // the level and keep only the branch's marginal T+1 contribution.
        //
        // It changes NOTHING: at `w` = 0.35 / 0.7 / 1.5 the result is
        // 304-96 with an identical 16,920-action game log, bit for bit. That is
        // the expected outcome — subtracting a constant cannot reorder
        // candidates — and it is the useful finding: the lookahead's LEVEL never
        // affected ordering, so the only thing it contributes is the DIFFERENCE,
        // and that difference is noise the exact evaluator would rather not have
        // (§5.0: the greedy rollout re-optimises T+1 from scratch and converges
        // to the same board from different roots). Hence `v15`'s default is
        // `V15_LA_MODE = 2` (rerank off), which measured +1.00pp on `aqours_cup`
        // (308-92) and +0.75pp on `nijigaku_cup` (286-114) over `v14`.
        //
        // `V15_LA_MODE`: 0 = v14's sum (exact reproduction), 1 = difference form
        // (measured no-op), 2 = rerank off (`v15` default), 3 = `v16`'s
        // policy-consistent T+1 continuation value.
        let next_v_root = if la_mode == 3 {
            simulate_next_turn_policy_value(&fair_root, me, db)
        } else if la_mode == 1 {
            simulate_next_turn_value(&fair_root, me, db, next_eval)
        } else {
            0.0
        };
        for (r_idx, val1, state1) in la_candidates {
            let next_v = if la_mode == 3 {
                simulate_next_turn_policy_value(&state1, me, db)
            } else {
                simulate_next_turn_value(&state1, me, db, next_eval)
            };
            let la_w: f64 = std::env::var("V14_LA_W")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.35);
            let combined = match la_mode {
                2 => val1,
                // Mode 1's greedy rollout was a bit-identical no-op; mode 3
                // replaces only the T+1 ACTOR, keeping the same difference
                // form so the board-score level still cannot reorder.
                1 | 3 => val1 + la_w * (next_v - next_v_root),
                _ => match blend_w {
                    Some(w) => (1.0 - w) * val1 + w * next_v,
                    None => val1 + la_w * next_v,
                },
            };
            if trace_la {
                eprintln!(
                    "v11 la t{} me{} eval={:?} mode={} root={} val1={:.4} next_v={:.4} base={:.4} comb={:.4}",
                    gs.turn_number, me, next_eval, la_mode, r_idx, val1, next_v, next_v_root, combined,
                );
            }
            if combined > best_la_val + 1e-6 {
                best_la_val = combined;
                best_la_idx = r_idx;
            }
        }
        best_root_idx = best_la_idx;
        if trace_la {
            eprintln!(
                "v11 la verdict t{} me{} eval={:?} pre={} post={} changed={}",
                gs.turn_number,
                me,
                next_eval,
                pre_la_idx,
                best_root_idx,
                pre_la_idx != best_root_idx,
            );
        }
    }

    best_root_idx
}

/// Fast 1-pass Main-phase action selector for inner rollout steps inside `v12`
/// PIMC (Pass 1 only, no Pass 2/3, no 2-turn lookahead, fast board+1-live eval).
pub fn choose_main_action_fast(gs: &GameState, actions: &[Action], me: u8) -> Action {
    if actions.len() <= 1 || gs.current_phase != Phase::Main || gs.has_pending_choice() {
        return crate::bot::strategy_v8::choose_action(gs, actions, me);
    }
    let db = &gs.card_database;
    let pass_idx = actions
        .iter()
        .position(|a| a.action_type == ActionType::Pass);
    let root_keep_raw = deduplicate_main_actions(actions);
    // Collapse duplicate empty-slot placements for the same slot-agnostic
    // member card inside `choose_main_action_fast`, preferring Center (slot 1)
    // when empty. Measured 392-328 (54.44%, +4.44pp, p=0.017) across 720g / 3
    // decks vs post-B10 v15 (+0.83pp over old v18 default) while cutting
    // redundant empty-slot simulations. `V18_OLD_EMPTY_DEDUP=1` restores old
    // slot-0-first duplicate enumeration.
    let fast_empty_dedup: bool =
        variant::env_once!(bool, !variant::env_flag("V18_OLD_EMPTY_DEDUP"));
    let root_keep: Vec<usize> = if fast_empty_dedup {
        let stage = gs.seat_player(me).stage.stage;
        let center_empty = stage[1] < 0;
        let mut seen_empty_card: smallvec::SmallVec<[i16; 8]> = smallvec::SmallVec::new();
        let mut filtered = Vec::with_capacity(root_keep_raw.len());
        for &idx in &root_keep_raw {
            let act = &actions[idx];
            if act.action_type == ActionType::PlayMemberToStage {
                if let (Some(cid), Some(slot)) = (
                    act.parameters.as_ref().and_then(|p| p.card_id),
                    act.parameters.as_ref().and_then(|p| p.stage_area_index),
                ) {
                    let s_idx = usize::from(slot);
                    if s_idx < 3 && stage[s_idx] < 0 {
                        let slot_sensitive = db.get_card(cid).is_some_and(|c| {
                            c.ability.contains("センター")
                                || c.ability.contains("左")
                                || c.ability.contains("右")
                        });
                        if !slot_sensitive {
                            if center_empty && s_idx != 1 {
                                continue;
                            }
                            if seen_empty_card.contains(&cid) {
                                continue;
                            }
                            seen_empty_card.push(cid);
                        }
                    }
                }
            }
            filtered.push(idx);
        }
        filtered
    } else {
        root_keep_raw
    };
    let fast_nosim: bool =
        variant::env_once!(bool, variant::env_flag("V18_FAST_NOSIM"));
    let rich_leaf: bool =
        variant::env_once!(bool, variant::env_flag("V18_RICH_FAST_LEAF"));
    let fast_res: bool =
        variant::env_once!(bool, variant::env_flag("V18_FAST_RESIDUAL"))
            && super::pair_residual::is_active();
    let mut best_idx = pass_idx.unwrap_or(root_keep[0]);
    let base_bv = if rich_leaf {
        rich_fast_board_score(gs, me, db)
    } else {
        cheap_next_board_score(gs, me, db)
    };
    // Add live-phase pass check for fast rollout awareness of immediate checks.
    let base_live = if fast_nosim {
        live_solver::evaluate_live_phase_value_fast_nosim(gs, me, db)
    } else {
        live_solver::evaluate_live_phase_value_fast(gs, me, db)
    };
    let mut best_val = base_bv
        + base_live
        + if fast_res {
            super::pair_residual::eval_pair_residual(gs, me, db, base_live, base_bv, 0.0)
        } else {
            0.0
        };

    for &r_idx in &root_keep {
        if actions[r_idx].action_type == ActionType::Pass {
            continue;
        }
        let child = {
            let _t = crate::timer::Timer::start("fast_main::clone_exec");
            let mut c = {
                let _tt = crate::timer::Timer::start("fast_main::pooled_take");
                take_pooled_sim(gs)
            };
            if crate::bin_common::execute_and_settle(&mut c, &actions[r_idx]).is_err() {
                recycle_sim(c);
                continue;
            }
            settle_main_clone_fast(&mut c, me);
            c
        };
        let val = {
            let _t = crate::timer::Timer::start("fast_main::eval");
            let lv = if fast_nosim {
                live_solver::evaluate_live_phase_value_fast_nosim(&child, me, db)
            } else {
                live_solver::evaluate_live_phase_value_fast(&child, me, db)
            };
            let bv = if rich_leaf {
                rich_fast_board_score(&child, me, db)
            } else {
                cheap_next_board_score(&child, me, db)
            };
            let pr = if fast_res {
                super::pair_residual::eval_pair_residual(&child, me, db, lv, bv, 0.0)
            } else {
                0.0
            };
            bv + lv + pr
        };
        recycle_sim(child);
        if val > best_val + 1e-6 {
            best_val = val;
            best_idx = r_idx;
        }
    }
    actions[best_idx].clone()
}

/// Fast 2-ply rollout Main-phase actor (`V19_2PLY=1`):
/// Pass 1 evaluates all distinct root actions with `cheap_next_board_score +
/// evaluate_live_phase_value_fast`; Pass 2 expands the top-3 children that
/// still have active energy by up to 3 follow-up actions, so rollout turns
/// capture 2+2 openings, `use_ability -> deploy`, and multi-step Baton lines
/// at ~20x the speed of full `choose_main_action`.
pub fn choose_main_action_2ply(gs: &GameState, actions: &[Action], me: u8) -> Action {
    if actions.len() <= 1 || gs.current_phase != Phase::Main || gs.has_pending_choice() {
        return crate::bot::strategy_v8::choose_action(gs, actions, me);
    }
    let db = &gs.card_database;
    let pass_idx = actions
        .iter()
        .position(|a| a.action_type == ActionType::Pass);
    let root_keep = deduplicate_main_actions(actions);
    let mut best_idx = pass_idx.unwrap_or(root_keep[0]);
    let mut best_val =
        cheap_next_board_score(gs, me, db) + live_solver::evaluate_live_phase_value_fast(gs, me, db);

    let mut p1_children: Vec<(usize, f64, GameState)> = Vec::with_capacity(root_keep.len());
    for &r_idx in &root_keep {
        if actions[r_idx].action_type == ActionType::Pass {
            continue;
        }
        let mut child = take_pooled_sim(gs);
        if crate::bin_common::execute_and_settle(&mut child, &actions[r_idx]).is_err() {
            recycle_sim(child);
            continue;
        }
        settle_main_clone_fast(&mut child, me);
        let val = cheap_next_board_score(&child, me, db)
            + live_solver::evaluate_live_phase_value_fast(&child, me, db);
        if val > best_val + 1e-6 {
            best_val = val;
            best_idx = r_idx;
        }
        if child.current_phase == Phase::Main
            && !child.has_pending_choice()
            && child.seat_player(me).energy_zone.active_count() > 0
        {
            p1_children.push((r_idx, val, child));
        } else {
            recycle_sim(child);
        }
    }

    // Pass 2: expand top-3 energy-remaining children by up to 3 follow-ups.
    p1_children.sort_by(|a, b| b.1.total_cmp(&a.1));
    p1_children.truncate(3);
    for (r_idx, _, child) in p1_children {
        let next_acts = game_setup::generate_possible_actions(&child);
        if next_acts.len() <= 1 {
            continue;
        }
        let next_keep = if dag_empty_slot_dedup() {
            collapse_empty_slot_actions(&child, &next_acts, deduplicate_main_actions(&next_acts), me, db)
        } else {
            deduplicate_main_actions(&next_acts)
        };
        let mut ranked: Vec<(usize, i32)> = next_keep
            .into_iter()
            .filter(|&i| next_acts[i].action_type != ActionType::Pass)
            .map(|i| (i, followup_priority(&next_acts[i], db)))
            .collect();
        ranked.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        ranked.truncate(3);
        for (n_i, _) in ranked {
            let mut g2 = take_pooled_sim(&child);
            if crate::bin_common::execute_and_settle(&mut g2, &next_acts[n_i]).is_err() {
                recycle_sim(g2);
                continue;
            }
            settle_main_clone_fast(&mut g2, me);
            let val = cheap_next_board_score(&g2, me, db)
                + live_solver::evaluate_live_phase_value_fast(&g2, me, db);
            recycle_sim(g2);
            if val > best_val + 1e-6 {
                best_val = val;
                best_idx = r_idx;
            }
        }
    }

    actions[best_idx].clone()
}

/// 1-ply exact-`v15` Main-phase actor for inner `v18` rollouts (`V18_ROLLOUT_V15=1`):
/// evaluates every distinct root action with `v15`'s exact `evaluate_end_of_main`
/// (including `live_game` B6/B7/B9, Baton-ladder unlock, `hand_v`, and `opp_blades`)
/// without running Pass 2/3 DAG (~4x faster than full `choose_main_action`, and
/// eliminates the pre-v14 `v8_live` / hand-blind / Baton-blind bias of
/// `choose_main_action_fast`).
pub fn choose_main_action_1ply_v15(gs: &GameState, actions: &[Action], me: u8) -> Action {
    if actions.len() <= 1 || gs.current_phase != Phase::Main || gs.has_pending_choice() {
        return crate::bot::strategy_v8::choose_action(gs, actions, me);
    }
    let _v15 = V15LiveGuard::enter();
    let db = &gs.card_database;
    let pass_idx = actions
        .iter()
        .position(|a| a.action_type == ActionType::Pass);
    let root_keep = deduplicate_main_actions(actions);
    let root_deck = gs.seat_player(me).main_deck.cards.clone();
    let root_refreshed = gs.seat_player(me).deck_refreshed_this_turn;

    let mut best_idx = pass_idx.unwrap_or(root_keep[0]);
    let mut best_val = evaluate_end_of_main(gs, Some(&root_deck), root_refreshed, me, db);

    for &r_idx in &root_keep {
        if actions[r_idx].action_type == ActionType::Pass {
            continue;
        }
        let mut child = take_pooled_sim(gs);
        if crate::bin_common::execute_and_settle(&mut child, &actions[r_idx]).is_err() {
            recycle_sim(child);
            continue;
        }
        settle_main_clone_fast(&mut child, me);
        let val = evaluate_end_of_main_rooted(&mut child, &root_deck, root_refreshed, me, db);
        recycle_sim(child);
        if val > best_val + 1e-6 {
            best_val = val;
            best_idx = r_idx;
        }
    }
    actions[best_idx].clone()
}

/// Return the top-`k` distinct root `(action_idx, combined_score)` candidates
/// from `v11`'s full 3-pass + 2-turn-lookahead Main DAG for `v12` PIMC reranking.
pub fn top_root_candidates(
    gs: &GameState,
    actions: &[Action],
    me: u8,
    k: usize,
) -> Vec<(usize, f64)> {
    if actions.len() <= 1 || gs.current_phase != Phase::Main || gs.has_pending_choice() {
        return vec![(0, 0.0)];
    }
    let _rng = RngGuard::new();
    let db = &gs.card_database;
    let fair_root = make_fair_search_root(gs, me);
    let root_deck = fair_root.seat_player(me).main_deck.cards.clone();
    let root_refreshed = fair_root.seat_player(me).deck_refreshed_this_turn;

    let pass_idx = actions
        .iter()
        .position(|a| a.action_type == ActionType::Pass);
    let root_keep = deduplicate_main_actions(actions);
    let root_pass_idx = pass_idx.unwrap_or(root_keep[0]);
    let root_pass_val = evaluate_end_of_main(&fair_root, Some(&root_deck), root_refreshed, me, db);

    let mut root_best: Vec<(usize, f64, GameState)> = Vec::with_capacity(root_keep.len() + 1);
    root_best.push((root_pass_idx, root_pass_val, clone_for_search(&fair_root)));

    let mut visited: HashSet<MainStateKey> = HashSet::with_capacity(64);
    visited.insert(state_key(&fair_root, me, db));

    let mut root_children: Vec<(usize, f64, GameState)> = Vec::with_capacity(root_keep.len());
    for &r_idx in &root_keep {
        if actions[r_idx].action_type == ActionType::Pass {
            continue;
        }
        let mut child = clone_for_search(&fair_root);
        if crate::bin_common::execute_and_settle(&mut child, &actions[r_idx]).is_err() {
            continue;
        }
        settle_main_clone(&mut child, me);
        let c_key = state_key(&child, me, db);
        let val = evaluate_end_of_main_rooted(&mut child, &root_deck, root_refreshed, me, db);
        let is_new = visited.insert(c_key);
        root_best.push((r_idx, val, clone_for_search(&child)));
        if is_new && child.current_phase == Phase::Main && !child.has_pending_choice() {
            root_children.push((r_idx, val, child));
        }
    }

    // Pass 2 on top-5 + setup/recover branches to surface multi-step scores.
    let root_active_energy = fair_root.seat_player(me).energy_zone.active_count();
    let root_stage_cost = v8_model::stage_cost(&fair_root, me, db);
    let root_hand_len = fair_root.seat_player(me).hand.cards.len();
    root_children.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut pass2_nodes: Vec<(usize, f64, GameState)> = Vec::with_capacity(9);
    let mut extra_setup = 0usize;
    let mut extra_recover = 0usize;
    for (idx, item) in root_children.into_iter().enumerate() {
        if idx < 5 {
            pass2_nodes.push(item);
        } else {
            let child_e = item.2.seat_player(me).energy_zone.active_count();
            let child_sc = v8_model::stage_cost(&item.2, me, db);
            let child_h = item.2.seat_player(me).hand.cards.len();
            if actions[item.0].action_type == ActionType::UseAbility
                && child_h > root_hand_len
                && extra_recover < 2
            {
                pass2_nodes.push(item);
                extra_recover += 1;
            } else if extra_setup < 2
                && child_e + 1 >= root_active_energy
                && child_sc > root_stage_cost
            {
                pass2_nodes.push(item);
                extra_setup += 1;
            }
        }
    }

    for (r_idx, _, node) in pass2_nodes {
        let next_acts = {
            let _t = crate::timer::Timer::start("dag::gen_actions");
            game_setup::generate_possible_actions(&node)
        };
        let next_keep = if dag_empty_slot_dedup() {
            collapse_empty_slot_actions(&node, &next_acts, deduplicate_main_actions(&next_acts), me, db)
        } else {
            deduplicate_main_actions(&next_acts)
        };
        let mut scored_next: Vec<(usize, i32)> = next_keep
            .into_iter()
            .filter(|&i| next_acts[i].action_type != ActionType::Pass)
            .map(|i| (i, followup_priority(&next_acts[i], db)))
            .collect();
        scored_next.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        scored_next.truncate(4);
        for (n_idx, _) in scored_next {
            let mut next_state = clone_for_search(&node);
            if crate::bin_common::execute_and_settle(&mut next_state, &next_acts[n_idx]).is_err() {
                continue;
            }
            settle_main_clone(&mut next_state, me);
            if !visited.insert(state_key(&next_state, me, db)) {
                continue;
            }
            let val = evaluate_end_of_main_rooted(&mut next_state, &root_deck, root_refreshed, me, db);
            if let Some(entry) = root_best.iter_mut().find(|(idx, _, _)| *idx == r_idx) {
                if val > entry.1 {
                    entry.1 = val;
                    entry.2 = next_state;
                }
            }
        }
    }

    root_best.sort_by(|a, b| b.1.total_cmp(&a.1));
    root_best
        .into_iter()
        .take(k)
        .map(|(idx, v, _)| (idx, v))
        .collect()
}
