//! Stage 1+ Exact Live-Phase Solver (`v11` / `solver`).
//!
//! Combines five exact mathematical components:
//! 1. **Full `LiveStart` engine projection**: commits the candidate portfolio
//!    on a compact clone, fires `TurnEngine::trigger_live_start_abilities`,
//!    resolves any pending `LiveStart` choice prompts via `choice_eval`, and
//!    reads back post-trigger `board_pool`, `active_blades`, `need_heart`, and
//!    `score`.
//! 2. **Multi-live synergy enumeration**: unlocks 2-live and 3-live portfolios
//!    whenever `max_slots >= 2` so decks with 2/3-live triggers (e.g. Lanzhu +
//!    Eutopia in `nijigaku_cup`, MY舞☆TONIGHT in `aqours_cup`) are actually
//!    evaluated by exact `LiveStart` projection + exact DP.
//! 3. **`cannot_place_in_success` rule handling**: checks
//!    `gs.can_place_card_in_zone(cid, "success_live_card_zone", &p.id)` so
//!    utility lives (like `PL!S-bp2-024-L`) are never mispriced as placements.
//! 4. **`LiveSuccess` score bonus accounting**: estimates `LiveSuccess` score
//!    modifiers (e.g. `deck_refreshed_this_turn` +2, BAll-flipped +1).
//! 5. **Exact multivariate-hypergeometric own-pass DP** (`exact_pass`)
//!    fed into the **Exact 18-state outer Bellman value table** (`MacroValueTable`).

use std::cell::RefCell;
use std::collections::HashMap;

use crate::bot::strategy_common::{emit_live_set, acc_slot, Acc, Pool};
use crate::bot::v8_live::{self, LiveCfg};
use crate::bot::v8_model::{self, FlipSampler, RngGuard, PLACEMENT_CREDIT};
use crate::card::{CardDatabase, CardType};
use crate::game_setup::{self, Action};
use crate::game_state::GameState;

use super::belief;
use super::choice_eval;
use super::macro_dp::MacroValueTable;

pub struct ProjectedCheck {
    pub p_pass: f64,
    pub(crate) score_dist: Vec<(i32, f64)>,
    pub(crate) placeable_lives: usize,
    pub(crate) unplaceable_lives: usize,
    pub(crate) max_printed_score: i32,
    pub(crate) has_live_success_value: bool,
    /// Realized non-score resource delta from `LiveStart` abilities that fired
    /// inside `proj::sim` (hand cards drawn/recovered, energy gained, opp blades
    /// dropped). Used when `V15_LIVE_START_UTIL=1`.
    pub(crate) live_start_utility: f64,
}

#[inline]
fn card_yell_vector(
    card: &crate::card::Card,
    override_color: Option<crate::card::HeartColor>,
) -> (Pool, u8) {
    v8_model::card_yell_icons_fast(card, override_color)
}

/// Per-leaf pre-scanned yell summary of `me`'s `main_deck`, built ONCE per
/// live-set decision and reused across all candidate portfolios whenever
/// `main_deck` and `blade_type_modifiers` are unchanged.
pub(crate) struct DeckYellCache {
    pub(crate) cats: Vec<(Pool, u32)>,
    pub(crate) deck_len: usize,
    pub(crate) score_icon_cards: usize,
    pub(crate) override_color: Option<crate::card::HeartColor>,
}

impl DeckYellCache {
    pub(crate) fn build(gs: &GameState, me: u8, db: &CardDatabase) -> Self {
        let p = gs.seat_player(me);
        let override_color = p.stage.stage.iter().find_map(|cid| {
            gs.mods
                .blade_type_modifiers
                .get(cid)
                .copied()
                .map(crate::turn::live::blade_color_to_heart)
        });
        let mut cats: Vec<(Pool, u32)> = Vec::with_capacity(12);
        let mut score_icon_cards = 0usize;
        for &cid in &p.main_deck.cards {
            let (vector, cheer) = if let Some(card) = db.get_card(cid) {
                let (v, c) = card_yell_vector(card, override_color);
                // Note: yell_score_distribution uses override_color = None,
                // and Score icons are unaffected by override_color anyway.
                (v, c)
            } else {
                ([0i16; 8], 0)
            };
            if cheer > 0 {
                score_icon_cards += 1;
            }
            if let Some((_, count)) = cats.iter_mut().find(|(v, _)| *v == vector) {
                *count += 1;
            } else {
                cats.push((vector, 1));
            }
        }
        cats.sort_unstable_by_key(|(v, _)| *v);
        Self {
            cats,
            deck_len: p.main_deck.cards.len(),
            score_icon_cards,
            override_color,
        }
    }
}

/// Exact pass probability with Rule `10.2.2.1` mid-yell deck refresh:
/// when `blades > main_deck.len()`, all remaining `main_deck` cards are flipped
/// deterministically into `board`, then the remaining `blades - deck_len` yells
/// are drawn without replacement from `waitroom` (the refreshed deck).
pub(crate) fn exact_pass_probability_with_refresh(
    sim: &GameState,
    me: u8,
    db: &CardDatabase,
    board: &Pool,
    need: &Acc,
    blades: i32,
) -> f64 {
    let n_draws = blades.max(0) as usize;
    let p = sim.seat_player(me);
    let deck_len = p.main_deck.cards.len();
    if n_draws <= deck_len {
        let sampler = FlipSampler::build_with_draws(sim, me, db, n_draws);
        return super::exact_pass::exact_pass_probability(&sampler, board, need);
    }

    let override_color = p.stage.stage.iter().find_map(|cid| {
        sim.mods
            .blade_type_modifiers
            .get(cid)
            .copied()
            .map(crate::turn::live::blade_color_to_heart)
    });

    // Step 1: all `deck_len` cards in `main_deck` are flipped with certainty.
    let mut post_deck_board = *board;
    for &cid in &p.main_deck.cards {
        if let Some(card) = db.get_card(cid) {
            let (vec, _) = card_yell_vector(card, override_color);
            for c in 0..8 {
                post_deck_board[c] = post_deck_board[c].saturating_add(vec[c]);
            }
        }
    }
    if v8_model::feasible(&post_deck_board, need) {
        return 1.0;
    }

    // Step 2: refresh from `waitroom` and draw the remaining yells.
    let wr_len = p.waitroom.cards.len();
    let rem_draws = (n_draws - deck_len).min(wr_len);
    if rem_draws == 0 || wr_len == 0 {
        return 0.0;
    }
    let mut wr_cats: Vec<(Pool, u32)> = Vec::new();
    for &cid in &p.waitroom.cards {
        let vector = db
            .get_card(cid)
            .map(|card| card_yell_vector(card, override_color).0)
            .unwrap_or([0; 8]);
        if let Some((_, count)) = wr_cats.iter_mut().find(|(v, _)| *v == vector) {
            *count += 1;
        } else {
            wr_cats.push((vector, 1));
        }
    }
    wr_cats.sort_unstable_by_key(|(v, _)| *v);
    let sampler = FlipSampler {
        cats: wr_cats,
        deck_len: wr_len,
        draws: rem_draws,
    };
    super::exact_pass::exact_pass_probability(&sampler, &post_deck_board, need)
}

/// Exact binomial distribution over `スコア+1` yell bonus flips (`0..=4`) given
/// own remaining deck composition and `blades` active yell flips (with Rule
/// `10.2.2.1` mid-yell refresh support when `blades > main_deck.len()`).
pub(crate) fn yell_score_distribution(
    sim: &GameState,
    me: u8,
    db: &CardDatabase,
    base_score: i32,
    blades: i32,
) -> Vec<(i32, f64)> {
    let n_draws = blades.max(0) as usize;
    let p = sim.seat_player(me);
    let p_deck = &p.main_deck.cards;
    let deck_len = p_deck.len();
    if n_draws == 0 || (deck_len == 0 && p.waitroom.cards.is_empty()) {
        return vec![(base_score, 1.0)];
    }

    let (eff_base, pool_cards, pool_draws) = if n_draws > deck_len {
        let mut guaranteed = 0i32;
        for &cid in p_deck {
            if let Some(card) = db.get_card(cid) {
                let (_, cheer) = card_yell_vector(card, None);
                guaranteed += i32::from(cheer);
            }
        }
        let wr = &p.waitroom.cards;
        let rem = (n_draws - deck_len).min(wr.len());
        (base_score + guaranteed, wr.as_slice(), rem)
    } else {
        (base_score, p_deck.as_slice(), n_draws)
    };

    let pool_len = pool_cards.len();
    if pool_draws == 0 || pool_len == 0 {
        return vec![(eff_base, 1.0)];
    }
    let mut score_icon_cards = 0usize;
    for &cid in pool_cards {
        if let Some(card) = db.get_card(cid) {
            let (_, cheer) = card_yell_vector(card, None);
            if cheer > 0 {
                score_icon_cards += 1;
            }
        }
    }
    yell_score_distribution_from_count(eff_base, pool_draws, pool_len, score_icon_cards)
}

#[inline]
fn yell_score_distribution_from_count(
    eff_base: i32,
    pool_draws: usize,
    pool_len: usize,
    score_icon_cards: usize,
) -> Vec<(i32, f64)> {
    if pool_draws == 0 || pool_len == 0 || score_icon_cards == 0 {
        return vec![(eff_base, 1.0)];
    }
    // Exact hypergeometric, not with-replacement Binomial: late in the game
    // the deck can hold 8-12 cards while 7-9 blades are flipped, where the
    // difference moves tie/win probabilities by a full score point.
    let choose = |n: usize, k: usize| -> f64 {
        if k > n {
            return 0.0;
        }
        let k = k.min(n - k);
        let mut r = 1.0f64;
        for i in 1..=k {
            r = r * (n - k + i) as f64 / i as f64;
        }
        r
    };
    let denom = choose(pool_len, pool_draws.min(pool_len));
    let max_k = pool_draws.min(score_icon_cards).min(4);
    let mut out = Vec::with_capacity(max_k + 1);
    let mut sum_p = 0.0f64;
    for k in 0..=max_k {
        let draws_left = pool_draws - k;
        let prob = if denom > 0.0 && draws_left <= pool_len - score_icon_cards {
            choose(score_icon_cards, k) * choose(pool_len - score_icon_cards, draws_left) / denom
        } else {
            0.0
        };
        if prob > 1e-6 {
            out.push((eff_base + k as i32, prob));
            sum_p += prob;
        }
    }
    if sum_p < 1.0 - 1e-6 && max_k < pool_draws {
        out.push((eff_base + max_k as i32 + 1, 1.0 - sum_p));
    }
    if out.is_empty() {
        vec![(eff_base, 1.0)]
    } else {
        out
    }
}

/// Estimate expected score bonus from `LiveSuccess` abilities on the committed
/// live cards (e.g. `deck_refreshed_this_turn` -> +2, `ALLブレード` flipped -> +1).
fn estimate_live_success_score_bonus(
    sim: &GameState,
    me: u8,
    db: &CardDatabase,
    live_ids: &[i16],
    board: &Pool,
    need: &Acc,
    blades: i32,
    set_draws_pending: usize,
) -> i32 {
    let p = sim.seat_player(me);
    let mut bonus = 0i32;
    let mut p_hit_ball_cache: Option<f64> = None;
    let mut sampler_cache: Option<FlipSampler> = None;
    let s9_on = super::variant::env_once!(bool, super::variant::env_flag("V15_S9_SCORE_BONUS"));
    let refresh_fix = super::variant::env_once!(bool, super::variant::env_flag("V15_REFRESH_FIX"));

    for &cid in live_ids {
        let Some(card) = db.get_card(cid) else { continue };
        let txt: &str = &card.ability;
        if !txt.contains("ライブ成功時") || !txt.contains("スコア") {
            continue;
        }
        // Refresh-this-turn score bonus (e.g. PL!S-bp2-022-L: +2 if deck refreshed this turn).
        if txt.contains("リフレッシュ") {
            // A refresh caused by set-draws or the yell itself happens before
            // this LiveSuccess check resolves (Rule 10.2.2.1).
            let deck_len = p.main_deck.cards.len();
            let mid_yell_refresh = if refresh_fix {
                let has_waitroom = !p.waitroom.cards.is_empty() || set_draws_pending > 0;
                let draw_refresh = set_draws_pending >= deck_len && deck_len > 0 && has_waitroom;
                let rem_deck = deck_len.saturating_sub(set_draws_pending);
                draw_refresh || (blades >= rem_deck as i32 && rem_deck > 0 && has_waitroom)
            } else {
                blades > deck_len as i32
            };
            if p.deck_refreshed_this_turn || mid_yell_refresh {
                if txt.contains("＋２") || txt.contains("+2") {
                    bonus += 2;
                } else {
                    bonus += 1;
                }
            }
            continue;
        }
        // BAll-flipped score bonus (e.g. PL!N-bp3-030-L: +1 if >=1 ALL blade revealed).
        if txt.contains("ALLブレード") || txt.contains("icon_b_all") {
            let p_hit_ball = *p_hit_ball_cache.get_or_insert_with(|| {
                let sampler = sampler_cache.get_or_insert_with(|| FlipSampler::build(sim, me, db));
                let deck_len = sampler.deck_len;
                let ball_count: usize = sampler
                    .cats
                    .iter()
                    .filter(|(vec, _)| vec[7] > 0)
                    .map(|(_, cnt)| *cnt as usize)
                    .sum();
                if deck_len > 0 && blades > 0 && ball_count > 0 {
                    let p_miss_one = 1.0 - (ball_count as f64 / deck_len as f64);
                    1.0 - p_miss_one.powi(blades)
                } else {
                    0.0
                }
            });
            if p_hit_ball >= 0.45 {
                bonus += 1;
            }
            continue;
        }
        if !s9_on {
            continue;
        }
        // S9: Stage hearts > opponent stage hearts (e.g. PL!-bp3-026-L: +1).
        if txt.contains("ハートの総数が、相手のステージにいるメンバーが持つハートの総数より多い") {
            if v8_model::supply_hearts(sim, me, db) > v8_model::supply_hearts(sim, 1 - me, db) {
                bonus += 1;
            }
            continue;
        }
        // S9: Excess hearts of a specific color per 2 (e.g. PL!N-bp8-029-L: +1 per 2 excess heart02, cap +3).
        if txt.contains("自分が持つ余剰ハートの") {
            let color_idx = if txt.contains("heart01") {
                Some(1usize)
            } else if txt.contains("heart02") {
                Some(2)
            } else if txt.contains("heart03") {
                Some(3)
            } else if txt.contains("heart04") {
                Some(4)
            } else if txt.contains("heart05") {
                Some(5)
            } else if txt.contains("heart06") {
                Some(6)
            } else {
                None
            };
            if let Some(ci) = color_idx {
                let sampler = sampler_cache.get_or_insert_with(|| FlipSampler::build(sim, me, db));
                let exp_yell_c = if sampler.deck_len > 0 && blades > 0 {
                    let c_sum: f64 = sampler
                        .cats
                        .iter()
                        .map(|(vec, cnt)| f64::from(vec[ci]) * f64::from(*cnt))
                        .sum();
                    (c_sum / sampler.deck_len as f64) * (blades as f64)
                } else {
                    0.0
                };
                let excess = (f64::from(board[ci]) + exp_yell_c - f64::from(need[ci])).max(0.0);
                let step = if txt.contains("2つにつき") || txt.contains("２つにつき") {
                    2.0
                } else {
                    1.0
                };
                let cap = if txt.contains("＋３") || txt.contains("+3") {
                    3
                } else if txt.contains("＋２") || txt.contains("+2") {
                    2
                } else {
                    3
                };
                let gain = ((excess / step).floor() as i32).clamp(0, cap);
                bonus += gain;
            }
            continue;
        }
        // S9: Flipped b_heart05 >= 5 (e.g. PL!-bp8-022-L: +1).
        if txt.contains("b_heart05") && txt.contains("5枚以上") {
            let sampler = sampler_cache.get_or_insert_with(|| FlipSampler::build(sim, me, db));
            if sampler.deck_len > 0 && blades >= 5 {
                let h5_cards: usize = sampler
                    .cats
                    .iter()
                    .filter(|(vec, _)| vec[5] > 0)
                    .map(|(_, cnt)| *cnt as usize)
                    .sum();
                let exp_hits = (h5_cards as f64 / sampler.deck_len as f64) * (blades as f64);
                if exp_hits >= 4.5 {
                    bonus += 1;
                }
            }
            continue;
        }
        // S9: Top-5 mill hit cost>=9 no-blade-heart member (e.g. PL!N-bp8-030-L: +1).
        if txt.contains("デッキの上からカードを5枚控え室に置く")
            && txt.contains("コスト9以上のブレードハートを持たない")
        {
            let deck = &p.main_deck.cards;
            if !deck.is_empty() {
                let hits = deck
                    .iter()
                    .filter(|&&dcid| {
                        db.get_card(dcid).is_some_and(|c| {
                            c.card_type == CardType::Member
                                && c.cost.unwrap_or(0) >= 9
                                && c.blade_heart.as_ref().is_none_or(|bh| bh.hearts.is_empty())
                        })
                    })
                    .count();
                let p_hit = super::mulligan::p_hit_at_least_one(deck.len(), hits, 5.min(deck.len()));
                if p_hit >= 0.45 {
                    bonus += 1;
                }
            }
            continue;
        }
        // S9: Energy threshold bonuses (e.g. >=11 energy, or >=2 more than opponent).
        if txt.contains("自分のエネルギーが11枚以上") && p.energy_zone.cards.len() >= 11 {
            bonus += 1;
        } else if txt.contains("自分のエネルギーが相手より2枚以上多い")
            && p.energy_zone.cards.len() >= sim.seat_player(1 - me).energy_zone.cards.len() + 2
        {
            bonus += 1;
        }
    }
    bonus
}

/// Conservative check: could moving `live_ids` + `junk` from hand to
/// `live_card_zone` and running `check_timing` + `trigger_live_start_abilities`
/// alter any stat, modifier, deck, or zone? If false, `project_live_start_full`
/// can evaluate directly on `gs` with zero `sim_clone()` and zero engine calls.
const SIM_NEED_LIVE: u8 = 1;
const SIM_NEED_STAGE: u8 = 2;
const SIM_NEED_OPP_STAGE: u8 = 4;
const SIM_NEED_STAGE_PAID_LS: u8 = 8;

thread_local! {
    /// `needs_live_start_sim` asks the same three questions about the same card
    /// ids for every portfolio of every leaf (hundreds of times per decision).
    /// Card abilities and `CardDatabase` are read-only for the whole process,
    /// so the verdict is a pure function of `cid`: cache it once per thread.
    static LIVE_SIM_NEED: RefCell<HashMap<i16, u8>> = RefCell::new(HashMap::with_capacity(64));
}

/// Permanent rate counters for the projection sim gate (B1, D199):
/// which `needs_live_start_sim` arm fires decides whether narrowing
/// the text-flag set is worth attempting. Printed by `sim_bench`.
static PROJ_CALLS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static PROJ_NEED_LIVE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static PROJ_NEED_STAGE: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static PROJ_NEED_OPP: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static PROJ_NO_SIM: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static PROJ_LIVE_LS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static PROJ_LIVE_MID: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static PROJ_LIVE_CONST: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
static PROJ_LIVE_PAIDLS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// (calls, need_live, need_stage, need_opp, no_sim) since process start.
pub fn proj_sim_counters() -> (u64, u64, u64, u64, u64) {
    use core::sync::atomic::Ordering::Relaxed;
    (
        PROJ_CALLS.load(Relaxed),
        PROJ_NEED_LIVE.load(Relaxed),
        PROJ_NEED_STAGE.load(Relaxed),
        PROJ_NEED_OPP.load(Relaxed),
        PROJ_NO_SIM.load(Relaxed),
    )
}

/// Within need_live: (live_start_text, live_mid_text, constant_only).
pub fn proj_live_sub_counters() -> (u64, u64, u64) {
    use core::sync::atomic::Ordering::Relaxed;
    (
        PROJ_LIVE_LS.load(Relaxed),
        PROJ_LIVE_MID.load(Relaxed),
        PROJ_LIVE_CONST.load(Relaxed),
    )
}

/// need_live firings whose firing card has ONLY a paid LiveStart
/// (`icon_energy` cost, single ライブ開始時 mention) while `me` has
/// zero active energy — the one sub-case a board-aware skip could
/// still reclaim.
pub fn proj_live_paidls_counter() -> u64 {
    PROJ_LIVE_PAIDLS.load(core::sync::atomic::Ordering::Relaxed)
}

#[inline]
fn sim_need_flags(cid: i16, db: &CardDatabase) -> u8 {
    if cid < 0 {
        return 0;
    }
    LIVE_SIM_NEED.with(|cell| {
        let mut map = cell.borrow_mut();
        if let Some(&flags) = map.get(&cid) {
            return flags;
        }
        let mut flags = 0;
        if let Some(card) = db.get_card(cid) {
            let ab: &str = &card.ability;
            // `置けない` is checked directly via `can_place_card_in_zone`
            // without sim_clone, so it is deliberately not a sim trigger.
            if ab.contains("ライブ開始時")
                || ab.contains("ライブ中")
                || (ab.contains("常時")
                    && !ab.contains("成功ライブカード置き場に置くことができない"))
            {
                flags |= SIM_NEED_LIVE;
            }
            let has_stage_const = ab.contains("ライブ中")
                || ab.contains("ライブカード置き場")
                || (ab.contains("常時")
                    && (ab.contains("ライブ")
                        || (ab.contains("手札") && !ab.contains("手札にあるこの"))));
            if has_stage_const {
                flags |= SIM_NEED_STAGE;
            } else if ab.contains("ライブ開始時") {
                // If the card's ONLY LiveStart trigger requires paying energy,
                // it cannot fire when `active_energy == 0`.
                if ab.contains("icon_energy") && ab.matches("ライブ開始時").count() == 1 {
                    flags |= SIM_NEED_STAGE_PAID_LS;
                } else {
                    flags |= SIM_NEED_STAGE;
                }
            }
            // `trigger_live_start_abilities(&mut sim, &me_id)` only scans `me_id`'s
            // own stage; an opponent stage card can only affect `me`'s projection
            // via a `ライブ中` constant modifier, never via opponent `ライブ開始時`.
            if ab.contains("ライブ中") {
                flags |= SIM_NEED_OPP_STAGE;
            }
        }
        map.insert(cid, flags);
        flags
    })
}

fn needs_live_start_sim(gs: &GameState, me: u8, db: &CardDatabase, live_ids: &[i16]) -> bool {
    use core::sync::atomic::Ordering::Relaxed;
    for &cid in live_ids {
        if sim_need_flags(cid, db) & SIM_NEED_LIVE != 0 {
            PROJ_NEED_LIVE.fetch_add(1, Relaxed);
            // Sub-reason split (B1): which text arm set LIVE on the
            // first firing card — decides if the flag set can narrow.
            let ab: &str = db.get_card(cid).map(|c| c.ability.as_ref()).unwrap_or("");
            if ab.contains("ライブ開始時") {
                PROJ_LIVE_LS.fetch_add(1, Relaxed);
                if ab.contains("icon_energy")
                    && ab.matches("ライブ開始時").count() == 1
                    && gs.seat_player(me).energy_zone.active_count() == 0
                {
                    PROJ_LIVE_PAIDLS.fetch_add(1, Relaxed);
                }
            } else if ab.contains("ライブ中") {
                PROJ_LIVE_MID.fetch_add(1, Relaxed);
            } else {
                PROJ_LIVE_CONST.fetch_add(1, Relaxed);
            }
            return true;
        }
    }
    let me_p = gs.seat_player(me);
    let has_active_e = me_p.energy_zone.active_count() > 0;
    let stage_mask = if has_active_e {
        SIM_NEED_STAGE | SIM_NEED_STAGE_PAID_LS
    } else {
        SIM_NEED_STAGE
    };
    if me_p
        .stage
        .stage
        .iter()
        .any(|&cid| sim_need_flags(cid, db) & stage_mask != 0)
    {
        PROJ_NEED_STAGE.fetch_add(1, Relaxed);
        return true;
    }
    if gs
        .seat_player(1 - me)
        .stage
        .stage
        .iter()
        .any(|&cid| sim_need_flags(cid, db) & SIM_NEED_OPP_STAGE != 0)
    {
        PROJ_NEED_OPP.fetch_add(1, Relaxed);
        return true;
    }
    PROJ_NO_SIM.fetch_add(1, Relaxed);
    false
}

/// Clone `gs`, place the candidate's live cards into `me`'s `live_card_zone`,
/// execute `LiveStart` abilities (resolving up to 3 pending choice prompts via
/// `choice_eval`), and read back exact post-trigger hearts, blades,
/// requirements, placeability, and score.
///
/// Public so integration tests can verify what the bot actually prices when it
/// decides whether to set a live (see `bot_awakening_promise_choice_tests`).
pub fn project_live_start_full(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    live_hand_indices: &[usize],
    junk_hand_indices: &[usize],
) -> ProjectedCheck {
    project_live_start_full_cached(gs, me, db, live_hand_indices, junk_hand_indices, None)
}

pub(crate) fn project_live_start_full_cached(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    live_hand_indices: &[usize],
    junk_hand_indices: &[usize],
    deck_cache: Option<&DeckYellCache>,
) -> ProjectedCheck {
    PROJ_CALLS.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
    let hand = &gs.seat_player(me).hand.cards;
    let mut live_ids: Vec<i16> = Vec::with_capacity(live_hand_indices.len());
    for &hi in live_hand_indices {
        if let Some(&cid) = hand.get(hi) {
            live_ids.push(cid);
        }
    }

    let skip_sim = SKIP_LIVE_START_SIM.with(|c| c.get());
    let sim_owned: Option<GameState> = if !skip_sim && needs_live_start_sim(gs, me, db, &live_ids) {
        let _t = crate::timer::Timer::start("proj::sim");
        // Fair-shuffled root so Rule 8.2.2 draw-on-set and LiveStart draw/peek
        // abilities never read the real top of `main_deck`.
        let mut sim = {
            let _t = crate::timer::Timer::start("proj::sim_root");
            super::main_dag::make_fair_search_root(gs, me)
        };
        let me_id = sim.seat_player(me).id.clone();
        let t_setup = crate::timer::Timer::start("proj::sim_setup");

        let mut remove_indices: Vec<usize> =
            Vec::with_capacity(live_hand_indices.len() + junk_hand_indices.len());
        {
            let h = &sim.seat_player(me).hand.cards;
            for &hi in live_hand_indices {
                if hi < h.len() {
                    remove_indices.push(hi);
                }
            }
            for &hi in junk_hand_indices {
                if hi < h.len() {
                    remove_indices.push(hi);
                }
            }
        }

        remove_indices.sort_unstable_by(|a, b| b.cmp(a));
        remove_indices.dedup();
        let set_draw_count = remove_indices.len();
        {
            let p = sim.seat_player_mut(me);
            for hi in remove_indices {
                if hi < p.hand.cards.len() {
                    p.hand.remove_at(hi);
                }
            }
            for &cid in &live_ids {
                p.live_card_zone.add_card(cid);
            }
            p.live_card_zone.set_face_up(true);
            // Rule 8.2.2/8.2.4: setting k cards (lives AND junk) draws k cards
            // immediately before Performance starts, keeping net hand size intact
            // and shrinking `main_deck.len()` by k for mid-yell refresh checks.
            for _ in 0..set_draw_count {
                let _ = p.draw_card();
            }
        }
        drop(t_setup);

        // Re-evaluate Constant (常時) abilities that read `live_card_zone` (e.g.
        // 15-cost Lanzhu's +2 ALL hearts + 2 blades when >=3 cards are in live zone)
        // before firing LiveStart abilities, matching `TurnEngine` phase order.
        // Constants only (not full check_timing): the sim is a fresh clone
        // manipulated only by legal zone moves above, so the repair steps
        // have nothing to repair here; the trailing auto-processing inside
        // check_timing is done explicitly by the next line. No explicit
        // recalculate either: ability resolution recalcs at its gates
        // (constant_entry_gate_met path), and the board reads below run
        // after process_pending — identity pinned by fixed-seed sim_bench
        // per-game outcomes (see audit doc).
        crate::turn::TurnEngine::trigger_live_start_abilities(&mut sim, &me_id);
        sim.process_pending_auto_abilities(&me_id);

        for _ in 0..3 {
            if !sim.has_pending_choice() {
                break;
            }
            let acts = game_setup::generate_possible_actions(&sim);
            if acts.is_empty() {
                break;
            }
            // 「好きな枚数」 (count-0 under-member select): answer the WHOLE
            // chain in one selection. The reward is granted by the deferred
            // そうした場合 gate, and answering one card at a time makes that
            // gate re-run the gain once per answer - the projection then only
            // sees the last answer's cards (Awakening Promise with 4 energy
            // projected as 1). One multi-card answer is also how the engine
            // tests drive the card, and it grants the full per-card reward.
            let chosen = if matches!(
                sim.get_pending_choice(),
                Some(crate::ability::types::Choice::SelectCard { zone, count: 0, .. })
                    if zone == "under_member"
            ) {
                let mut all: smallvec::SmallVec<[usize; 2]> = smallvec::SmallVec::new();
                let mut base: Option<Action> = None;
                for a in &acts {
                    if a.action_type != game_setup::ActionType::ChoiceSelect {
                        continue;
                    }
                    let Some(p) = a.parameters.as_ref() else { continue };
                    let Some(idxs) = p.card_indices.as_ref() else { continue };
                    if idxs.is_empty() {
                        continue;
                    }
                    all.extend(idxs.iter().copied());
                    if base.is_none() {
                        base = Some(a.clone());
                    }
                }
                if let (Some(mut a), false) = (base, all.is_empty()) {
                    if let Some(p) = a.parameters.as_mut() {
                        p.card_indices = Some(all);
                    }
                    a
                } else {
                    choice_eval::choose_choice_action_fast_proj(&sim, &acts, me)
                }
            } else {
                choice_eval::choose_choice_action_fast_proj(&sim, &acts, me)
            };
            // Execute + drain queued autos without
            // `settle_single_player_state` phase advancement (the PERF
            // no-overshoot discipline from `choice_eval::exec_candidate`):
            // the projection only reads the post-LiveStart board, so full
            // settlement advances phases it never observes. Measured
            // decision-identical (sim_bench aqours+hasunosora 200g each)
            // and faster on search-heavy decks. `V15_OLD_PROJ_SETTLE=1`
            // restores the legacy full-settle path.
            let proj_exec_only = !super::variant::env_once!(
                bool,
                super::variant::env_flag("V15_OLD_PROJ_SETTLE")
            );
            if proj_exec_only {
                let _ = game_setup::execute_action(&mut sim, &chosen);
                for _ in 0..4 {
                    if sim.has_pending_choice() {
                        break;
                    }
                    let before = sim.ability_queue.len();
                    sim.process_pending_auto_abilities(&me_id);
                    if sim.ability_queue.len() == before {
                        break;
                    }
                }
            } else {
                let _ = crate::bin_common::execute_and_settle(&mut sim, &chosen);
            }
        }
        Some(sim)
    } else {
        None
    };

    let sim_ref: &GameState = sim_owned.as_ref().unwrap_or(gs);
    let me_id = &sim_ref.seat_player(me).id;
    let board = v8_model::board_pool(sim_ref, me, db);
    let blades = v8_model::active_blades(sim_ref, me, db);

    let mut need: Acc = [0i16; 11];
    let mut total_score: i32 = 0;
    let mut placeable_lives = 0usize;
    let mut unplaceable_lives = 0usize;
    let mut max_printed_score = 0i32;
    let mut has_live_success_value = false;
    let zone_lives: Vec<i16> = if sim_owned.is_some() {
        sim_ref
            .seat_player(me)
            .live_card_zone
            .cards
            .iter()
            .copied()
            .filter(|&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
            .collect()
    } else {
        live_ids
            .iter()
            .copied()
            .filter(|&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
            .collect()
    };

    let t_read = crate::timer::Timer::start("proj::sim_read");
    for &cid in &zone_lives {
        let Some(card) = db.get_card(cid) else { continue };
        max_printed_score = max_printed_score.max(i32::from(card.get_score()));
        let ab: &str = &card.ability;
        if ab.contains("ライブ成功時")
            && (ab.contains("引く") || ab.contains("手札に加える") || ab.contains("エネルギー"))
        {
            has_live_success_value = true;
        }
        if sim_ref.can_place_card_in_zone(cid, "success_live_card_zone", me_id) {
            placeable_lives += 1;
        } else {
            unplaceable_lives += 1;
        }

        let s = i32::from(sim_ref.mods.effective_score(cid, card.get_score()));
        total_score += s;

        if let Some(nh) = card.need_heart.as_ref() {
            if let Some(eff) = crate::core::stats_pipeline::effective_need_heart(
                Some(nh),
                cid,
                &sim_ref.mods.need_heart_modifiers,
            ) {
                for (color, wanted) in &eff.hearts {
                    let idx = acc_slot(*color);
                    need[idx] = need[idx].saturating_add(i16::from(*wanted));
                }
            } else {
                let one = v8_model::life_need(sim_ref, cid);
                for (dst, src) in need.iter_mut().zip(one.iter()) {
                    *dst = dst.saturating_add(*src);
                }
            }
        }
    }
    drop(t_read);
    let set_draws_pending = if sim_owned.is_some() {
        0
    } else {
        live_hand_indices.len() + junk_hand_indices.len()
    };
    total_score += estimate_live_success_score_bonus(
        sim_ref,
        me,
        db,
        &zone_lives,
        &board,
        &need,
        blades,
        set_draws_pending,
    );
    let live_start_utility = if let Some(ref sim) = sim_owned {
        let base_p = gs.seat_player(me);
        let sim_p = sim.seat_player(me);
        // Net hand change: set_draw_count removed k and drew k, so any delta > 0
        // is a realized draw/recovery from LiveStart abilities.
        let hand_delta = (sim_p.hand.cards.len() as i32 - base_p.hand.cards.len() as i32).clamp(0, 4);
        let energy_delta =
            (sim_p.energy_zone.cards.len() as i32 - base_p.energy_zone.cards.len() as i32)
                .clamp(0, 3);
        let opp_blade_drop =
            (v8_model::active_blades(gs, 1 - me, db) - v8_model::active_blades(sim, 1 - me, db))
                .clamp(0, 6);
        0.025 * f64::from(hand_delta)
            + 0.055 * f64::from(energy_delta)
            + 0.015 * f64::from(opp_blade_drop)
    } else {
        0.0
    };
    let n_draws = blades.max(0) as usize;
    let cache_valid = deck_cache.filter(|c| {
        n_draws <= c.deck_len
            && (sim_owned.is_none()
                || (sim_ref.seat_player(me).main_deck.cards.as_slice()
                    == gs.seat_player(me).main_deck.cards.as_slice()
                    && sim_ref.seat_player(me).stage.stage.iter().find_map(|cid| {
                        sim_ref
                            .mods
                            .blade_type_modifiers
                            .get(cid)
                            .copied()
                            .map(crate::turn::live::blade_color_to_heart)
                    }) == c.override_color))
    });
    let (score_dist, p_pass) = {
        let _t = crate::timer::Timer::start("proj::dp");
        if let Some(c) = cache_valid {
            let sd = yell_score_distribution_from_count(total_score, n_draws, c.deck_len, c.score_icon_cards);
            let pp = match super::exact_pass::exact_pass_probability_from_categories(
                &c.cats,
                c.deck_len,
                n_draws,
                &board,
                &need,
            ) {
                Some(p) => p,
                None => exact_pass_probability_with_refresh(sim_ref, me, db, &board, &need, blades),
            };
            (sd, pp)
        } else if sim_owned.is_some() {
            // Sim ran (deck shrank by set-draws, so the root cache is
            // invalid): build the categories ONCE from the sim deck
            // instead of rescanning it in both DP entry points (and a
            // third time inside the ALL-blade bonus estimate).
            let c = DeckYellCache::build(sim_ref, me, db);
            let sd = yell_score_distribution_from_count(total_score, n_draws, c.deck_len, c.score_icon_cards);
            let pp = match super::exact_pass::exact_pass_probability_from_categories(
                &c.cats,
                c.deck_len,
                n_draws,
                &board,
                &need,
            ) {
                Some(p) => p,
                None => exact_pass_probability_with_refresh(sim_ref, me, db, &board, &need, blades),
            };
            (sd, pp)
        } else {
            (
                yell_score_distribution(sim_ref, me, db, total_score, blades),
                exact_pass_probability_with_refresh(sim_ref, me, db, &board, &need, blades),
            )
        }
    };

    log::debug!(
        "proj_live_start t{} me{} sim={} lives={:?} need={:?} board={:?} blades={} p_pass={:.4} need_mods={} cache_valid={}",
        gs.turn_number,
        me,
        sim_owned.is_some(),
        zone_lives,
        need,
        board,
        blades,
        p_pass,
        sim_ref.mods.need_heart_modifiers.len(),
        cache_valid.is_some()
    );
    let out = ProjectedCheck {
        p_pass,
        score_dist,
        placeable_lives,
        unplaceable_lives,
        max_printed_score,
        has_live_success_value,
        live_start_utility,
    };
    // Hand the speculative clone back for reuse (see `main_dag::recycle_sim`).
    if let Some(sim) = sim_owned {
        super::main_dag::recycle_sim(sim);
    }
    out
}

/// Build extra 2-live and 3-live candidate portfolios (deduplicated by card_id
/// multiset) when the hand holds >=2 lives and `max_slots >= 2`.
fn extra_multi_live_portfolios(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    base_junk: &[usize],
) -> Vec<(Vec<usize>, Vec<usize>)> {
    let p = gs.seat_player(me);
    let max_slots = usize::from(3u8.saturating_sub(p.live_card_set_limit_reduction));
    if max_slots < 2 {
        return Vec::new();
    }
    let mut live_slots: Vec<(usize, i16, i32)> = p
        .hand
        .cards
        .iter()
        .enumerate()
        .filter(|(_, &cid)| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
        .map(|(i, &cid)| {
            let need_sum: i32 = v8_model::life_need(gs, cid)
                .iter()
                .map(|&x| i32::from(x.max(0)))
                .sum();
            (i, cid, need_sum)
        })
        .collect();
    if live_slots.len() < 2 {
        return Vec::new();
    }
    // Sort by heart requirement ascending so the most passable 2-live and 3-live
    // combos (e.g. Poppin' Up! + Poppin' Up! + Eutopia) are always enumerated first.
    live_slots.sort_unstable_by_key(|&(_, cid, need_sum)| (need_sum, cid));

    let mut out: Vec<(Vec<usize>, Vec<usize>)> = Vec::new();
    let mut seen_pairs: Vec<(i16, i16)> = Vec::new();
    for i in 0..live_slots.len() {
        for j in (i + 1)..live_slots.len() {
            if out.len() >= 6 {
                break;
            }
            let (c1, c2) = if live_slots[i].1 <= live_slots[j].1 {
                (live_slots[i].1, live_slots[j].1)
            } else {
                (live_slots[j].1, live_slots[i].1)
            };
            if seen_pairs.contains(&(c1, c2)) {
                continue;
            }
            seen_pairs.push((c1, c2));
            let spare = max_slots.saturating_sub(2);
            let junk: Vec<usize> = base_junk
                .iter()
                .copied()
                .filter(|&h| h != live_slots[i].0 && h != live_slots[j].0)
                .take(spare)
                .collect();
            out.push((vec![live_slots[i].0, live_slots[j].0], junk));
        }
    }

    if max_slots >= 3 && live_slots.len() >= 3 {
        let mut seen_triples: Vec<(i16, i16, i16)> = Vec::new();
        for i in 0..live_slots.len() {
            for j in (i + 1)..live_slots.len() {
                for k in (j + 1)..live_slots.len() {
                    if seen_triples.len() >= 6 {
                        break;
                    }
                    let mut tri = [live_slots[i].1, live_slots[j].1, live_slots[k].1];
                    tri.sort_unstable();
                    let key = (tri[0], tri[1], tri[2]);
                    if seen_triples.contains(&key) {
                        continue;
                    }
                    seen_triples.push(key);
                    out.push((vec![live_slots[i].0, live_slots[j].0, live_slots[k].0], Vec::new()));
                }
            }
        }
    }
    out
}

/// Core scorer returning `(best_lives, best_junk, best_total_value, best_p_pass)`.
/// Shared by `choose_live_set` and `main_dag` leaf evaluation.
pub fn solve_live_set(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    include_multi_live: bool,
    max_live_projections: usize,
) -> (Vec<usize>, Vec<usize>, f64, f64) {
    let p = gs.seat_player(me);
    // Condition MacroValueTable on relative board strength for dynamic risk posture:
    // ahead on board -> risk-averse; behind on board -> risk-seeking.
    let my_power = v8_model::supply_hearts(gs, me, db) as f64
        + 0.72 * v8_model::active_blades(gs, me, db) as f64;
    let opp_power = v8_model::supply_hearts(gs, 1 - me, db) as f64
        + 0.72 * v8_model::active_blades(gs, 1 - me, db) as f64;
    let board_adv = ((my_power - opp_power) / 24.0).clamp(-0.14, 0.14);
    let table = MacroValueTable::for_board_advantage(board_adv);
    let my_succ = p.success_live_card_zone.cards.len();
    let i_am_first = p.is_first_attacker;

    if p.live_card_set_limit_reduction >= 3 || gs.cannot_live_players.contains(&p.id) {
        let opp = belief::build_calibrated_opp_model(gs, me, db);
        let mv = table.expected_check_value(0.0, 0, my_succ, i_am_first, &opp);
        return (Vec::new(), Vec::new(), mv, 0.0);
    }

    let (mut candidates, _raw_opp) = {
        let _t = crate::timer::Timer::start("live::cands");
        v8_live::score_candidates(gs, me, db, LiveCfg::default())
    };
    let opp = {
        let _t = crate::timer::Timer::start("live::belief");
        belief::build_calibrated_opp_model(gs, me, db)
    };
    if candidates.is_empty() {
        let mv = table.expected_check_value(0.0, 0, my_succ, i_am_first, &opp);
        return (Vec::new(), Vec::new(), mv, 0.0);
    }

    // Sort descending by cheap pre-projection value so when `max_live_projections`
    // is capped (inside `main_dag` internal leaves), we project the top candidates.
    candidates.sort_by(|a, b| b.value.total_cmp(&a.value));

    // Score-state-aware residual scale: matches 1-placement win-prob scale (~0.95)
    // and decays sharply at match point (s1==2 || s2==2) where cycling for next
    // turn is worthless if the game ends this turn (fixes 46-59% over-folding).
    //
    // `V11_PURE_EXACT=1` drops the v8 residual entirely, so the decision is made
    // on the exact `MacroValueTable` check value alone. The residual is
    // `cand.value - cand.outcome.value`, i.e. v8's hand-tuned proxy for what its
    // sampled check model misses; keeping it means the exact solver still defers
    // to v8's fudge terms on every close call.
    let pure_exact = std::env::var("V11_PURE_EXACT").as_deref() == Ok("1");
    let residual_scale: f64 = if pure_exact {
        0.0
    } else if my_succ >= 2 || opp.success >= 2 {
        0.25
    } else {
        0.95
    };
    let resale = v8_live::life_resale_value() * PLACEMENT_CREDIT;

    let mut best_lives: Vec<usize> = Vec::new();
    let mut best_junk: Vec<usize> = Vec::new();
    let mut best_val = f64::NEG_INFINITY;
    let mut best_pass = 0.0f64;
    // `LIVE_DEBUG=1`: this decision's candidate values, for reading live-set
    // choices by hand (the live-arm twin of `DAG_DEBUG`). Only for REAL-game
    // decisions: inside a Main DAG world every leaf would dump.
    let debug = std::env::var_os("LIVE_DEBUG").is_some()
        && !crate::core::zones::SimGuard::active();
    if debug {
        eprintln!(
            "LIVEDBG-BEGIN t{} me{} E{} hand{} succ{} first={}",
            gs.turn_number,
            me,
            p.energy_zone.active_count(),
            p.hand.cards.len(),
            my_succ,
            i_am_first
        );
    }

    let base_junk: Vec<usize> = candidates
        .iter()
        .find(|c| c.lives.is_empty())
        .map(|c| c.junk.clone())
        .unwrap_or_default();

    let mut live_projected = 0usize;
    for cand in &candidates {
        let v8_residual = cand.value - cand.outcome.value;

        let (p_pass, macro_val, extra_adj) = if cand.lives.is_empty() {
            let mut mv = table.expected_check_value(0.0, 0, my_succ, i_am_first, &opp);
            if i_am_first && cand.junk.is_empty() && !p.hand.cards.is_empty() {
                mv -= 0.06;
            }
            (0.0, mv, 0.0)
        } else {
            if live_projected >= max_live_projections {
                continue;
            }
            live_projected += 1;
            let proj = {
                let _t = crate::timer::Timer::start("live::project");
                project_live_start_full(gs, me, db, &cand.lives, &cand.junk)
            };
            let p_exact = proj.p_pass;
            if proj.placeable_lives == 0 {
                // Card's ability forbids placing in success_live_card_zone (e.g. PL!S-bp2-024-L):
                // passing cannot advance success count; scale draw-2 utility down under opp pressure.
                let mv = table.expected_check_value(0.0, 0, my_succ, i_am_first, &opp);
                let pressure_scale = if opp.success >= 2 {
                    0.02
                } else {
                    0.10 * (1.0 - 0.65 * opp.pass_prob.clamp(0.0, 1.0))
                };
                (p_exact, mv + p_exact * pressure_scale, 0.0)
            } else {
                let mv = table.expected_check_value_dist(
                    p_exact,
                    &proj.score_dist,
                    my_succ,
                    i_am_first,
                    &opp,
                );
                let delta_burn = if pure_exact {
                    0.0
                } else {
                    ((1.0 - p_exact) - (1.0 - cand.outcome.p_pass)) * resale
                };
                // Closer conservation (温存, Guide S3): avoid burning a 5+pt closer
                // on a low-odds early coinflip when neither player is at match point.
                let closer_pen = if my_succ < 2 && opp.success < 2 && proj.max_printed_score >= 5 && p_exact < 0.65 {
                    (1.0 - p_exact) * 0.025 * f64::from(proj.max_printed_score - 4)
                } else {
                    0.0
                };
                // LiveSuccess card/energy advantage payoff (draw / recover / energy ramp).
                let ls_bonus = if proj.has_live_success_value {
                    p_exact * 0.025
                } else {
                    0.0
                };
                (p_exact, mv + ls_bonus - closer_pen, -delta_burn)
            }
        };

        let total = macro_val + residual_scale * (v8_residual + extra_adj);
        if debug {
            let names: Vec<&str> = cand
                .lives
                .iter()
                .filter_map(|&i| p.hand.cards.get(i))
                .filter_map(|&cid| db.get_card(cid))
                .map(|c| c.name.as_ref())
                .collect();
            eprintln!(
                "LIVEDBG cand lives={:?} names={:?} p_pass={:.3} macro={:.3} total={:.3} beats_best={}",
                cand.lives,
                names,
                p_pass,
                macro_val,
                total,
                total > best_val
            );
        }
        if total > best_val {
            best_val = total;
            best_lives = cand.lives.clone();
            best_junk = cand.junk.clone();
            best_pass = p_pass;
        }
    }

    if include_multi_live {
        let extras = extra_multi_live_portfolios(gs, me, db, &base_junk);
        for (lives, junk) in extras {
            // ONE budget across both loops: the cap exists to bound the cost
            // of projections inside `main_dag` leaves, and a second loop that
            // bypassed it could pay for 14 projections under a cap of 2.
            if live_projected >= max_live_projections {
                break;
            }
            live_projected += 1;
            let proj = project_live_start_full(gs, me, db, &lives, &junk);
            let p_exact = proj.p_pass;
            if p_exact <= 1e-4 {
                continue;
            }
            let mv = if proj.placeable_lives == 0 {
                let pressure_scale = if opp.success >= 2 {
                    0.02
                } else {
                    0.10 * (1.0 - 0.65 * opp.pass_prob.clamp(0.0, 1.0))
                };
                table.expected_check_value(0.0, 0, my_succ, i_am_first, &opp)
                    + p_exact * pressure_scale
            } else {
                table.expected_check_value_dist(
                    p_exact,
                    &proj.score_dist,
                    my_succ,
                    i_am_first,
                    &opp,
                )
            };
            let multi_burn = (1.0 - p_exact) * resale * (lives.len() as f64)
                + 0.01 * (lives.len().saturating_sub(1) as f64);
            let rider_bonus = if proj.placeable_lives > 0 && proj.unplaceable_lives > 0 {
                p_exact * 0.10
            } else {
                0.0
            };
            let ls_bonus = if proj.has_live_success_value {
                p_exact * 0.025
            } else {
                0.0
            };
            let total = mv + rider_bonus + ls_bonus - residual_scale * multi_burn;
            if debug {
                let names: Vec<&str> = lives
                    .iter()
                    .filter_map(|&i| p.hand.cards.get(i))
                    .filter_map(|&cid| db.get_card(cid))
                    .map(|c| c.name.as_ref())
                    .collect();
                eprintln!(
                    "LIVEDBG multi lives={:?} names={:?} p_pass={:.3} macro={:.3} total={:.3} beats_best={}",
                    lives,
                    names,
                    p_exact,
                    mv,
                    total,
                    total > best_val
                );
            }
            if total > best_val {
                best_val = total;
                best_lives = lives;
                best_junk = junk;
                best_pass = p_exact;
            }
        }
    }

    (best_lives, best_junk, best_val, best_pass)
}

/// Fast live-phase value estimate for `main_dag` leaf evaluation: projects the
/// top-2 1-live candidates, plus 2/3-live combos whenever the hand holds >=2
/// lives and the board is developed enough (or carries a multi-live trigger
/// like `ライブ中のカードが`, e.g. 15-cost Lanzhu + Eutopia).
pub fn evaluate_live_phase_value(gs: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let p = gs.seat_player(me);
    let hand_lives = p
        .hand
        .cards
        .iter()
        .filter(|&&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
        .count();
    let has_multi_trigger = hand_lives >= 2
        && (p.stage.stage.iter().any(|&cid| {
            cid >= 0
                && db
                    .get_card(cid)
                    .is_some_and(|c| c.ability.contains("ライブ中のカードが"))
        }) || p.hand.cards.iter().any(|&cid| {
            db.get_card(cid)
                .is_some_and(|c| c.ability.contains("ライブ中のカードが"))
        }));
    let include_multi = hand_lives >= 2
        && (has_multi_trigger
            || (v8_model::supply_hearts(gs, me, db) + v8_model::active_blades(gs, me, db) >= 9));
    // `V16_LEAF_PROJECTIONS=n`: how many live-set candidates the leaf search
    // projects. 2 is the shipped cap; raising it prices more portfolios at
    // the leaf (where the one-turn horizon truncates) at linear projection
    // cost. Default 2 - the shipped path is unchanged.
    static LEAF_PROJ: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let leaf_proj = *LEAF_PROJ.get_or_init(|| {
        std::env::var("V16_LEAF_PROJECTIONS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(2)
            .clamp(1, 8)
    });
    let (_, _, val, _) = solve_live_set(gs, me, db, include_multi, leaf_proj);
    val
}

/// Same as [`evaluate_live_phase_value`] but skips the Live-Start `proj::sim`
/// (the exact hypergeometric pass DP is kept). `V16_LEAF_NOSIM` uses it at the
/// Main DAG leaf: the timer profile attributes 93 of the leaf's 162 ms to
/// `proj::sim`, so this is the one speed lever with a measured target.
pub fn evaluate_live_phase_value_nosim(gs: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let _g = NoSimGuard::enter();
    evaluate_live_phase_value(gs, me, db)
}

thread_local! {
    static SKIP_LIVE_START_SIM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

struct NoSimGuard(bool);
impl NoSimGuard {
    fn enter() -> Self {
        let prev = SKIP_LIVE_START_SIM.with(|c| c.replace(true));
        Self(prev)
    }
}
impl Drop for NoSimGuard {
    fn drop(&mut self) {
        SKIP_LIVE_START_SIM.with(|c| c.set(self.0));
    }
}

/// Ultra-fast 1-live value estimate for inner `v12` PIMC rollout steps.
pub fn evaluate_live_phase_value_fast(gs: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let (_, _, val, _) = solve_live_set(gs, me, db, false, 1);
    val
}

/// Same as [`evaluate_live_phase_value_fast`], but skips the `proj::sim`
/// Live-Start `GameState` clone+simulation (keeps exact hypergeometric `proj::dp`).
pub fn evaluate_live_phase_value_fast_nosim(gs: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let _g = NoSimGuard::enter();
    let (_, _, val, _) = solve_live_set(gs, me, db, false, 1);
    val
}

/// Fast live-set selector for rollout tail turns (`turn > start_turn`) that
/// skips `proj::sim` while keeping exact hypergeometric pass DP.
pub fn choose_live_set_fast_nosim(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    let _g = NoSimGuard::enter();
    let me = gs.active_player_index();
    let (lives, junk, _, _) = solve_live_set(gs, me, db, false, 2);
    let mut desired = lives;
    desired.extend(junk);
    emit_live_set(gs, actions, &desired)
}

/// True when the board or hand carries an explicit multi-live trigger
/// (`ライブ中のカードが`, e.g. Lanzhu / Eutopia). This is the exact predicate
/// `live_game.rs` uses to unlock 2-/3-live portfolios in `v15`'s Live-Set
/// evaluator, exposed here so the *fast* rollout live-set can apply the same
/// gate instead of a blanket turn-number rule.
pub fn has_multi_live_synergy(gs: &GameState, me: u8, db: &CardDatabase) -> bool {
    let p = gs.seat_player(me);
    p.stage.stage.iter().any(|&cid| {
        cid >= 0
            && db
                .get_card(cid)
                .is_some_and(|c| c.ability.contains("ライブ中のカードが"))
    }) || p.hand.cards.iter().any(|&cid| {
        db.get_card(cid)
            .is_some_and(|c| c.ability.contains("ライブ中のカードが"))
    })
}

/// Fast live-set selector for inner `v12`/`v17` PIMC rollout steps.
pub fn choose_live_set_fast(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    let me = gs.active_player_index();
    let (lives, junk, _, _) = solve_live_set(gs, me, db, false, 3);
    let mut desired = lives;
    desired.extend(junk);
    emit_live_set(gs, actions, &desired)
}

/// `V17_LIVE_MODE=3/4`: fast live-set that unlocks 2-/3-live portfolios only
/// under a gate, instead of never (mode 1) or on a blanket turn rule (the
/// measured-negative `late_multi` experiment).
///
/// * mode 3 (`closeout_gate = false`) — synergy only, i.e. exactly the
///   `has_multi_live_synergy` predicate `live_game.rs` uses.
/// * mode 4 (`closeout_gate = true`) — synergy **or** a live already in either
///   success zone, which is the rest of `live_game.rs`'s `allow_2live`: once
///   someone is at 1+, a 2-live pair that pools hearts is the only way to close
///   a score gap in the same phase.
///
/// On every other turn it is `choose_live_set_fast`, so a deck with no trigger
/// cards and no successes is bit-identical to the default arm.
pub fn choose_live_set_fast_gated(
    gs: &GameState,
    actions: &[Action],
    db: &CardDatabase,
    closeout_gate: bool,
) -> Action {
    let me = gs.active_player_index();
    let mut include_multi = has_multi_live_synergy(gs, me, db);
    if closeout_gate && !include_multi {
        let p = gs.seat_player(me);
        let opp = gs.seat_player(1 - me);
        include_multi = !p.success_live_card_zone.cards.is_empty()
            || !opp.success_live_card_zone.cards.is_empty();
    }
    let (lives, junk, _, _) = solve_live_set(gs, me, db, include_multi, 3);
    let mut desired = lives;
    desired.extend(junk);
    emit_live_set(gs, actions, &desired)
}

/// `V17_LIVE_MODE=3`: synergy-gated fast live-set (see
/// [`choose_live_set_fast_gated`]). A blanket "turn >= 5" gate measured
/// +2.8 pp on `nijigaku_cup` but −5 pp on `aqours_cup`/`idou`; this gate is
/// meant to keep the first without the second, at `choose_live_set_fast` cost
/// on every non-synergy turn.
pub fn choose_live_set_fast_synergy(
    gs: &GameState,
    actions: &[Action],
    db: &CardDatabase,
) -> Action {
    choose_live_set_fast_gated(gs, actions, db, false)
}

/// Return the exact `(v8_residual, delta_burn)` components for `v11`'s top candidate
/// alongside `v14`'s `continuation_adjustment` so we can inspect/ablate the difference.
pub fn choose_live_set(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    let _rng = RngGuard::new();
    let me = gs.active_player_index();
    let include_multi = std::env::var("V11_NO_MULTI_LIVE").as_deref() != Ok("1");
    let (lives, junk, best_val, best_pass) = solve_live_set(gs, me, db, include_multi, usize::MAX);

    let mut desired = lives;
    desired.extend(junk);
    log::debug!(
        "v11 live t{} me{} pass={:.3} val={:.3} cards={}",
        gs.turn_number,
        me,
        best_pass,
        best_val,
        desired.len(),
    );
    emit_live_set(gs, actions, &desired)
}
