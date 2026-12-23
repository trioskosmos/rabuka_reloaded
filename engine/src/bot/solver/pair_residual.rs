//! Role A — ID-free Pairwise `ΔQ` Residual Evaluator & `v18` Decision Logger.
//!
//! 100% general across any deck and future sets (zero `card_id` embeddings):
//! extracts 48 normalized board/hand/deck/opponent/realized-ability scalars from
//! a settled end-of-Main state and evaluates a tiny `48 -> 64 -> 32 -> 1` MLP
//! (`5,249` f32 weights = 21 KB) trained via pairwise Bradley-Terry ranking on
//! `v18`'s CRN rollout action margins `ΔQ(a_i, a_j)`.
//!
//! Env controls:
//! - Baked default ON (`models/pair_residual_v2.bin`, `W = 0.50`): verified
//!   +0.93 pp (+56 net, p=0.0403) across 6,000 paired games (5 decks × 3 seeds)
//!   and +2.54 pp (+61 net, p=0.00055) across 2,400g on strictly unseen decks.
//! - `V15_NO_PAIR_RESIDUAL=1`: disable the baked residual (opt-out)
//! - `V15_PAIR_RESIDUAL=<path>`: override with a custom raw f32 weight file (`5249 * 4` bytes)
//! - `V15_PAIR_RESIDUAL_W=<f64>`: scale factor applied to residual output (default `0.50`)
//! - `V18_LOG_PAIRS=<path>`: append TSV decision groups from `v18` CRN rollouts

use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::sync::{Mutex, OnceLock};

use crate::bot::v8_model;
use crate::card::{CardDatabase, CardType};
use crate::game_state::GameState;

pub const FEAT_DIM: usize = 48;
const H1: usize = 64;
const H2: usize = 32;
pub const TOTAL_WEIGHTS: usize = FEAT_DIM * H1 + H1 + H1 * H2 + H2 + H2 + 1; // 5249

struct PairResidualNet {
    w1: [[f32; FEAT_DIM]; H1],
    b1: [f32; H1],
    w2: [[f32; H1]; H2],
    b2: [f32; H2],
    w3: [f32; H2],
    b3: f32,
}

static NET: OnceLock<Option<PairResidualNet>> = OnceLock::new();
static WEIGHT: OnceLock<f64> = OnceLock::new();
static LOGGER: OnceLock<Option<Mutex<BufWriter<File>>>> = OnceLock::new();

#[inline]
pub fn is_active() -> bool {
    load_net().is_some()
}

#[inline]
pub fn logging_enabled() -> bool {
    get_logger().is_some()
}

static BAKED_V2_BYTES: &[u8] = include_bytes!("../../../../models/pair_residual_v2.bin");

fn parse_net_bytes(bytes: &[u8], label: &str) -> Option<PairResidualNet> {
    let vals: Vec<f32> = bytes
        .chunks_exact(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect();
    if vals.len() != TOTAL_WEIGHTS {
        eprintln!(
            "V15_PAIR_RESIDUAL({label}): expected {TOTAL_WEIGHTS} f32 weights, got {}; disabled",
            vals.len()
        );
        return None;
    }
    let mut it = vals.into_iter();
    let mut net = PairResidualNet {
        w1: [[0.0; FEAT_DIM]; H1],
        b1: [0.0; H1],
        w2: [[0.0; H1]; H2],
        b2: [0.0; H2],
        w3: [0.0; H2],
        b3: 0.0,
    };
    for row in &mut net.w1 {
        for w in row {
            *w = it.next().unwrap();
        }
    }
    for b in &mut net.b1 {
        *b = it.next().unwrap();
    }
    for row in &mut net.w2 {
        for w in row {
            *w = it.next().unwrap();
        }
    }
    for b in &mut net.b2 {
        *b = it.next().unwrap();
    }
    for w in &mut net.w3 {
        *w = it.next().unwrap();
    }
    net.b3 = it.next().unwrap();
    Some(net)
}

fn load_net() -> Option<&'static PairResidualNet> {
    NET.get_or_init(|| {
        if super::variant::env_flag("V15_NO_PAIR_RESIDUAL") {
            return None;
        }
        if let Ok(path) = std::env::var("V15_PAIR_RESIDUAL") {
            if path.is_empty() || path.eq_ignore_ascii_case("none") || path == "0" {
                return None;
            }
            let bytes = match std::fs::read(&path) {
                Ok(bytes) => bytes,
                Err(e) => {
                    // The old `.ok()?` disabled the residual with no message:
                    // an A/B run that meant to measure a new residual silently
                    // measured plain v15 instead.
                    eprintln!("V15_PAIR_RESIDUAL={path}: cannot read ({e}); residual disabled");
                    return None;
                }
            };
            let net = parse_net_bytes(&bytes, &path)?;
            eprintln!("v15 pair_residual loaded from {path}");
            return Some(net);
        }
        parse_net_bytes(BAKED_V2_BYTES, "baked_v2")
    })
    .as_ref()
}

fn residual_weight() -> f64 {
    *WEIGHT.get_or_init(|| {
        std::env::var("V15_PAIR_RESIDUAL_W")
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|w| w.is_finite())
            .unwrap_or(0.50)
    })
}

fn get_logger() -> Option<&'static Mutex<BufWriter<File>>> {
    LOGGER
        .get_or_init(|| {
            let path = std::env::var("V18_LOG_PAIRS").ok()?;
            if path.is_empty() {
                return None;
            }
            if let Some(parent) = std::path::Path::new(&path).parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .ok()?;
            Some(Mutex::new(BufWriter::with_capacity(64 * 1024, file)))
        })
        .as_ref()
}

/// Extract 48 ID-free normalized features from a settled end-of-Main state.
pub fn extract_features(
    sim: &GameState,
    me: u8,
    db: &CardDatabase,
    live_v: f64,
    dev_v: f64,
    hand_v: f64,
) -> [f32; FEAT_DIM] {
    let p = sim.seat_player(me);
    let opp = sim.seat_player(1 - me);

    let (my_hearts_i, board_hearts) = v8_model::hearts_and_pool(sim, me, db);
    let my_blades_i = v8_model::active_blades(sim, me, db);
    let my_stage_cost_i = v8_model::stage_cost(sim, me, db);
    let opp_hearts_i = v8_model::supply_hearts(sim, 1 - me, db);
    let opp_blades_i = v8_model::active_blades(sim, 1 - me, db);
    let opp_stage_cost_i = v8_model::stage_cost(sim, 1 - me, db);

    let mut my_costs = [0i32; 3];
    let mut filled_slots = 0i32;
    let mut wait_count = 0i32;
    let mut gained_cnt = 0i32;
    let mut recently_moved_cnt = 0i32;
    let mut stage_active_ab = 0i32;
    let mut stage_live_start_ab = 0i32;
    for (slot, &cid) in p.stage.stage.iter().enumerate() {
        if cid < 0 {
            continue;
        }
        filled_slots += 1;
        if sim.mods.get_orientation_modifier(cid) == Some("wait") {
            wait_count += 1;
        }
        if sim
            .gained_abilities
            .get(&cid)
            .is_some_and(|t| !t.is_empty())
        {
            gained_cnt += 1;
        }
        if sim.recently_moved_cards().is_some_and(|m| m.contains(&cid)) {
            recently_moved_cnt += 1;
        }
        if let Some(card) = db.get_card(cid) {
            my_costs[slot] = i32::from(card.cost.unwrap_or(0));
            if card.ability.contains("起動") {
                stage_active_ab += 1;
            }
            if card.ability.contains("ライブ開始時") {
                stage_live_start_ab += 1;
            }
        }
    }
    let center_cost = my_costs[1];
    let center_occ = if p.stage.stage[1] >= 0 { 1.0f32 } else { 0.0 };
    my_costs.sort_unstable_by(|a, b| b.cmp(a));
    let max_stage_cost = my_costs[0];
    let second_stage_cost = my_costs[1];

    let mut opp_wait_count = 0i32;
    for &cid in &opp.stage.stage {
        if cid >= 0 && sim.mods.get_orientation_modifier(cid) == Some("wait") {
            opp_wait_count += 1;
        }
    }

    let my_total_e = p.energy_zone.cards.len() as i32;
    let my_active_e = p.energy_zone.active_count() as i32;
    let opp_total_e = opp.energy_zone.cards.len() as i32;
    let next_budget = my_total_e + 1 + max_stage_cost;

    let mut hand_lives = 0i32;
    let mut hand_members = 0i32;
    let mut hand_playable_now = 0i32;
    let mut hand_unlocked_next = 0i32;
    let mut best_unlocked_cost = 0i32;
    let mut hand_live_score_sum = 0.0f64;
    let mut best_color_match = 0.0f64;
    let mut hand_has_double_baton = 0.0f32;

    for &cid in &p.hand.cards {
        let Some(card) = db.get_card(cid) else {
            continue;
        };
        match card.card_type {
            CardType::Live => {
                hand_lives += 1;
                hand_live_score_sum += f64::from(card.get_score().max(0));
                if let Some(ref nh) = card.need_heart {
                    let mut req_sum = 0i32;
                    let mut cov = 0i32;
                    for &(hc, cnt) in &nh.hearts {
                        let idx = hc.index();
                        if (1..=6).contains(&idx) {
                            let r = i32::from(cnt);
                            req_sum += r;
                            cov += r.min(i32::from(board_hearts[idx].max(0)));
                        }
                    }
                    if req_sum > 0 {
                        let rem = (req_sum - cov).max(0);
                        cov += rem.min(i32::from(board_hearts[7].max(0)));
                        best_color_match = best_color_match.max(cov as f64 / req_sum as f64);
                    }
                }
            }
            CardType::Member => {
                hand_members += 1;
                let c = i32::from(card.cost.unwrap_or(0));
                if c <= my_active_e + max_stage_cost {
                    hand_playable_now += 1;
                }
                if c > max_stage_cost && c <= next_budget {
                    hand_unlocked_next += 1;
                    if c > best_unlocked_cost {
                        best_unlocked_cost = c;
                    }
                }
                if card.ability.contains("2人のメンバーとバトンタッチ") {
                    hand_has_double_baton = 1.0;
                }
            }
            CardType::Energy => {}
        }
    }
    let hand_avg_live_score = if hand_lives > 0 {
        hand_live_score_sum / (hand_lives as f64)
    } else {
        0.0
    };

    let deck_len = p.main_deck.cards.len();
    let mut deck_blade_cards = 0usize;
    let mut deck_lives = 0usize;
    for &cid in &p.main_deck.cards {
        if let Some(card) = db.get_card(cid) {
            if card.card_type == CardType::Live {
                deck_lives += 1;
            }
            if card.blade_heart.as_ref().is_some_and(|bh| !bh.hearts.is_empty()) {
                deck_blade_cards += 1;
            }
        }
    }
    let deck_blade_density = if deck_len > 0 {
        deck_blade_cards as f32 / deck_len as f32
    } else {
        0.7
    };
    let deck_live_ratio = if deck_len > 0 {
        deck_lives as f32 / deck_len as f32
    } else {
        0.2
    };

    let mut wr_lives = 0i32;
    let mut wr_cheap_members = 0i32;
    for &cid in &p.waitroom.cards {
        if let Some(card) = db.get_card(cid) {
            if card.card_type == CardType::Live {
                wr_lives += 1;
            } else if card.card_type == CardType::Member && card.cost.unwrap_or(0) <= 4 {
                wr_cheap_members += 1;
            }
        }
    }

    let my_succ = p.success_live_card_zone.cards.len() as f32;
    let opp_succ = opp.success_live_card_zone.cards.len() as f32;
    let my_power = my_hearts_i as f32 + 0.75 * my_blades_i as f32;
    let opp_power = opp_hearts_i as f32 + 0.75 * opp_blades_i as f32;

    [
        // 0..3: exact v15 leaf decomposition (clamped for OOD safety)
        (live_v as f32).clamp(-3.0, 3.0),
        (dev_v as f32).clamp(-3.0, 4.0),
        (hand_v as f32).clamp(-1.0, 2.0),
        // 3..9: macro game state
        (f32::from(sim.turn_number) / 10.0).clamp(0.0, 1.5),
        (my_succ / 3.0).clamp(0.0, 1.0),
        (opp_succ / 3.0).clamp(0.0, 1.0),
        ((my_succ - opp_succ) / 3.0).clamp(-1.0, 1.0),
        if p.is_first_attacker { 1.0 } else { 0.0 },
        if my_succ >= 2.0 || opp_succ >= 2.0 { 1.0 } else { 0.0 },
        // 9..21: board & curve geometry
        (my_hearts_i as f32 / 20.0).clamp(0.0, 2.0),
        (my_blades_i as f32 / 15.0).clamp(0.0, 2.0),
        (my_stage_cost_i as f32 / 30.0).clamp(0.0, 2.0),
        (max_stage_cost as f32 / 20.0).clamp(0.0, 2.0),
        (second_stage_cost as f32 / 20.0).clamp(0.0, 2.0),
        filled_slots as f32 / 3.0,
        (center_cost as f32 / 20.0).clamp(0.0, 2.0),
        center_occ,
        wait_count as f32 / 3.0,
        (my_total_e as f32 / 12.0).clamp(0.0, 1.5),
        (my_active_e as f32 / 12.0).clamp(0.0, 1.5),
        ((my_total_e - opp_total_e) as f32 / 6.0).clamp(-2.0, 2.0),
        // 21..27: opponent board & tempo
        (opp_hearts_i as f32 / 20.0).clamp(0.0, 2.0),
        (opp_blades_i as f32 / 15.0).clamp(0.0, 2.0),
        (opp_stage_cost_i as f32 / 30.0).clamp(0.0, 2.0),
        opp_wait_count as f32 / 3.0,
        (opp.hand.cards.len() as f32 / 10.0).clamp(0.0, 2.0),
        ((my_power - opp_power) / 20.0).clamp(-2.0, 2.0),
        // 27..35: hand & Baton-ladder structure
        (p.hand.cards.len() as f32 / 10.0).clamp(0.0, 2.0),
        (hand_lives as f32 / 5.0).clamp(0.0, 2.0),
        (hand_members as f32 / 10.0).clamp(0.0, 2.0),
        (hand_playable_now as f32 / 6.0).clamp(0.0, 2.0),
        (hand_unlocked_next as f32 / 6.0).clamp(0.0, 2.0),
        (best_unlocked_cost as f32 / 20.0).clamp(0.0, 2.0),
        ((hand_avg_live_score as f32) / 8.0).clamp(0.0, 2.0),
        (best_color_match as f32).clamp(0.0, 1.0),
        // 35..41: deck, refresh & waitroom economy
        (deck_len as f32 / 48.0).clamp(0.0, 1.5),
        deck_blade_density.clamp(0.0, 1.0),
        deck_live_ratio.clamp(0.0, 1.0),
        (p.waitroom.cards.len() as f32 / 48.0).clamp(0.0, 1.5),
        (wr_lives as f32 / 12.0).clamp(0.0, 1.5),
        (wr_cheap_members as f32 / 12.0).clamp(0.0, 1.5),
        // 41..48: realized ability & multi-turn state
        (gained_cnt as f32 / 3.0).clamp(0.0, 2.0),
        (recently_moved_cnt as f32 / 3.0).clamp(0.0, 2.0),
        if sim.cannot_live_players.contains(&p.id) { 1.0 } else { 0.0 },
        if p.deck_refreshed_this_turn { 1.0 } else { 0.0 },
        stage_active_ab as f32 / 3.0,
        stage_live_start_ab as f32 / 3.0,
        hand_has_double_baton,
    ]
}

/// Zero-allocation forward pass (`48 -> 64 -> 32 -> 1` ReLU MLP), scaled by
/// `V15_PAIR_RESIDUAL_W`. Returns `0.0` when `V15_PAIR_RESIDUAL` is unset.
pub fn eval_pair_residual(
    sim: &GameState,
    me: u8,
    db: &CardDatabase,
    live_v: f64,
    dev_v: f64,
    hand_v: f64,
) -> f64 {
    let Some(net) = load_net() else {
        return 0.0;
    };
    let w = residual_weight();
    if w == 0.0 {
        return 0.0;
    }
    let feat = extract_features(sim, me, db, live_v, dev_v, hand_v);
    let mut h1 = [0.0f32; H1];
    for (i, out) in h1.iter_mut().enumerate() {
        let mut s = net.b1[i];
        for (wi, xi) in net.w1[i].iter().zip(feat.iter()) {
            s += wi * xi;
        }
        *out = s.max(0.0);
    }
    let mut h2 = [0.0f32; H2];
    for (j, out) in h2.iter_mut().enumerate() {
        let mut s = net.b2[j];
        for (wj, xj) in net.w2[j].iter().zip(h1.iter()) {
            s += wj * xj;
        }
        *out = s.max(0.0);
    }
    let mut v = net.b3;
    for (wk, xk) in net.w3.iter().zip(h2.iter()) {
        v += wk * xk;
    }
    if v.is_finite() {
        // Bounded residual in [-0.35 * w, +0.35 * w] so OOD late-game boards
        // can never overwhelm clear live_v win/loss differences.
        w * 0.35 * f64::from(v.tanh())
    } else {
        0.0
    }
}

/// Append one contested `v18` decision group to `V18_LOG_PAIRS`.
/// Format per line: `group_id\tturn\tme\tprior_v\tq_mean\tf0\tf1\t...\tf47\n`
pub fn log_decision_group(
    group_id: u64,
    turn: u8,
    me: u8,
    items: &[([f32; FEAT_DIM], f64, f64)],
) {
    let Some(lock) = get_logger() else {
        return;
    };
    if items.len() < 2 {
        return;
    }
    if let Ok(mut w) = lock.lock() {
        for (feat, prior_v, q_mean) in items {
            let _ = write!(w, "{group_id}\t{turn}\t{me}\t{prior_v:.6}\t{q_mean:.6}");
            for &x in feat {
                let _ = write!(w, "\t{x:.5}");
            }
            let _ = writeln!(w);
        }
        let _ = w.flush();
    }
}
