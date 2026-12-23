//! Pure First-Principles Mathematical & Adversarial Live-Set Solver (`v14` / `live_game`).
//!
//! Zero dependency on `v8_live` or `v8_residual`. Every decision is derived
//! directly from:
//! 1. **Win Condition (1.2.1.1 / 8.4.7.1 / 8.4.13):** Exact 18-state Bellman
//!    value table `V(s1, s2, tau)` conditioned on relative board advantage.
//! 2. **Exact Continuation Math (8.2 / 8.3.4 / 10.2.2.1):**
//!    - Exact hypergeometric live-starvation burn cost when a check fails,
//!      priced in Bellman win-probability units `fold_penalty * P(continues)`.
//!    - Exact hypergeometric junk-filtering draw credit (both live-digging
//!      probability gain `p_hit(N, K_L, 1+j) - p_hit(N, K_L, 1)` and card-quality
//!      option value `E[deck] - keep(c)`), weighted by `P(continues)`.
//! 3. **Adversarial Sealed-Bid Equilibrium (8.2.2):**
//!    - Models the opponent as a rational adversary choosing among `{Fold,
//!      Safe Low, Standard Mid, Push High}` from public board + hand size +
//!      public-zone yield posterior + visible `LiveStart` buffs.
//!    - Second Attacker: exact best response to observed `c1` (free-win on
//!      `c1 == 0`, quantal minimax response on `c1 >= 1`).
//!    - First Attacker: penalizes open `c1 == 0` fold via adversarial minimax
//!      (`min_j M[fold][j]`) and solves the `|A_me| x |A_opp|` zero-sum matrix
//!      via 32 iterations of CFR+ / Regret Matching.

use crate::bot::strategy_common::emit_live_set;
use crate::bot::v8_model::{self, RngGuard, SCORE_MEDIAN};
use crate::card::{CardDatabase, CardType};
use crate::game_setup::Action;
use crate::game_state::GameState;

use super::belief;
use super::live_solver;
use super::macro_dp::MacroValueTable;
use super::matrix_game;
use super::mulligan::p_hit_at_least_one;
use super::variant;

/// Normal CDF approximation (Abramowitz & Stegun 7.1.26, max error < 1.5e-7).
#[inline]
fn norm_cdf(z: f64) -> f64 {
    let x = z / std::f64::consts::SQRT_2;
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let ax = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * ax);
    let poly = t
        * (0.254829592
            + t * (-0.284496736
                + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
    let erf = sign * (1.0 - poly * (-ax * ax).exp());
    0.5 * (1.0 + erf)
}

/// Invert `SCORE_MEDIAN` table: highest score band whose median heart
/// requirement is `<= hearts`.
fn score_band_for_hearts(hearts: f64) -> i32 {
    let h = hearts.round() as i32;
    let mut best = 1i32;
    for (s, &med) in SCORE_MEDIAN.iter().enumerate() {
        if s >= 1 && med <= h {
            best = s as i32;
        }
    }
    best
}

/// Board advantage fed to the macro-value table. `V15_BOARD_ADV=1` adds an
/// energy-lead term so a ramp deck ahead on energy is not scored as merely
/// "behind on hearts/blades" and forced into a risk-seeking posture.
/// Raw board components for both seats, computed once per leaf.
///
/// `supply_hearts` and `active_blades` each rebuild a full stage fold (hearts go
/// through `stats_pipeline::stage_hearts`, which allocates a `HeartMap`). The
/// v14 leaf used to compute the same four numbers THREE times — once for
/// `my_power`/`opp_power`, again inside `board_advantage`, and again for the
/// `include_multi` gate — i.e. 10 folds where 4 are needed. This is that one
/// computation.
#[derive(Clone, Copy)]
pub(crate) struct BoardStats {
    pub(crate) my_hearts: i32,
    pub(crate) my_blades: i32,
    pub(crate) opp_hearts: i32,
    pub(crate) opp_blades: i32,
    /// `board_pool(me)` from the same fold as `my_hearts` — carried so
    /// JunkCtx and the DAG leaf board section don't re-fold the stage.
    pub(crate) my_pool: [i16; 8],
}

pub(crate) fn board_stats(gs: &GameState, me: u8, db: &CardDatabase) -> BoardStats {
    let (my_hearts, my_pool) = v8_model::hearts_and_pool(gs, me, db);
    BoardStats {
        my_hearts,
        my_blades: v8_model::active_blades(gs, me, db),
        opp_hearts: v8_model::supply_hearts(gs, 1 - me, db),
        opp_blades: v8_model::active_blades(gs, 1 - me, db),
        my_pool,
    }
}

fn board_advantage_from(st: &BoardStats, gs: &GameState, me: u8) -> f64 {
    let my_power = f64::from(st.my_hearts) + 0.72 * f64::from(st.my_blades);
    let opp_power = f64::from(st.opp_hearts) + 0.72 * f64::from(st.opp_blades);
    let mut adv = (my_power - opp_power) / 24.0;
    static ENERGY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ENERGY.get_or_init(|| variant::env_flag("V15_BOARD_ADV")) {
        let delta = gs.seat_player(me).energy_zone.cards.len() as i32
            - gs.seat_player(1 - me).energy_zone.cards.len() as i32;
        adv += (delta.clamp(-8, 8) as f64 / 8.0) * 0.02;
    }
    adv.clamp(-0.14, 0.14)
}

fn board_advantage(gs: &GameState, me: u8, db: &CardDatabase) -> f64 {
    board_advantage_from(&board_stats(gs, me, db), gs, me)
}


struct OppArchetype {
    p_pass: f64,
    score_dist: Vec<(i32, f64)>,
    /// Prior plausibility weight given public board & observed `c1`.
    prior: f64,
}

/// Build the opponent's 4 canonical rational live-phase archetypes using ONLY
/// public information (stage hearts/blades, public-zone yield posterior,
/// visible `LiveStart` buffs, `opp.hand.len()`, `opp.live_card_zone.len()`).
fn build_opponent_archetypes(gs: &GameState, me: u8, db: &CardDatabase) -> Vec<OppArchetype> {
    let opp = gs.seat_player(1 - me);
    let opp_hand = opp.hand.cards.len();
    let opp_zone = opp.live_card_zone.cards.len();
    let observed = gs.current_phase == crate::game_state::Phase::LiveCardSetSecondAttacker;

    let fold = OppArchetype {
        p_pass: 0.0,
        score_dist: vec![(0, 1.0)],
        prior: 0.15,
    };

    // If opponent cannot possibly have a live set (observed 0 cards, or 0 cards in hand+zone).
    if (observed && opp_zone == 0) || (opp_hand == 0 && opp_zone == 0) {
        return vec![OppArchetype {
            p_pass: 0.0,
            score_dist: vec![(0, 1.0)],
            prior: 1.0,
        }];
    }

    let opp_hearts = v8_model::supply_hearts(gs, 1 - me, db) as f64;
    let opp_blades = v8_model::active_blades(gs, 1 - me, db) as f64;
    let (post_yield, _) = belief::opponent_blade_yield_posterior(gs, me, db);
    let y = post_yield.clamp(0.45, 1.05);

    // Visible active opponent stage `LiveStart` buffs.
    let mut vis_score_buff = 0i32;
    let mut vis_heart_buff = 0.0f64;
    for &cid in &opp.stage.stage {
        if cid < 0 || gs.mods.get_orientation_modifier(cid) == Some("wait") {
            continue;
        }
        if let Some(card) = db.get_card(cid) {
            let txt: &str = &card.ability;
            if txt.contains("ライブ開始時") {
                if txt.contains("スコアを＋") || txt.contains("スコアを+") {
                    vis_score_buff = (vis_score_buff + 1).min(2);
                }
                if txt.contains("ブレードを＋") || txt.contains("ブレードを+") {
                    vis_heart_buff += 1.2 * y;
                }
                if txt.contains("ハートを＋")
                    || txt.contains("ハートを+")
                    || txt.contains("必要ハート")
                {
                    vis_heart_buff += 1.5;
                }
            }
        }
    }

    let mu_h = opp_hearts + vis_heart_buff + opp_blades * y;
    let var_h = (opp_blades * y * (1.0 - y).clamp(0.18, 0.50)).max(0.65);
    let sigma_h = var_h.sqrt();

    // Expected opponent yell `スコア+1` flip bonus (~14% of deck cards carry score icon).
    let p_score_icon = 0.14f64;
    let make_score_dist = |base: i32| -> Vec<(i32, f64)> {
        let b = base.max(1);
        let n = opp_blades.round().max(0.0) as usize;
        if n == 0 {
            return vec![(b, 1.0)];
        }
        let max_k = n.min(3);
        let mut out = Vec::with_capacity(max_k + 1);
        let mut comb = 1.0f64;
        let mut sum_p = 0.0f64;
        for k in 0..=max_k {
            if k > 0 {
                comb = comb * (n - k + 1) as f64 / (k as f64);
            }
            let pr = comb * p_score_icon.powi(k as i32) * (1.0 - p_score_icon).powi((n - k) as i32);
            if pr > 1e-4 {
                out.push((b + k as i32, pr));
                sum_p += pr;
            }
        }
        if sum_p < 1.0 - 1e-4 {
            out.push((b + max_k as i32 + 1, 1.0 - sum_p));
        }
        out
    };

    let s_mid = score_band_for_hearts(mu_h);
    let s_low = (s_mid - 1).max(1);
    let max_band = if (observed && opp_zone == 1) || (!observed && opp_hand == 1) {
        (s_mid + 1).min(6)
    } else {
        (s_mid + 2).min(11)
    };
    let s_high = (s_mid + 1).min(max_band);

    // Anchor archetype pass probabilities to the calibrated public-zone `OppModel`
    // pass rate so we combine exact deck-density calibration with adversarial
    // strategic choice over `{Fold, Low, Mid, High}`.
    let cal_opp = belief::build_calibrated_opp_model(gs, me, db);
    let cal_p = cal_opp.pass_prob.clamp(0.05, 0.95);
    let pass_for = |s: i32| -> f64 {
        let idx = (s.clamp(0, (SCORE_MEDIAN.len() - 1) as i32)) as usize;
        let req = SCORE_MEDIAN[idx] as f64;
        let raw = norm_cdf((mu_h - (req + 0.50)) / sigma_h).clamp(0.03, 0.96);
        // Blend 50% calibrated deck-density pass rate + 50% heart-band Gaussian.
        let band_shift = (s_mid - s) as f64 * 0.14;
        let anchored = (cal_p + band_shift).clamp(0.04, 0.96);
        0.55 * anchored + 0.45 * raw
    };

    // Scale fold prior down when opponent has plenty of cards or already set >=1 card.
    let fold_prior = if observed && opp_zone >= 1 {
        0.10
    } else if opp_hand <= 2 {
        0.35
    } else {
        0.20
    };

    let mut archs = vec![
        OppArchetype {
            prior: fold_prior,
            ..fold
        },
        OppArchetype {
            p_pass: pass_for(s_low),
            score_dist: make_score_dist(s_low + vis_score_buff),
            prior: 0.25,
        },
        OppArchetype {
            p_pass: pass_for(s_mid),
            score_dist: make_score_dist(s_mid + vis_score_buff),
            prior: 0.35,
        },
    ];
    if s_high > s_mid {
        archs.push(OppArchetype {
            p_pass: pass_for(s_high),
            score_dist: make_score_dist(s_high + vis_score_buff),
            prior: 0.20,
        });
    }
    archs
}

/// Evaluate a single card's keep utility in `[0.0, 1.0]` for next turn's Main/Live
/// phases (used identically on hand cards and remaining deck cards so
/// `deck_avg - keep_val(c)` is an unbiased option value of cycling `c`).
fn card_keep_utility(
    cid: i16,
    db: &CardDatabase,
    next_energy: i32,
    max_stage_cost: i32,
    next_budget: i32,
    hand_lives_after: usize,
    board_hearts: &[i16; 8],
    blades: i32,
    density: f64,
    best_need: Option<&[i16; 11]>,
) -> f64 {
    let Some(card) = db.get_card(cid) else {
        return 0.1;
    };
    match card.card_type {
        CardType::Live => {
            if hand_lives_after == 0 {
                0.95
            } else if hand_lives_after == 1 {
                0.70
            } else if hand_lives_after == 2 {
                0.30
            } else if hand_lives_after == 3 {
                0.18
            } else {
                0.10
            }
        }
        CardType::Energy => 0.45,
        CardType::Member => {
            let cost = i32::from(card.cost.unwrap_or(0));
            let has_ab = !card.ability.trim().is_empty();
            // Do not treat an active-ability engine (e.g. sacrifice/recover/untap/look-top)
            // as a dead low-cost clog just because `max_stage_cost` has passed its cost!
            let is_active_engine = card.ability.contains("起動") || card.ability.contains("手札に加える");
            let mut val = if cost > max_stage_cost && cost <= next_budget {
                // Direct next-turn Baton upgrade!
                0.85 + if has_ab { 0.10 } else { 0.0 }
            } else if cost > next_budget && cost <= next_budget + 3 {
                // Reachable in 2 turns (worth holding 1 copy).
                0.45
            } else if cost <= next_energy && (has_ab || is_active_engine) {
                // Cheap engine / recover / untap utility piece.
                if is_active_engine { 0.44 } else { 0.42 }
            } else if cost <= max_stage_cost {
                // Redundant low-cost vanilla / clog: prime junk-filter target!
                0.10
            } else {
                // Unplayable high-cost brick for >2 turns.
                0.18
            };
            // Direct check-supply contribution: if this member is playable next
            // turn (`cost <= next_budget`) and supplies the exact heart colors /
            // blades needed to pass our best in-hand live, credit its marginal
            // pass-probability delta!
            if cost <= next_budget {
                if let Some(need) = best_need {
                    let mut total_deficit = 0i32;
                    let mut covered_by_card = 0i32;
                    let mut card_colors = [0i32; 8];
                    if let Some(ref bh) = card.base_heart {
                        for &(hc, cnt) in &bh.hearts {
                            let idx = hc.index();
                            if idx < 8 {
                                card_colors[idx] += i32::from(cnt);
                            }
                        }
                    }
                    for c in 1..=6 {
                        let def = (i32::from(need[c]) - i32::from(board_hearts[c])).max(0);
                        total_deficit += def;
                        covered_by_card += def.min(card_colors[c]);
                    }
                    let any_def = (i32::from(need[0]) + i32::from(need[7]) + i32::from(need[10])
                        - i32::from(board_hearts[0])
                        - i32::from(board_hearts[7]))
                    .max(0);
                    total_deficit += any_def;
                    let card_total_h: i32 = card_colors.iter().sum();
                    let extra_supply = card_total_h as f64 + f64::from(card.blade) * density;
                    if total_deficit > 0 {
                        let color_help = covered_by_card as f64 * 0.08
                            + (extra_supply / (total_deficit as f64).max(2.5)).min(1.0) * 0.08;
                        val = (val + color_help).min(0.92);
                    } else if blades < 5 && card.blade > 0 {
                        val = (val + 0.04 * f64::from(card.blade)).min(0.88);
                    }
                }
            }
            val
        }
    }
}

/// Precomputed per-leaf junk-cycling table (built ONCE per live-set / leaf
/// evaluation instead of re-scanning the full deck for fold + every 1/2-live
/// candidate). `non_lives` is sorted descending by `deck_avg - keep_utility`.
struct JunkCtx {
    non_lives: Vec<(usize, f64)>,
    /// Hardest live cards in hand `(hand_idx, need_sum)` sorted descending,
    /// used only on fold (`V15_FIX_JUNK_FLOOD=1`) to cycle excess unpassable
    /// lives when live-flooded (`total_hand_lives >= 3`).
    excess_lives: Vec<(usize, i32)>,
    deck_avg: f64,
}

fn fix_junk_flood() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| variant::env_flag("V15_FIX_JUNK_FLOOD"))
}

/// `V14_NO_FORCE_JUNK=1`: never force a junk card into the fold just because
/// we are the first attacker. EVERY portfolio builder must honour it (the
/// adversarial solver, the leaf evaluator and the UI ranking) or an A/B of
/// the ablation measures a mix of both behaviours.
fn no_force_junk() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("V14_NO_FORCE_JUNK").as_deref() == Ok("1"))
}

impl JunkCtx {
    fn build(gs: &GameState, me: u8, db: &CardDatabase) -> Self {
        Self::build_with_pool(gs, me, db, v8_model::board_pool(gs, me, db))
    }

    fn build_with_pool(gs: &GameState, me: u8, db: &CardDatabase, board_hearts: [i16; 8]) -> Self {
        let p = gs.seat_player(me);
        let max_stage_cost = p
            .stage
            .stage
            .iter()
            .filter(|&&c| c >= 0)
            .filter_map(|&c| db.get_card(c).and_then(|card| card.cost))
            .map(i32::from)
            .max()
            .unwrap_or(0);
        let next_energy = p.energy_zone.cards.len() as i32 + 1;
        let next_budget = next_energy + max_stage_cost;
        let hand_lives_now = p
            .hand
            .cards
            .iter()
            .filter(|&&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
            .count();
        let lives_ref = if fix_junk_flood() {
            hand_lives_now
        } else {
            1
        };

        let use_check_keep =
            variant::env_once!(bool, std::env::var("V14_CHECK_KEEP").as_deref() != Ok("0"));
        let (blades, density) = crate::bot::strategy_common::flip_stats(gs, me, db);
        let best_need = if use_check_keep {
            p.hand
                .cards
                .iter()
                .filter_map(|&cid| {
                    let card = db.get_card(cid)?;
                    if card.card_type != CardType::Live {
                        return None;
                    }
                    let need = v8_model::life_need(gs, cid);
                    if v8_model::has_unpassable_icon(&need) {
                        return None;
                    }
                    Some(need)
                })
                .min_by_key(|need| {
                    let s: i32 = need.iter().map(|&x| i32::from(x.max(0))).sum();
                    s
                })
        } else {
            None
        };

        let deck = &p.main_deck.cards;
        let deck_avg = if deck.is_empty() {
            0.35
        } else {
            let sum: f64 = deck
                .iter()
                .map(|&cid| {
                    card_keep_utility(
                        cid,
                        db,
                        next_energy,
                        max_stage_cost,
                        next_budget,
                        lives_ref,
                        &board_hearts,
                        blades,
                        density,
                        best_need.as_ref(),
                    )
                })
                .sum();
            sum / (deck.len() as f64)
        };

        let mut non_lives: Vec<(usize, f64)> = Vec::with_capacity(p.hand.cards.len());
        let mut excess_lives: Vec<(usize, i32)> = Vec::new();
        let mut seen_costs: Vec<(i16, usize)> = Vec::with_capacity(p.hand.cards.len());
        for (hi, &cid) in p.hand.cards.iter().enumerate() {
            let Some(card) = db.get_card(cid) else { continue };
            if card.card_type == CardType::Live {
                if fix_junk_flood() {
                    let need = v8_model::life_need(gs, cid);
                    let ns: i32 = need.iter().map(|&x| i32::from(x.max(0))).sum();
                    excess_lives.push((hi, ns));
                }
                continue;
            }
            let mut keep = card_keep_utility(
                cid,
                db,
                next_energy,
                max_stage_cost,
                next_budget,
                lives_ref,
                &board_hearts,
                blades,
                density,
                best_need.as_ref(),
            );
            if let Some(entry) = seen_costs.iter_mut().find(|(id, _)| *id == cid) {
                entry.1 += 1;
                keep *= 0.60;
            } else {
                seen_costs.push((cid, 1));
            }
            let c_cost = card.cost.unwrap_or(0);
            if c_cost > 0 {
                let same_tier_in_hand = p
                    .hand
                    .cards
                    .iter()
                    .take(hi)
                    .filter(|&&other_cid| {
                        other_cid != cid
                            && db.get_card(other_cid).is_some_and(|oc| {
                                oc.card_type == CardType::Member && oc.cost == Some(c_cost)
                            })
                    })
                    .count();
                if same_tier_in_hand >= 1 {
                    keep *= 0.78;
                }
            }
            let gain = deck_avg - keep;
            non_lives.push((hi, gain));
        }

        non_lives.sort_by(|a, b| b.1.total_cmp(&a.1));
        excess_lives.sort_unstable_by(|a, b| b.1.cmp(&a.1));
        Self {
            non_lives,
            excess_lives,
            deck_avg,
        }
    }

    fn select_for_fold(
        &self,
        max_slots: usize,
        total_hand_lives: usize,
        force_at_least_one: bool,
    ) -> (Vec<usize>, f64, usize) {
        let (mut chosen, mut total_gain) =
            self.select(max_slots, total_hand_lives, force_at_least_one);
        let mut cycled_lives = 0usize;
        if fix_junk_flood() && total_hand_lives >= 3 && chosen.len() < max_slots {
            let max_live_cycles = (total_hand_lives - 2).min(max_slots - chosen.len());
            let live_keep = if total_hand_lives >= 4 { 0.10 } else { 0.18 };
            let gain = (self.deck_avg - live_keep).max(0.05);
            for &(hi, _) in self.excess_lives.iter().take(max_live_cycles) {
                chosen.push(hi);
                total_gain += gain;
                cycled_lives += 1;
            }
        }
        (chosen, total_gain, cycled_lives)
    }

    fn select(
        &self,
        spare_slots: usize,
        hand_lives_after: usize,
        force_at_least_one: bool,
    ) -> (Vec<usize>, f64) {
        if spare_slots == 0 || self.non_lives.is_empty() {
            return (Vec::new(), 0.0);
        }
        let mut chosen = Vec::with_capacity(spare_slots);
        let mut total_gain = 0.0f64;
        let dig_threshold = if hand_lives_after == 0 { -0.18 } else { 0.02 };
        for &(hi, gain) in &self.non_lives {
            if chosen.len() >= spare_slots {
                break;
            }
            if gain > dig_threshold || (force_at_least_one && chosen.is_empty() && gain > -0.35) {
                chosen.push(hi);
                total_gain += gain;
            }
        }
        (chosen, total_gain)
    }
}

/// Select the best `0..=spare_slots` non-live junk cards to cycle via Rules
/// `8.2` + `8.3.4`, returning `(junk_indices, raw_quality_gain)`.
fn select_optimal_junk(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    excluded_live_indices: &[usize],
    spare_slots: usize,
    hand_lives_after: usize,
    force_at_least_one: bool,
) -> (Vec<usize>, f64) {
    if spare_slots == 0 {
        return (Vec::new(), 0.0);
    }
    let p = gs.seat_player(me);
    let max_stage_cost = p
        .stage
        .stage
        .iter()
        .filter(|&&c| c >= 0)
        .filter_map(|&c| db.get_card(c).and_then(|card| card.cost))
        .map(i32::from)
        .max()
        .unwrap_or(0);
    let next_energy = p.energy_zone.cards.len() as i32 + 1;
    let next_budget = next_energy + max_stage_cost;

    let use_check_keep = variant::env_once!(bool, std::env::var("V14_CHECK_KEEP").as_deref() != Ok("0"));
    let board_hearts = v8_model::board_pool(gs, me, db);
    let (blades, density) = crate::bot::strategy_common::flip_stats(gs, me, db);
    let best_need = if use_check_keep {
        p.hand
            .cards
            .iter()
            .filter_map(|&cid| {
                let card = db.get_card(cid)?;
                if card.card_type != CardType::Live {
                    return None;
                }
                let need = v8_model::life_need(gs, cid);
                if v8_model::has_unpassable_icon(&need) {
                    return None;
                }
                Some(need)
            })
            .min_by_key(|need| {
                let s: i32 = need.iter().map(|&x| i32::from(x.max(0))).sum();
                s
            })
    } else {
        None
    };

    let deck = &p.main_deck.cards;
    // Always evaluate `deck_avg` at a fixed neutral baseline (`hand_lives_after = 1`)
    // so whether a non-live card is worth cycling depends ONLY on the card's own
    // next-turn utility vs the deck's average utility — never on how many lives we
    // hold (which previously caused `hand_lives_after >= 2` hands to stop cycling
    // redundant members, and `hand_lives_after == 0` hands to over-cycle good members).
    let neutral_lives_after = if variant::env_once!(bool, std::env::var("V14_OLD_DECK_AVG").as_deref() == Ok("1")) {
        hand_lives_after
    } else {
        1
    };
    let deck_avg = if deck.is_empty() {
        0.35
    } else {
        let sum: f64 = deck
            .iter()
            .map(|&cid| {
                card_keep_utility(
                    cid,
                    db,
                    next_energy,
                    max_stage_cost,
                    next_budget,
                    neutral_lives_after,
                    &board_hearts,
                    blades,
                    density,
                    best_need.as_ref(),
                )
            })
            .sum();
        sum / (deck.len() as f64)
    };

    // Rank all non-live hand cards by `gain = deck_avg - keep_utility(c)` descending.
    let mut non_lives: Vec<(usize, f64)> = Vec::new();
    let mut seen_costs: Vec<(i16, usize)> = Vec::new();
    for (hi, &cid) in p.hand.cards.iter().enumerate() {
        if excluded_live_indices.contains(&hi) {
            continue;
        }
        let Some(card) = db.get_card(cid) else { continue };
        if card.card_type == CardType::Live {
            continue;
        }
        let mut keep = card_keep_utility(
            cid,
            db,
            next_energy,
            max_stage_cost,
            next_budget,
            hand_lives_after,
            &board_hearts,
            blades,
            density,
            best_need.as_ref(),
        );
        // Duplicate copies of the same card in hand have lower marginal keep value.
        if let Some(entry) = seen_costs.iter_mut().find(|(id, _)| *id == cid) {
            entry.1 += 1;
            keep *= 0.60;
        } else {
            seen_costs.push((cid, 1));
        }
        // Also penalize redundant members at the exact same printed cost tier
        // (we only deploy 1 Baton step per turn at a given cost tier).
        let c_cost = card.cost.unwrap_or(0);
        if c_cost > 0 {
            let same_tier_in_hand = p
                .hand
                .cards
                .iter()
                .take(hi)
                .filter(|&&other_cid| {
                    other_cid != cid
                        && db
                            .get_card(other_cid)
                            .is_some_and(|oc| oc.card_type == CardType::Member && oc.cost == Some(c_cost))
                })
                .count();
            if same_tier_in_hand >= 1 {
                keep *= 0.78;
            }
        }
        let gain = deck_avg - keep;
        non_lives.push((hi, gain));
    }

    non_lives.sort_by(|a, b| b.1.total_cmp(&a.1));

    let mut chosen = Vec::with_capacity(spare_slots);
    let mut total_gain = 0.0f64;
    for (hi, gain) in non_lives {
        if chosen.len() >= spare_slots {
            break;
        }
        // Take strictly profitable cycles, OR dig when starved of lives (`hand_lives_after == 0`),
        // OR take the cheapest 1 card when First Attacker needs count-masking (`force_at_least_one`).
        let dig_threshold = if hand_lives_after == 0 { -0.18 } else { 0.02 };
        if gain > dig_threshold || (force_at_least_one && chosen.is_empty() && gain > -0.35) {
            chosen.push(hi);
            total_gain += gain;
        }
    }

    (chosen, total_gain)
}

struct CandidatePortfolio {
    lives: Vec<usize>,
    junk: Vec<usize>,
    p_pass: f64,
    score_dist: Vec<(i32, f64)>,
    placeable_lives: usize,
    max_printed_score: i32,
    has_live_success_value: bool,
    live_start_utility: f64,
    junk_quality_gain: f64,
    hand_lives_after: usize,
}

/// Compute exact continuation adjustment in Bellman win-probability units:
/// `+ live_dig_credit + junk_quality_credit + live_success_bonus - burn_starve_cost - closer_pen`.
fn continuation_adjustment(
    cand: &CandidatePortfolio,
    p_cont: f64,
    _p_place: f64,
    deck_len: usize,
    deck_lives: usize,
    fold_pen: f64,
    my_succ: usize,
    opp_succ: usize,
) -> f64 {
    let junk_len = cand.junk.len();
    let draws_next = 1 + junk_len;

    // 1. Exact hypergeometric live-digging credit / starvation cost when hand has 0 lives left.
    //    B7: On a 0-live fold (`cand.lives.is_empty()`), price starvation relative to
    //    holding >=1 live (`-(1 - p_with) * fold_pen`) rather than a positive bonus
    //    `+(p_with - p_base) * fold_pen`. Preserves the exact junk-digging gradient
    //    within a 0-live hand while eliminating the monotonicity inversion that
    //    rewarded discarding the last live card during Main/Choice search.
    //    `V15_OLD_STARVE_SIGN=1` restores the pre-fix sign for ablation.
    let live_dig_credit = if cand.hand_lives_after == 0 && deck_len > 0 {
        static OLD_SIGN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let old_sign = *OLD_SIGN.get_or_init(|| variant::env_flag("V15_OLD_STARVE_SIGN"));
        if !old_sign && cand.lives.is_empty() {
            let p_with = p_hit_at_least_one(deck_len, deck_lives, draws_next);
            -(1.0 - p_with) * fold_pen
        } else if junk_len > 0 {
            let p_with = p_hit_at_least_one(deck_len, deck_lives, draws_next);
            let p_base = p_hit_at_least_one(deck_len, deck_lives, 1);
            (p_with - p_base).max(0.0) * fold_pen
        } else {
            0.0
        }
    } else {
        0.0
    };

    // 2. Exact hand-filtering card-quality option value.
    let filter_scale: f64 = variant::env_once!(
        f64,
        std::env::var("V14_FILTER_SCALE")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|w| (0.0..=1.0).contains(w))
            .unwrap_or(0.12)
    );
    let filter_credit = filter_scale * cand.junk_quality_gain;

    // 3. Exact live-starvation burn cost when a committed live fails:
    //    - Base option value of destroying a live card permanently (`0.095`, matching
    //      the intrinsic value of a placement ticket in Bellman units, which still
    //      matters even when holding a 2nd live in hand).
    //    - Plus the hypergeometric starvation risk `p_starve * fold_pen` of having
    //      0 lives for next turn's check.
    let base_resale: f64 = variant::env_once!(
        f64,
        std::env::var("V14_BASE_RESALE")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|w| (0.0..=0.5).contains(w))
            .unwrap_or(0.0)
    );
    let burn_scale: f64 = variant::env_once!(
        f64,
        std::env::var("V14_BURN_SCALE")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|w| (0.0..=3.0).contains(w))
            .unwrap_or(1.0)
    );
    let p_starve2: f64 = variant::env_once!(
        f64,
        std::env::var("V14_STARVE2")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|w| (0.0..=1.0).contains(w))
            .unwrap_or(0.10)
    );
    let burn_cost = if cand.lives.is_empty() || cand.placeable_lives == 0 {
        0.0
    } else {
        let p_miss_live = if deck_len > 0 {
            1.0 - p_hit_at_least_one(deck_len, deck_lives, draws_next)
        } else {
            1.0
        };
        let p_starve = match cand.hand_lives_after {
            0 => p_miss_live,
            1 => 0.35 * p_miss_live + 0.12,
            _ => p_starve2 + 0.12 * p_miss_live,
        };
        let n_lives = cand.lives.len() as f64;
        (1.0 - cand.p_pass) * (base_resale + burn_scale * p_starve * fold_pen) * n_lives
    };

    // 4. Closer conservation (温存): avoid burning a 5+pt closer on a low-odds early flip.
    let closer_pen = if !cand.lives.is_empty()
        && my_succ < 2
        && opp_succ < 2
        && cand.max_printed_score >= 5
        && cand.p_pass < 0.65
    {
        (1.0 - cand.p_pass) * 0.025 * f64::from(cand.max_printed_score - 4)
    } else {
        0.0
    };

    // 5. Non-score LiveSuccess card/energy payoff + realized LiveStart utility.
    let ls_bonus = if cand.has_live_success_value {
        cand.p_pass * 0.025
    } else {
        0.0
    };
    let live_start_bonus = if variant::env_once!(bool, variant::env_flag("V15_LIVE_START_UTIL")) {
        p_cont * cand.live_start_utility
    } else {
        0.0
    };

    // Rider bonus: pairing a placeable live with an unplaceable draw-2 utility
    // live (`PL!S-bp2-024-L` MY舞☆TONIGHT) earns 2 free cards on pass!
    let rider_bonus = if cand.lives.len() >= 2 && cand.placeable_lives > 0 && cand.placeable_lives < cand.lives.len() {
        cand.p_pass * 0.10
    } else {
        0.0
    };

    p_cont * (live_dig_credit + filter_credit - burn_cost)
        + ls_bonus
        + live_start_bonus
        + rider_bonus
        - closer_pen
}

/// Solve an `m x n` zero-sum matrix `M[i][j]` (row player maximizes, column
/// player minimizes) via 32 iterations of CFR+ / Regret Matching, returning
/// the average column-player equilibrium strategy `q` (length `n`).
fn cfr_plus_opp_strategy(m: &[Vec<f64>], priors: &[f64]) -> Vec<f64> {
    let rows = m.len();
    let cols = priors.len();
    if rows == 0 || cols == 0 {
        return Vec::new();
    }
    if cols == 1 {
        return vec![1.0];
    }

    let mut reg_r = vec![0.0f64; rows];
    let mut reg_c = vec![0.0f64; cols];
    let mut strat_r = vec![1.0 / (rows as f64); rows];
    let mut strat_c = priors.to_vec();
    let p_sum: f64 = strat_c.iter().sum();
    if p_sum > 1e-12 {
        for x in &mut strat_c {
            *x /= p_sum;
        }
    }
    let mut avg_c = vec![0.0f64; cols];
    let mut avg_r = vec![0.0f64; rows];

    for iter in 1..=32usize {
        // Compute current row & col payoffs.
        let mut u_r = vec![0.0f64; rows];
        let mut u_c = vec![0.0f64; cols];
        let mut v_game = 0.0f64;
        for i in 0..rows {
            for j in 0..cols {
                let val = m[i][j];
                u_r[i] += strat_c[j] * val;
                u_c[j] += strat_r[i] * val;
                v_game += strat_r[i] * strat_c[j] * val;
            }
        }
        // CFR+ regret updates (row maximizes, col minimizes).
        let mut sum_r = 0.0f64;
        for i in 0..rows {
            reg_r[i] = (reg_r[i] + (u_r[i] - v_game)).max(0.0);
            sum_r += reg_r[i];
        }
        let mut sum_c = 0.0f64;
        for j in 0..cols {
            reg_c[j] = (reg_c[j] + (v_game - u_c[j])).max(0.0);
            sum_c += reg_c[j];
        }
        if sum_r > 1e-12 {
            for i in 0..rows {
                strat_r[i] = reg_r[i] / sum_r;
            }
        }
        if sum_c > 1e-12 {
            for j in 0..cols {
                strat_c[j] = reg_c[j] / sum_c;
            }
        }
        let w = iter as f64;
        for j in 0..cols {
            avg_c[j] += w * strat_c[j];
        }
        for i in 0..rows {
            avg_r[i] += w * strat_r[i];
        }
    }

    let tot: f64 = avg_c.iter().sum();
    if tot > 1e-12 {
        for x in &mut avg_c {
            *x /= tot;
        }
    } else {
        return priors.to_vec();
    }
    // Permanent diagnostic: how far the 32-iteration average is from an
    // equilibrium. A large gap means the iteration budget, not the opponent
    // model, is what limits this arm.
    let tot_r: f64 = avg_r.iter().sum();
    if tot_r > 1e-12 {
        for x in &mut avg_r {
            *x /= tot_r;
        }
        log::debug!(
            "live cfr+ 32it gap={:.4} value={:.4}",
            matrix_game::nash_gap(m, &avg_r, &avg_c),
            matrix_game::expected_value(m, &avg_r, &avg_c)
        );
    }
    avg_c
}

/// Core pure-mathematical + adversarial Live-Set solver (ZERO `v8_live` / `v8_residual`).
pub fn solve_live_set_adversarial(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
) -> (Vec<usize>, Vec<usize>, f64) {
    solve_live_set_adversarial_inner(gs, me, db, false)
}

fn solve_live_set_adversarial_inner(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    omniscient_eval_only: bool,
) -> (Vec<usize>, Vec<usize>, f64) {
    let p = gs.seat_player(me);
    let opp_player = gs.seat_player(1 - me);
    let my_succ = p.success_live_card_zone.cards.len();
    let opp_succ = opp_player.success_live_card_zone.cards.len();
    let i_am_first = p.is_first_attacker;

    let my_power = v8_model::supply_hearts(gs, me, db) as f64
        + 0.72 * v8_model::active_blades(gs, me, db) as f64;
    let _opp_power = v8_model::supply_hearts(gs, 1 - me, db) as f64
        + 0.72 * v8_model::active_blades(gs, 1 - me, db) as f64;
    let board_adv = board_advantage(gs, me, db);
    let table = MacroValueTable::for_board_advantage(board_adv);

    let max_slots = usize::from(3u8.saturating_sub(p.live_card_set_limit_reduction));
    let cannot_live = gs.cannot_live_players.contains(&p.id);
    let old_cannot_live = variant::env_once!(bool, variant::env_flag("V15_OLD_CANNOT_LIVE"));
    if max_slots == 0 || (old_cannot_live && cannot_live) {
        return (Vec::new(), Vec::new(), table.value(my_succ, opp_succ, i_am_first));
    }

    let deck_len = p.main_deck.cards.len();
    let deck_lives = p
        .main_deck
        .cards
        .iter()
        .filter(|&&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
        .count();

    // Enumerate distinct lives in hand (sorted by heart requirement ascending).
    // Per Official Q68 (Rule 8.2.2), a player in `cannot_live_players` cannot
    // perform a live, so we skip live portfolios, but CAN still set up to
    // `max_slots` junk cards face-down and draw replacements.
    let mut all_live_slots: Vec<(usize, i16, i32)> = Vec::new();
    let mut distinct_lives: Vec<(usize, i16)> = Vec::new();
    let mut total_hand_lives = 0usize;
    for (hi, &cid) in p.hand.cards.iter().enumerate() {
        if db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live) {
            total_hand_lives += 1;
            if cannot_live {
                continue;
            }
            let need = v8_model::life_need(gs, cid);
            if v8_model::has_unpassable_icon(&need) {
                continue;
            }
            let need_sum: i32 = need.iter().map(|&x| i32::from(x.max(0))).sum();
            all_live_slots.push((hi, cid, need_sum));
            if !distinct_lives.iter().any(|&(_, id)| id == cid) {
                distinct_lives.push((hi, cid));
            }
        }
    }
    all_live_slots.sort_unstable_by_key(|&(_, cid, ns)| (ns, cid));

    let portfolios = build_adversarial_portfolios(
        gs,
        me,
        db,
        max_slots,
        i_am_first,
        total_hand_lives,
        &all_live_slots,
        &distinct_lives,
        my_succ,
        opp_succ,
        my_power,
    );

    let (matrix, opp_q, n_cols, adv_min_w, fa_mode, fa_w, use_cal_opp) = build_adv_matrix(
        gs,
        me,
        db,
        &portfolios,
        &table,
        my_succ,
        opp_succ,
        i_am_first,
        deck_len,
        deck_lives,
    );

    let cal_opp_pre = calibrated_opp_pre(
        gs,
        me,
        db,
        omniscient_eval_only,
        use_cal_opp,
        &table,
        my_succ,
        opp_succ,
        i_am_first,
        opp_player,
    );

    let (best_i, best_val) = score_adversarial_portfolios(
        gs,
        me,
        p,
        &portfolios,
        &table,
        &cal_opp_pre,
        &matrix,
        &opp_q,
        n_cols,
        adv_min_w,
        fa_mode,
        fa_w,
        deck_len,
        deck_lives,
        my_succ,
        opp_succ,
        i_am_first,
    );

    let chosen = &portfolios[best_i];
    // `LIVE_DEBUG=1`: every portfolio the v15 live chooser considered, with
    // its numbers, so a set decision can be read by hand (the live-game twin
    // of `DAG_DEBUG`). Real-game decisions only - inside a search world every
    // leaf would dump.
    if std::env::var_os("LIVE_DEBUG").is_some() && !crate::core::zones::SimGuard::active() {
        eprintln!(
            "LIVEDBG-BEGIN t{} me{} succ={}-{} first={} portfolios={}",
            gs.turn_number,
            me,
            my_succ,
            opp_succ,
            i_am_first,
            portfolios.len()
        );
        for (k, cand) in portfolios.iter().enumerate() {
            eprintln!(
                "LIVEDBG port{} lives={:?} junk={:?} p_pass={:.3} placeable={} max_score={} chosen={}",
                k,
                cand.lives,
                cand.junk,
                cand.p_pass,
                cand.placeable_lives,
                cand.max_printed_score,
                k == best_i
            );
        }
        eprintln!("LIVEDBG best_val={:.4}", best_val);
    }
    if variant::env_once!(bool, std::env::var("V14_TRACE_DIFF").as_deref() == Ok("1")) {
        let (v11_l, v11_j, v11_val, v11_p) =
            live_solver::solve_live_set(gs, me, db, true, usize::MAX);
        if v11_l != chosen.lives || v11_j != chosen.junk {
            let p = gs.seat_player(me);
            let h_lives = p
                .hand
                .cards
                .iter()
                .filter(|&&c| db.get_card(c).is_some_and(|card| card.card_type == CardType::Live))
                .count();
            log::debug!(
                "DIFF t{} me{} first={} succ={}-{} h_lives={} | v14(L={:?} J={:?} p={:.2} v={:.3}) vs v11(L={:?} J={:?} p={:.2} v={:.3})",
                gs.turn_number,
                me,
                p.is_first_attacker,
                p.success_live_card_zone.cards.len(),
                gs.seat_player(1 - me).success_live_card_zone.cards.len(),
                h_lives,
                chosen.lives,
                chosen.junk,
                chosen.p_pass,
                best_val,
                v11_l,
                v11_j,
                v11_p,
                v11_val
            );
        }
    }
    (chosen.lives.clone(), chosen.junk.clone(), best_val)
}

/// Phase C of `solve_live_set_adversarial_inner` (B7 split, body
/// verbatim): ablation env reads + the `|A_me| x |A_opp|` archetype
/// matrix / CFR+ opponent mixture, built only when an ablation
/// actually reads them. Returns the matrix triple plus the env
/// values the scoring loop also reads.
#[allow(clippy::too_many_arguments)]
fn build_adv_matrix(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    portfolios: &[CandidatePortfolio],
    table: &MacroValueTable,
    my_succ: usize,
    opp_succ: usize,
    i_am_first: bool,
    deck_len: usize,
    deck_lives: usize,
) -> (Vec<Vec<f64>>, Vec<f64>, usize, f64, u8, f64, bool) {
    let use_cal_opp = variant::env_once!(bool, std::env::var("V14_CAL_OPP").as_deref() != Ok("0"));
    let adv_min_w: f64 = variant::env_once!(
        f64,
        std::env::var("V14_ADV_MIN_W")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|w| (0.0..=1.0).contains(w))
            .unwrap_or(0.0)
    );
    // `v15` First-Attacker Stackelberg response (`V15_FA`: 0 = fixed prior,
    // 1 = CFR+ equilibrium mixture `opp_q`, 2 = worst-case archetype).
    // MEASURED NEGATIVE, default OFF.
    let fa_mode: u8 = variant::env_once!(
        u8,
        std::env::var("V15_FA")
            .ok()
            .and_then(|v| v.parse::<u8>().ok())
            .filter(|m| *m <= 2)
            .unwrap_or(0)
    );
    let fa_w = variant::env_once!(f64, variant::env_f64("V15_FA_W", 1.0, 0.0, 1.0));

    // Only build the `|A_me| x |A_opp|` archetype matrix and run 32-iter CFR+
    // when an ablation actually reads `matrix` or `opp_q`. In the default
    // `v14`/`v15`/`v17` path (`use_cal_opp && fa_mode == 0 && adv_min_w == 0`),
    // both were previously computed and discarded on every live-set call.
    let need_adv_matrix = !use_cal_opp
        || (i_am_first && (adv_min_w > 0.0 || (fa_mode > 0 && fa_w > 0.0)));
    let (matrix, opp_q, n_cols) = if need_adv_matrix {
        let opp_archs = build_opponent_archetypes(gs, me, db);
        let avg_opp_pass: f64 = {
            let p_sum: f64 = opp_archs.iter().map(|a| a.prior).sum();
            if p_sum > 1e-12 {
                opp_archs.iter().map(|a| a.prior * a.p_pass).sum::<f64>() / p_sum
            } else {
                0.5
            }
        };
        let fold_pen = table.fold_penalty(my_succ, opp_succ, i_am_first, avg_opp_pass.max(0.25));
        let n_rows = portfolios.len();
        let n_cols = opp_archs.len();
        let mut matrix = vec![vec![0.0f64; n_cols]; n_rows];
        for (i, cand) in portfolios.iter().enumerate() {
            for (j, oa) in opp_archs.iter().enumerate() {
                let (base_ev, p_cont, p_place) = if cand.lives.is_empty() || cand.placeable_lives == 0 {
                    let (ev0, pc, pp) = table.check_payoff_pair_ext(
                        0.0,
                        &[(0, 1.0)],
                        oa.p_pass,
                        &oa.score_dist,
                        my_succ,
                        opp_succ,
                        i_am_first,
                    );
                    let utility_bonus = if !cand.lives.is_empty() && cand.placeable_lives == 0 {
                        let scale = if opp_succ >= 2 {
                            0.02
                        } else {
                            0.10 * (1.0 - 0.65 * oa.p_pass)
                        };
                        cand.p_pass * scale
                    } else {
                        0.0
                    };
                    (ev0 + utility_bonus, pc, pp)
                } else {
                    table.check_payoff_pair_ext(
                        cand.p_pass,
                        &cand.score_dist,
                        oa.p_pass,
                        &oa.score_dist,
                        my_succ,
                        opp_succ,
                        i_am_first,
                    )
                };
                let cont_adj = continuation_adjustment(
                    cand, p_cont, p_place, deck_len, deck_lives, fold_pen, my_succ, opp_succ,
                );
                matrix[i][j] = base_ev + cont_adj;
            }
        }
        let priors: Vec<f64> = {
            let s: f64 = opp_archs.iter().map(|a| a.prior).sum();
            if s > 1e-12 {
                opp_archs.iter().map(|a| a.prior / s).collect()
            } else {
                vec![1.0 / (n_cols as f64); n_cols]
            }
        };
        let eq_q = cfr_plus_opp_strategy(&matrix, &priors);
        let cfr_w: f64 = variant::env_once!(
            f64,
            std::env::var("V14_CFR_W")
                .ok()
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|w| (0.0..=1.0).contains(w))
                .unwrap_or(0.50)
        );
        let mut opp_q = vec![0.0f64; n_cols];
        for j in 0..n_cols {
            opp_q[j] = cfr_w * eq_q[j] + (1.0 - cfr_w) * priors[j];
        }
        (matrix, opp_q, n_cols)
    } else {
        (Vec::new(), Vec::new(), 0)
    };
    (matrix, opp_q, n_cols, adv_min_w, fa_mode, fa_w, use_cal_opp)
}

/// Phase D of `solve_live_set_adversarial_inner` (B7 split, body
/// verbatim): the calibrated (or exact omniscient second-attacker)
/// opponent pre-read shared by every portfolio score.
#[allow(clippy::too_many_arguments)]
fn calibrated_opp_pre(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    omniscient_eval_only: bool,
    use_cal_opp: bool,
    table: &MacroValueTable,
    my_succ: usize,
    opp_succ: usize,
    i_am_first: bool,
    opp_player: &crate::player::Player,
) -> Option<(f64, Vec<(i32, f64)>, f64)> {
    if use_cal_opp || omniscient_eval_only {
        if omniscient_eval_only && !i_am_first {
            // Exact Second-Attacker omniscient read: inspect ONLY the actual
            // Live cards opponent already committed face-down in their zone,
            // ignoring junk cards (Rule 8.3.4).
            let opp_idx = 1 - me;
            let opp_lives: Vec<i16> = opp_player
                .live_card_zone
                .cards
                .iter()
                .copied()
                .filter(|&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
                .collect();
            if opp_lives.is_empty() {
                let fp = table.fold_penalty(my_succ, opp_succ, i_am_first, 0.25);
                Some((0.0, vec![(0, 1.0)], fp))
            } else {
                let opp_board = v8_model::board_pool(gs, opp_idx, db);
                let mut need = [0i16; 11];
                let mut total_score = 0i32;
                for &cid in &opp_lives {
                    let one = v8_model::life_need(gs, cid);
                    for (d, s) in need.iter_mut().zip(one.iter()) {
                        *d = d.saturating_add(*s);
                    }
                    total_score += v8_model::printed_score(db, cid);
                }
                let opp_blades = v8_model::active_blades(gs, opp_idx, db);
                let p_opp = live_solver::exact_pass_probability_with_refresh(
                    gs, opp_idx, db, &opp_board, &need, opp_blades,
                )
                .clamp(0.0, 1.0);
                let opp_dist = live_solver::yell_score_distribution(
                    gs, opp_idx, db, total_score, opp_blades,
                );
                let fp = table.fold_penalty(my_succ, opp_succ, i_am_first, p_opp.max(0.25));
                Some((p_opp, opp_dist, fp))
            }
        } else {
            let opp = belief::build_calibrated_opp_model(gs, me, db);
            let p_opp = opp.pass_prob.clamp(0.0, 1.0);
            let mut opp_dist: Vec<(i32, f64)> = Vec::with_capacity(8);
            for (s, &pr) in opp.score_dist.iter().enumerate() {
                if pr > 1e-6 {
                    opp_dist.push((s as i32, pr));
                }
            }
            if opp_dist.is_empty() {
                opp_dist.push((0, 1.0));
            }
            let fp = table.fold_penalty(my_succ, opp_succ, i_am_first, p_opp.max(0.25));
            Some((p_opp, opp_dist, fp))
        }
    } else {
        None
    }
}

/// Phase E of `solve_live_set_adversarial_inner` (B7 split, body
/// verbatim): score every portfolio against the calibrated opponent
/// pre-read (or the adversarial matrix when an ablation selects it)
/// and return the winning index + value.
#[allow(clippy::too_many_arguments)]
fn score_adversarial_portfolios(
    gs: &GameState,
    me: u8,
    p: &crate::player::Player,
    portfolios: &[CandidatePortfolio],
    table: &MacroValueTable,
    cal_opp_pre: &Option<(f64, Vec<(i32, f64)>, f64)>,
    matrix: &[Vec<f64>],
    opp_q: &[f64],
    n_cols: usize,
    adv_min_w: f64,
    fa_mode: u8,
    fa_w: f64,
    deck_len: usize,
    deck_lives: usize,
    my_succ: usize,
    opp_succ: usize,
    i_am_first: bool,
) -> (usize, f64) {
    let mut best_i = 0usize;
    let mut best_val = f64::NEG_INFINITY;
    for (i, cand) in portfolios.iter().enumerate() {
        let visible_count = cand.lives.len() + cand.junk.len();
        let val = if let Some((p_opp, ref opp_dist, fp)) = cal_opp_pre {
            let (base_ev, p_cont, p_place) = if cand.lives.is_empty() || cand.placeable_lives == 0 {
                let (ev0, pc, pp) = table.check_payoff_pair_ext(
                    0.0,
                    &[(0, 1.0)],
                    *p_opp,
                    opp_dist,
                    my_succ,
                    opp_succ,
                    i_am_first,
                );
                let utility_bonus = if !cand.lives.is_empty() && cand.placeable_lives == 0 {
                    let scale = if opp_succ >= 2 {
                        0.02
                    } else {
                        0.10 * (1.0 - 0.65 * *p_opp)
                    };
                    cand.p_pass * scale
                } else {
                    0.0
                };
                let open_fold_pen = if i_am_first && visible_count == 0 && !p.hand.cards.is_empty() {
                    -0.06
                } else {
                    0.0
                };
                (ev0 + utility_bonus + open_fold_pen, pc, pp)
            } else {
                table.check_payoff_pair_ext(
                    cand.p_pass,
                    &cand.score_dist,
                    *p_opp,
                    opp_dist,
                    my_succ,
                    opp_succ,
                    i_am_first,
                )
            };
            let cont_adj = continuation_adjustment(
                cand, p_cont, p_place, deck_len, deck_lives, *fp, my_succ, opp_succ,
            );
            let adv_value = if i_am_first && visible_count > 0 && fa_mode > 0 && fa_w > 0.0 {
                let adv = if fa_mode >= 2 {
                    matrix[i].iter().copied().fold(f64::INFINITY, f64::min)
                } else {
                    (0..n_cols).map(|j| opp_q[j] * matrix[i][j]).sum::<f64>()
                };
                if adv.is_finite() {
                    Some(adv)
                } else {
                    None
                }
            } else {
                None
            };
            let base = base_ev + cont_adj;
            if !cand.lives.is_empty() && cand.placeable_lives > 0 && cand.p_pass < 1e-4 {
                f64::NEG_INFINITY
            } else if i_am_first && visible_count == 0 && adv_min_w > 0.0 {
                let adv_min = matrix[i]
                    .iter()
                    .copied()
                    .fold(f64::INFINITY, f64::min);
                (1.0 - adv_min_w) * base + adv_min_w * adv_min
            } else if let Some(adv) = adv_value {
                (1.0 - fa_w) * base + fa_w * adv
            } else {
                base
            }
        } else if i_am_first && visible_count == 0 {
            // Open `c1 = 0` fold as First Attacker: opponent KNOWS we folded and
            // adversarially picks their best response (free placement!).
            if !cand.lives.is_empty() && cand.placeable_lives > 0 && cand.p_pass < 1e-4 {
                f64::NEG_INFINITY
            } else {
                matrix[i]
                    .iter()
                    .copied()
                    .fold(f64::INFINITY, f64::min)
            }
        } else {
            if !cand.lives.is_empty() && cand.placeable_lives > 0 && cand.p_pass < 1e-4 {
                f64::NEG_INFINITY
            } else {
                (0..n_cols).map(|j| opp_q[j] * matrix[i][j]).sum::<f64>()
            }
        };
        if variant::env_once!(bool, variant::env_flag("V15_TRACE_SET")) {
            eprintln!(
                "V15SET t{} me{} first={} succ={}-{} p_opp={:.3} opp_sc={:?} fp={:.3} cand{} lives={:?} junk={:?} ppass={:.3} score={:?} val={:.4}",
                gs.turn_number,
                me,
                p.is_first_attacker,
                my_succ,
                opp_succ,
                cal_opp_pre.as_ref().map(|x| x.0).unwrap_or(-1.0),
                cal_opp_pre.as_ref().map(|x| x.1.clone()).unwrap_or_default(),
                cal_opp_pre.as_ref().map(|x| x.2).unwrap_or(-1.0),
                i,
                cand.lives,
                cand.junk,
                cand.p_pass,
                cand.score_dist,
                val
            );
        }
        if val > best_val {
            best_val = val;
            best_i = i;
        }
    }
    // Permanent diagnostic: the exploitability read of the action ACTUALLY
    // chosen, not just of the CFR average. `opp_q` is the opponent mixture the
    // decision is priced against, so:
    // - `optimism`: what the model expects from the best response over the
    //   safe maximin floor. Large means we are pricing a favourable guess
    //   about the opponent, not a guaranteed edge.
    // - `safety_gap`: how far below the maximin floor the opponent can push us
    //   by best-responding to our commitment (negative is safe).
    // (`chosen` vs `br` is not logged: at the default `fa_w = 1` the pick IS the
    // best response to `opp_q`, so that difference is zero by construction.)
    if !matrix.is_empty() && n_cols > 0 {
        let br_value = (0..matrix.len())
            .map(|i| (0..n_cols).map(|j| opp_q[j] * matrix[i][j]).sum::<f64>())
            .fold(f64::NEG_INFINITY, f64::max);
        let chosen_ev: f64 = (0..n_cols).map(|j| opp_q[j] * matrix[best_i][j]).sum();
        let chosen_worst = matrix[best_i]
            .iter()
            .copied()
            .fold(f64::INFINITY, f64::min);
        let maximin = matrix
            .iter()
            .map(|r| r.iter().copied().fold(f64::INFINITY, f64::min))
            .fold(f64::NEG_INFINITY, f64::max);
        log::debug!(
            "live exploit chosen={} br={:.4} chosen={:.4} worst={:.4} maximin={:.4} optimism={:.4} safety_gap={:.4}",
            best_i,
            br_value,
            chosen_ev,
            chosen_worst,
            maximin,
            br_value - maximin,
            maximin - chosen_worst
        );
    }
    (best_i, best_val)
}

/// Phase B of `solve_live_set_adversarial_inner` (B7 split, body
/// verbatim): fold + 1-live + multi-live portfolio construction.
/// The synergy scan reads `me` via `gs.seat_player(me)` (the inner
/// fn's `p` binding) — same player, no other change.
#[allow(clippy::too_many_arguments)]
fn build_adversarial_portfolios(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    max_slots: usize,
    i_am_first: bool,
    total_hand_lives: usize,
    all_live_slots: &[(usize, i16, i32)],
    distinct_lives: &[(usize, i16)],
    my_succ: usize,
    opp_succ: usize,
    my_power: f64,
) -> Vec<CandidatePortfolio> {
    let mut portfolios: Vec<CandidatePortfolio> = Vec::with_capacity(distinct_lives.len() + 8);
    let old_deck_avg = variant::env_once!(bool, std::env::var("V14_OLD_DECK_AVG").as_deref() == Ok("1"));
    let junk_ctx = if !old_deck_avg {
        let _t = crate::timer::Timer::start("v14::junk");
        Some(JunkCtx::build(gs, me, db))
    } else {
        None
    };

    // 1. Fold + optimal junk cycle (and if First Attacker, ensure at least 1
    //    junk card if available so we don't broadcast an open `c1 = 0` fold).
    let force_junk = i_am_first && !no_force_junk();
    let (fold_junk, fold_gain, fold_cycled_lives) = if let Some(ref ctx) = junk_ctx {
        ctx.select_for_fold(max_slots, total_hand_lives, force_junk)
    } else {
        let (j, g) = select_optimal_junk(
            gs,
            me,
            db,
            &[],
            max_slots,
            total_hand_lives,
            force_junk,
        );
        (j, g, 0)
    };
    portfolios.push(CandidatePortfolio {
        lives: Vec::new(),
        junk: fold_junk,
        p_pass: 0.0,
        score_dist: vec![(0, 1.0)],
        placeable_lives: 0,
        max_printed_score: 0,
        has_live_success_value: false,
        live_start_utility: 0.0,
        junk_quality_gain: fold_gain,
        hand_lives_after: total_hand_lives.saturating_sub(fold_cycled_lives),
    });

    // Build per-leaf deck yell cache ONCE if we have at least one live card in
    // hand so all 1-live / 2-live / 3-live portfolios share a single deck scan.
    let deck_cache = if !distinct_lives.is_empty() {
        Some(live_solver::DeckYellCache::build(gs, me, db))
    } else {
        None
    };

    // 2. Every distinct 1-live portfolio + optimal spare-slot junk cycle.
    for &(li, _cid) in distinct_lives {
        let lives_after = total_hand_lives.saturating_sub(1);
        let (junk, gain) = if let Some(ref ctx) = junk_ctx {
            ctx.select(max_slots.saturating_sub(1), lives_after, false)
        } else {
            select_optimal_junk(
                gs,
                me,
                db,
                &[li],
                max_slots.saturating_sub(1),
                lives_after,
                false,
            )
        };
        let proj = live_solver::project_live_start_full_cached(
            gs,
            me,
            db,
            &[li],
            &junk,
            deck_cache.as_ref(),
        );
        portfolios.push(CandidatePortfolio {
            lives: vec![li],
            junk,
            p_pass: proj.p_pass,
            score_dist: proj.score_dist,
            placeable_lives: proj.placeable_lives,
            max_printed_score: proj.max_printed_score,
            has_live_success_value: proj.has_live_success_value,
            live_start_utility: proj.live_start_utility,
            junk_quality_gain: gain,
            hand_lives_after: lives_after,
        });
    }

    // 3. Multi-live closeout portfolios (2-live pairs, and 3-live triples when
    //    holding >=3 lives on a developed board) so `v14` wins contested 2-2
    //    closeouts and triggers 3-live synergies (e.g. Lanzhu + Eutopia).
    let no_multi = variant::env_once!(bool, std::env::var("V14_NO_MULTI").as_deref() == Ok("1"));
    let no_junk = variant::env_once!(bool, std::env::var("V14_NO_JUNK").as_deref() == Ok("1"));
    // V17 arm: v8's `V8_LATE_BAND=5` rule (39,000 paired games, +77 net,
    // p=3.1e-5) was never ported into v15's live-set pair enumeration. From
    // turn 5 on, a pair that reaches the 5-point band no single card in hand
    // reaches is the only way to close a score gap; 8.3.15 pools the hearts and
    // 8.4.7 still pays one placement, so the pair buys exactly a band.
    let late_band = variant::env_once!(bool, std::env::var("V17_LATE_BAND").as_deref() == Ok("1"));
    let max_single_score = all_live_slots
        .iter()
        .filter_map(|&(_, cid, _)| db.get_card(cid).map(|c| c.get_score()))
        .max()
        .unwrap_or(0);
    if no_junk {
        for cand in &mut portfolios {
            cand.junk.clear();
            cand.junk_quality_gain = 0.0;
        }
    }
    let has_multi_live_synergy = gs.seat_player(me).stage.stage.iter().any(|&cid| {
        cid >= 0
            && db
                .get_card(cid)
                .is_some_and(|c| c.ability.contains("ライブ中のカードが"))
    }) || gs.seat_player(me).hand.cards.iter().any(|&cid| {
        db.get_card(cid)
            .is_some_and(|c| c.ability.contains("ライブ中のカードが"))
    });
    let has_unplaceable_rider = all_live_slots.iter().any(|&(_, cid, _)| {
        !gs.can_place_card_in_zone(cid, "success_live_card_zone", &gs.seat_player(me).id)
    });
    let allow_2live = has_multi_live_synergy
        || has_unplaceable_rider
        || my_succ >= 1
        || opp_succ >= 1
        || (my_power >= 7.5 && all_live_slots.len() >= 3)
        || (late_band && gs.turn_number >= 5 && max_single_score < 5);
    if !no_multi && max_slots >= 2 && all_live_slots.len() >= 2 && allow_2live {
        let mut seen_pairs: Vec<(i16, i16)> = Vec::new();
        // `V15_PAIR_ORDER=1`: cheap pairs used to exhaust the cap, starving
        // high-score closeout pairs. Consider 8 pairs ranked by printed score.
        let score_order = variant::env_once!(
            bool,
            std::env::var("V15_PAIR_ORDER").as_deref() == Ok("1")
        );
        let pair_cap = if score_order { 8 } else { 6 };
        let mut order: Vec<(usize, usize)> = (0..all_live_slots.len())
            .flat_map(|i| ((i + 1)..all_live_slots.len()).map(move |j| (i, j)))
            .collect();
        if score_order {
            order.sort_unstable_by_key(|&(i, j)| {
                let s = |idx: usize| {
                    db.get_card(all_live_slots[idx].1)
                        .map(|c| i32::from(c.get_score()))
                        .unwrap_or(0)
                };
                -(s(i) + s(j))
            });
        }
        for (i, j) in order {
            if seen_pairs.len() >= pair_cap {
                break;
            }
            {
                let (c1, c2) = if all_live_slots[i].1 <= all_live_slots[j].1 {
                    (all_live_slots[i].1, all_live_slots[j].1)
                } else {
                    (all_live_slots[j].1, all_live_slots[i].1)
                };
                if seen_pairs.contains(&(c1, c2)) {
                    continue;
                }
                if late_band {
                    let pair_score = i32::from(db.get_card(c1).map(|c| c.get_score()).unwrap_or(0))
                        + i32::from(db.get_card(c2).map(|c| c.get_score()).unwrap_or(0));
                    if pair_score < 5 {
                        continue;
                    }
                }
                seen_pairs.push((c1, c2));
                let pair = vec![all_live_slots[i].0, all_live_slots[j].0];
                let lives_after = total_hand_lives.saturating_sub(2);
                let (junk, gain) = if let Some(ref ctx) = junk_ctx {
                    ctx.select(max_slots.saturating_sub(2), lives_after, false)
                } else {
                    select_optimal_junk(
                        gs,
                        me,
                        db,
                        &pair,
                        max_slots.saturating_sub(2),
                        lives_after,
                        false,
                    )
                };
                let proj = live_solver::project_live_start_full_cached(
                    gs,
                    me,
                    db,
                    &pair,
                    &junk,
                    deck_cache.as_ref(),
                );
                if proj.p_pass > 1e-4 {
                    portfolios.push(CandidatePortfolio {
                        lives: pair,
                        junk,
                        p_pass: proj.p_pass,
                        score_dist: proj.score_dist,
                        placeable_lives: proj.placeable_lives,
                        max_printed_score: proj.max_printed_score,
                        has_live_success_value: proj.has_live_success_value,
                        live_start_utility: proj.live_start_utility,
                        junk_quality_gain: gain,
                        hand_lives_after: lives_after,
                    });
                }
            }
        }
    }
    let allow_3live = has_multi_live_synergy
        || my_succ >= 2
        || opp_succ >= 2
        || (my_power >= 9.0 && all_live_slots.len() >= 3);
    if !no_multi && max_slots >= 3 && all_live_slots.len() >= 3 && allow_3live {
        let mut seen_triples: Vec<(i16, i16, i16)> = Vec::new();
        for i in 0..all_live_slots.len() {
            for j in (i + 1)..all_live_slots.len() {
                for k in (j + 1)..all_live_slots.len() {
                    if seen_triples.len() >= 6 {
                        break;
                    }
                    let mut tri_ids = [all_live_slots[i].1, all_live_slots[j].1, all_live_slots[k].1];
                    tri_ids.sort_unstable();
                    let key = (tri_ids[0], tri_ids[1], tri_ids[2]);
                    if seen_triples.contains(&key) {
                        continue;
                    }
                    seen_triples.push(key);
                    let tri = vec![all_live_slots[i].0, all_live_slots[j].0, all_live_slots[k].0];
                    let lives_after = total_hand_lives.saturating_sub(3);
                    let proj = live_solver::project_live_start_full_cached(
                        gs,
                        me,
                        db,
                        &tri,
                        &[],
                        deck_cache.as_ref(),
                    );
                    if proj.p_pass > 1e-4 {
                        portfolios.push(CandidatePortfolio {
                            lives: tri,
                            junk: Vec::new(),
                            p_pass: proj.p_pass,
                            score_dist: proj.score_dist,
                            placeable_lives: proj.placeable_lives,
                            max_printed_score: proj.max_printed_score,
                            has_live_success_value: proj.has_live_success_value,
                            live_start_utility: proj.live_start_utility,
                            junk_quality_gain: 0.0,
                            hand_lives_after: lives_after,
                        });
                    }
                }
            }
        }
    }
    portfolios
}

/// Fast live-phase value estimate for `main_dag` leaf evaluation: zero `v8_live` /
/// `v8_residual`, evaluating fold + up to `max_live_projections` 1-live candidates
/// (ordered by easiest heart requirement first) + 2/3-live combos when holding a
/// multi-live synergy trigger (`ライブ中のカードが`).
pub fn evaluate_live_phase_value_v14(gs: &GameState, me: u8, db: &CardDatabase) -> f64 {
    evaluate_live_phase_value_v14_ext(gs, me, db).0
}

/// Like `evaluate_live_phase_value_v14`, also returning `P(game continues)` of
/// the winning live-phase portfolio so `main_dag` can discount next-turn
/// development on match-point (`千秋楽`) turns.
pub fn evaluate_live_phase_value_v14_ext(gs: &GameState, me: u8, db: &CardDatabase) -> (f64, f64) {
    let st = board_stats(gs, me, db);
    evaluate_live_phase_value_v14_ext_with(gs, me, db, &st)
}

/// `evaluate_live_phase_value_v14_ext` with the board folds already
/// computed by the caller (the DAG leaf needs the same numbers for its
/// board section — one fold instead of three).
pub(crate) fn evaluate_live_phase_value_v14_ext_with(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    st: &BoardStats,
) -> (f64, f64) {
    let p = gs.seat_player(me);
    let opp_player = gs.seat_player(1 - me);
    let my_succ = p.success_live_card_zone.cards.len();
    let opp_succ = opp_player.success_live_card_zone.cards.len();
    let i_am_first = p.is_first_attacker;

    let my_power = st.my_hearts as f64 + 0.72 * st.my_blades as f64;
    let board_adv = board_advantage_from(&st, gs, me);
    let table = MacroValueTable::for_board_advantage(board_adv);

    let max_slots = usize::from(3u8.saturating_sub(p.live_card_set_limit_reduction));
    let cannot_live = gs.cannot_live_players.contains(&p.id);
    let old_cannot_live = variant::env_once!(bool, variant::env_flag("V15_OLD_CANNOT_LIVE"));
    if old_cannot_live && (max_slots == 0 || cannot_live) {
        return (table.value(my_succ, opp_succ, i_am_first), 1.0);
    }

    let opp = {
        let _t = crate::timer::Timer::start("v14::belief");
        belief::build_calibrated_opp_model(gs, me, db)
    };
    let p_opp = opp.pass_prob.clamp(0.0, 1.0);
    let mut opp_dist: Vec<(i32, f64)> = Vec::with_capacity(8);
    for (s, &pr) in opp.score_dist.iter().enumerate() {
        if pr > 1e-6 {
            opp_dist.push((s as i32, pr));
        }
    }
    if opp_dist.is_empty() {
        opp_dist.push((0, 1.0));
    }
    let fold_pen = table.fold_penalty(my_succ, opp_succ, i_am_first, p_opp.max(0.25));

    let deck_len = p.main_deck.cards.len();
    let deck_lives = p
        .main_deck
        .cards
        .iter()
        .filter(|&&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
        .count();

    let mut all_live_slots: Vec<(usize, i16, i32)> = Vec::new();
    let mut distinct_lives: Vec<(usize, i16, i32)> = Vec::new();
    let mut total_hand_lives = 0usize;
    for (hi, &cid) in p.hand.cards.iter().enumerate() {
        if db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live) {
            total_hand_lives += 1;
            if cannot_live || max_slots == 0 {
                continue;
            }
            let need = v8_model::life_need(gs, cid);
            if v8_model::has_unpassable_icon(&need) {
                continue;
            }
            let need_sum: i32 = need.iter().map(|&x| i32::from(x.max(0))).sum();
            all_live_slots.push((hi, cid, need_sum));
            if !distinct_lives.iter().any(|&(_, id, _)| id == cid) {
                distinct_lives.push((hi, cid, need_sum));
            }
        }
    }
    all_live_slots.sort_unstable_by_key(|&(_, cid, ns)| (ns, cid));
    distinct_lives.sort_unstable_by_key(|&(_, cid, ns)| (ns, cid));

    // Fold candidate
    let old_deck_avg = variant::env_once!(bool, std::env::var("V14_OLD_DECK_AVG").as_deref() == Ok("1"));
    let junk_ctx = if !old_deck_avg {
        let _t = crate::timer::Timer::start("v14::junk");
        Some(JunkCtx::build_with_pool(gs, me, db, st.my_pool))
    } else {
        None
    };
    let force_junk = i_am_first && !no_force_junk();
    let (fold_junk, fold_gain, fold_cycled_lives) = if let Some(ref ctx) = junk_ctx {
        ctx.select_for_fold(max_slots, total_hand_lives, force_junk)
    } else {
        let (j, g) = select_optimal_junk(
            gs,
            me,
            db,
            &[],
            max_slots,
            total_hand_lives,
            force_junk,
        );
        (j, g, 0)
    };
    let fold_cand = CandidatePortfolio {
        lives: Vec::new(),
        junk: fold_junk,
        p_pass: 0.0,
        score_dist: vec![(0, 1.0)],
        placeable_lives: 0,
        max_printed_score: 0,
        has_live_success_value: false,
        live_start_utility: 0.0,
        junk_quality_gain: fold_gain,
        hand_lives_after: total_hand_lives.saturating_sub(fold_cycled_lives),
    };

    let score_cand = |cand: &CandidatePortfolio| -> (f64, f64) {
        let visible_count = cand.lives.len() + cand.junk.len();
        let (base_ev, p_cont, p_place) = if cand.lives.is_empty() || cand.placeable_lives == 0 {
            let (ev0, pc, pp) = table.check_payoff_pair_ext(
                0.0,
                &[(0, 1.0)],
                p_opp,
                &opp_dist,
                my_succ,
                opp_succ,
                i_am_first,
            );
            let utility_bonus = if !cand.lives.is_empty() && cand.placeable_lives == 0 {
                let scale = if opp_succ >= 2 {
                    0.02
                } else {
                    0.10 * (1.0 - 0.65 * p_opp)
                };
                cand.p_pass * scale
            } else {
                0.0
            };
            let open_fold_pen = if i_am_first && visible_count == 0 && !p.hand.cards.is_empty() {
                -0.06
            } else {
                0.0
            };
            (ev0 + utility_bonus + open_fold_pen, pc, pp)
        } else {
            table.check_payoff_pair_ext(
                cand.p_pass,
                &cand.score_dist,
                p_opp,
                &opp_dist,
                my_succ,
                opp_succ,
                i_am_first,
            )
        };
        if !cand.lives.is_empty() && cand.placeable_lives > 0 && cand.p_pass < 1e-4 {
            return (f64::NEG_INFINITY, 1.0);
        }
        let cont_adj = continuation_adjustment(
            cand, p_cont, p_place, deck_len, deck_lives, fold_pen, my_succ, opp_succ,
        );
        // Inside `main_dag`, holding more cards in hand at the end of Main gives
        // free spare-slot hand-filtering options during the Live phase.
        let spare_w: f64 = variant::env_once!(
            f64,
            std::env::var("V14_SPARE_W")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0)
        );
        let spare_cycle_option = if spare_w > 0.0 && cand.junk_quality_gain > 0.0 {
            p_cont * spare_w * (cand.junk.len() as f64)
        } else {
            0.0
        };
        let burn_w: f64 = variant::env_once!(
            f64,
            std::env::var("V14_MAIN_BURN_W")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.0)
        );
        let main_burn = if burn_w > 0.0 && !cand.lives.is_empty() && cand.placeable_lives > 0 {
            (1.0 - cand.p_pass) * burn_w * (cand.lives.len() as f64)
        } else {
            0.0
        };
        // Main-phase score-band preference: in `main_dag`, when comparing two
        // board developments that both pass a live, reward building a board
        // that passes higher-scoring lives (matching `v8_live`'s score gradient).
        let score_w: f64 = variant::env_once!(
            f64,
            std::env::var("V14_MAIN_SCORE_W")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0.025)
        );
        let score_grad = if score_w > 0.0 && !cand.lives.is_empty() && cand.placeable_lives > 0 {
            cand.p_pass * score_w * f64::from(cand.max_printed_score)
        } else {
            0.0
        };
        (
            base_ev + cont_adj + spare_cycle_option - main_burn + score_grad,
            p_cont,
        )
    };

    let (mut best_val, mut best_p_cont) = score_cand(&fold_cand);

    let deck_cache = if !distinct_lives.is_empty() {
        Some(live_solver::DeckYellCache::build(gs, me, db))
    } else {
        None
    };

    // Project all distinct 1-live candidates in hand (typically 1..=3).
    for &(li, _cid, _) in &distinct_lives {
        let _t = crate::timer::Timer::start("v14::proj1");
        let lives_after = total_hand_lives.saturating_sub(1);
        let (junk, gain) = if let Some(ref ctx) = junk_ctx {
            ctx.select(max_slots.saturating_sub(1), lives_after, false)
        } else {
            select_optimal_junk(
                gs,
                me,
                db,
                &[li],
                max_slots.saturating_sub(1),
                lives_after,
                false,
            )
        };
        let proj = live_solver::project_live_start_full_cached(
            gs,
            me,
            db,
            &[li],
            &junk,
            deck_cache.as_ref(),
        );
        let cand = CandidatePortfolio {
            lives: vec![li],
            junk,
            p_pass: proj.p_pass,
            score_dist: proj.score_dist,
            placeable_lives: proj.placeable_lives,
            max_printed_score: proj.max_printed_score,
            has_live_success_value: proj.has_live_success_value,
            live_start_utility: proj.live_start_utility,
            junk_quality_gain: gain,
            hand_lives_after: lives_after,
        };
        let (v, pc) = score_cand(&cand);
        if v > best_val {
            best_val = v;
            best_p_cont = pc;
        }
    }

    // Include 2-live and 3-live combos when holding >=2 lives and either
    // developed or carrying a multi-live trigger (`ライブ中のカードが`, e.g. Lanzhu).
    let has_multi_trigger = total_hand_lives >= 2
        && (p.stage.stage.iter().any(|&cid| {
            cid >= 0
                && db
                    .get_card(cid)
                    .is_some_and(|c| c.ability.contains("ライブ中のカードが"))
        }) || p.hand.cards.iter().any(|&cid| {
            db.get_card(cid)
                .is_some_and(|c| c.ability.contains("ライブ中のカードが"))
        }));
    let has_unplaceable_rider = all_live_slots.iter().any(|&(_, cid, _)| {
        !gs.can_place_card_in_zone(cid, "success_live_card_zone", &p.id)
    });
    let allow_2live = has_multi_trigger
        || has_unplaceable_rider
        || my_succ >= 1
        || opp_succ >= 1
        || (my_power >= 7.5 && all_live_slots.len() >= 3);
    let include_multi = total_hand_lives >= 2
        && (has_multi_trigger || (st.my_hearts + st.my_blades >= 9));

    if include_multi && max_slots >= 2 && all_live_slots.len() >= 2 && allow_2live {
        let mut seen_pairs: Vec<(i16, i16)> = Vec::new();
        for i in 0..all_live_slots.len() {
            for j in (i + 1)..all_live_slots.len() {
                if seen_pairs.len() >= 4 {
                    break;
                }
                let (c1, c2) = if all_live_slots[i].1 <= all_live_slots[j].1 {
                    (all_live_slots[i].1, all_live_slots[j].1)
                } else {
                    (all_live_slots[j].1, all_live_slots[i].1)
                };
                if seen_pairs.contains(&(c1, c2)) {
                    continue;
                }
                seen_pairs.push((c1, c2));
                let pair = vec![all_live_slots[i].0, all_live_slots[j].0];
                let lives_after = total_hand_lives.saturating_sub(2);
                let (junk, gain) = if let Some(ref ctx) = junk_ctx {
                    ctx.select(max_slots.saturating_sub(2), lives_after, false)
                } else {
                    select_optimal_junk(
                        gs,
                        me,
                        db,
                        &pair,
                        max_slots.saturating_sub(2),
                        lives_after,
                        false,
                    )
                };
                let proj = live_solver::project_live_start_full_cached(
                    gs,
                    me,
                    db,
                    &pair,
                    &junk,
                    deck_cache.as_ref(),
                );
                if proj.p_pass > 1e-4 {
                    let cand = CandidatePortfolio {
                        lives: pair,
                        junk,
                        p_pass: proj.p_pass,
                        score_dist: proj.score_dist,
                        placeable_lives: proj.placeable_lives,
                        max_printed_score: proj.max_printed_score,
                        has_live_success_value: proj.has_live_success_value,
                        live_start_utility: proj.live_start_utility,
                        junk_quality_gain: gain,
                        hand_lives_after: lives_after,
                    };
                    let (v, pc) = score_cand(&cand);
                    if v > best_val {
                        best_val = v;
                        best_p_cont = pc;
                    }
                }
            }
        }
        let allow_3live = has_multi_trigger
            || my_succ >= 2
            || opp_succ >= 2
            || (my_power >= 9.0 && all_live_slots.len() >= 3);
        if max_slots >= 3 && all_live_slots.len() >= 3 && allow_3live {
            let mut seen_triples: Vec<(i16, i16, i16)> = Vec::new();
            for i in 0..all_live_slots.len() {
                for j in (i + 1)..all_live_slots.len() {
                    for k in (j + 1)..all_live_slots.len() {
                        if seen_triples.len() >= 3 {
                            break;
                        }
                        let mut tri_ids = [all_live_slots[i].1, all_live_slots[j].1, all_live_slots[k].1];
                        tri_ids.sort_unstable();
                        let key = (tri_ids[0], tri_ids[1], tri_ids[2]);
                        if seen_triples.contains(&key) {
                            continue;
                        }
                        seen_triples.push(key);
                        let tri = vec![all_live_slots[i].0, all_live_slots[j].0, all_live_slots[k].0];
                        let lives_after = total_hand_lives.saturating_sub(3);
                        let proj = live_solver::project_live_start_full_cached(
                        gs,
                        me,
                        db,
                        &tri,
                        &[],
                        deck_cache.as_ref(),
                    );
                        if proj.p_pass > 1e-4 {
                            let cand = CandidatePortfolio {
                                lives: tri,
                                junk: Vec::new(),
                                p_pass: proj.p_pass,
                                score_dist: proj.score_dist,
                                placeable_lives: proj.placeable_lives,
                                max_printed_score: proj.max_printed_score,
                                has_live_success_value: proj.has_live_success_value,
                                live_start_utility: proj.live_start_utility,
                                junk_quality_gain: 0.0,
                                hand_lives_after: lives_after,
                            };
                            let (v, pc) = score_cand(&cand);
                            if v > best_val {
                                best_val = v;
                                best_p_cont = pc;
                            }
                        }
                    }
                }
            }
        }
    }

    (best_val, best_p_cont)
}

/// Live-card-set entry point for `BotKind::V14` (pure first-principles adversarial live solver).
pub fn choose_live_set(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    let _rng = RngGuard::new();
    let me = gs.active_player_index();
    let (lives, junk, _val) = solve_live_set_adversarial(gs, me, db);
    let mut desired = lives;
    desired.extend(junk);
    emit_live_set(gs, actions, &desired)
}

/// Live-card-set entry point for `BotKind::V15`/`V16`: `v14`'s solver under
/// generation 15+. The count-conditioned opponent model and the First-Attacker
/// response are available as env arms but default OFF (both measured negative);
/// `variant` carries the generation so an explicit env knob always wins.
pub fn choose_live_set_v15(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    // Phase-0 diagnostic: isolate the live-set solver's contribution to v15.
    // Default OFF; `V11_NO_LIVE` cannot be used here because v14+ bypasses
    // `solver::choose_live_set` entirely.
    if variant::env_once!(bool, variant::env_flag("V15_NO_LIVE")) {
        return crate::bot::strategy_v8::choose_live_set(gs, actions, db);
    }
    let _gen = variant::GenGuard::enter(variant::GEN_V15);
    choose_live_set(gs, actions, db)
}

/// Evaluated Live-Set portfolio for the UI Bot Eval overlay.
#[derive(Clone, Debug)]
pub struct LivePortfolioEval {
    pub lives: Vec<usize>,
    pub junk: Vec<usize>,
    pub p_pass: f64,
    pub exp_score: f64,
    pub base_ev: f64,
    pub cont_adj: f64,
    pub total: f64,
}

/// Evaluate and rank all `v15` Live-Set portfolios (Fold + 1/2/3-live) for
/// inspection in the UI Bot Eval overlay. Read-only, preserves RNG.
pub fn ranked_live_portfolios(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
) -> Vec<LivePortfolioEval> {
    let _gen = variant::GenGuard::enter(variant::GEN_V15);
    let _rng = RngGuard::new();
    let p = gs.seat_player(me);
    let opp_player = gs.seat_player(1 - me);
    let my_succ = p.success_live_card_zone.cards.len();
    let opp_succ = opp_player.success_live_card_zone.cards.len();
    let i_am_first = p.is_first_attacker;

    let _my_power = v8_model::supply_hearts(gs, me, db) as f64
        + 0.72 * v8_model::active_blades(gs, me, db) as f64;
    let _opp_power = v8_model::supply_hearts(gs, 1 - me, db) as f64
        + 0.72 * v8_model::active_blades(gs, 1 - me, db) as f64;
    let board_adv = board_advantage(gs, me, db);
    let table = MacroValueTable::for_board_advantage(board_adv);

    let max_slots = usize::from(3u8.saturating_sub(p.live_card_set_limit_reduction));
    let cannot_live = gs.cannot_live_players.contains(&p.id);
    if max_slots == 0 {
        return Vec::new();
    }

    let deck_len = p.main_deck.cards.len();
    let deck_lives = p
        .main_deck
        .cards
        .iter()
        .filter(|&&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
        .count();

    let mut all_live_slots: Vec<(usize, i16, i32)> = Vec::new();
    let mut distinct_lives: Vec<(usize, i16)> = Vec::new();
    let mut total_hand_lives = 0usize;
    for (hi, &cid) in p.hand.cards.iter().enumerate() {
        if db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live) {
            total_hand_lives += 1;
            if cannot_live {
                continue;
            }
            let need = v8_model::life_need(gs, cid);
            if v8_model::has_unpassable_icon(&need) {
                continue;
            }
            let need_sum: i32 = need.iter().map(|&x| i32::from(x.max(0))).sum();
            all_live_slots.push((hi, cid, need_sum));
            if !distinct_lives.iter().any(|&(_, id)| id == cid) {
                distinct_lives.push((hi, cid));
            }
        }
    }
    all_live_slots.sort_unstable_by_key(|&(_, cid, ns)| (ns, cid));

    let junk_ctx = JunkCtx::build(gs, me, db);
    let mut portfolios: Vec<CandidatePortfolio> = Vec::with_capacity(distinct_lives.len() + 8);

    let (fold_junk, fold_gain) =
        junk_ctx.select(max_slots, total_hand_lives, i_am_first && !no_force_junk());
    portfolios.push(CandidatePortfolio {
        lives: Vec::new(),
        junk: fold_junk,
        p_pass: 0.0,
        score_dist: vec![(0, 1.0)],
        placeable_lives: 0,
        max_printed_score: 0,
        has_live_success_value: false,
        live_start_utility: 0.0,
        junk_quality_gain: fold_gain,
        hand_lives_after: total_hand_lives,
    });

    let deck_cache = if !distinct_lives.is_empty() {
        Some(live_solver::DeckYellCache::build(gs, me, db))
    } else {
        None
    };

    for (li, _cid) in distinct_lives {
        let lives_after = total_hand_lives.saturating_sub(1);
        let (junk, gain) = junk_ctx.select(max_slots.saturating_sub(1), lives_after, false);
        let proj = live_solver::project_live_start_full_cached(
            gs,
            me,
            db,
            &[li],
            &junk,
            deck_cache.as_ref(),
        );
        portfolios.push(CandidatePortfolio {
            lives: vec![li],
            junk,
            p_pass: proj.p_pass,
            score_dist: proj.score_dist,
            placeable_lives: proj.placeable_lives,
            max_printed_score: proj.max_printed_score,
            has_live_success_value: proj.has_live_success_value,
            live_start_utility: proj.live_start_utility,
            junk_quality_gain: gain,
            hand_lives_after: lives_after,
        });
    }

    if max_slots >= 2 && all_live_slots.len() >= 2 {
        let mut seen_pairs: Vec<(i16, i16)> = Vec::new();
        for i in 0..all_live_slots.len() {
            for j in (i + 1)..all_live_slots.len() {
                if seen_pairs.len() >= 6 {
                    break;
                }
                let key = (
                    all_live_slots[i].1.min(all_live_slots[j].1),
                    all_live_slots[i].1.max(all_live_slots[j].1),
                );
                if seen_pairs.contains(&key) {
                    continue;
                }
                seen_pairs.push(key);
                let pair = vec![all_live_slots[i].0, all_live_slots[j].0];
                let lives_after = total_hand_lives.saturating_sub(2);
                let (junk, gain) =
                    junk_ctx.select(max_slots.saturating_sub(2), lives_after, false);
                let proj = live_solver::project_live_start_full_cached(
                    gs,
                    me,
                    db,
                    &pair,
                    &junk,
                    deck_cache.as_ref(),
                );
                if proj.p_pass > 1e-4 {
                    portfolios.push(CandidatePortfolio {
                        lives: pair,
                        junk,
                        p_pass: proj.p_pass,
                        score_dist: proj.score_dist,
                        placeable_lives: proj.placeable_lives,
                        max_printed_score: proj.max_printed_score,
                        has_live_success_value: proj.has_live_success_value,
                        live_start_utility: proj.live_start_utility,
                        junk_quality_gain: gain,
                        hand_lives_after: lives_after,
                    });
                }
            }
        }
    }

    let opp = belief::build_calibrated_opp_model(gs, me, db);
    let p_opp = opp.pass_prob.clamp(0.0, 1.0);
    let mut opp_dist: Vec<(i32, f64)> = Vec::with_capacity(8);
    for (s, &pr) in opp.score_dist.iter().enumerate() {
        if pr > 1e-6 {
            opp_dist.push((s as i32, pr));
        }
    }
    if opp_dist.is_empty() {
        opp_dist.push((0, 1.0));
    }
    let fp = table.fold_penalty(my_succ, opp_succ, i_am_first, p_opp.max(0.25));

    let mut out = Vec::with_capacity(portfolios.len());
    for cand in portfolios {
        if !cand.lives.is_empty() && cand.placeable_lives > 0 && cand.p_pass < 1e-4 {
            continue;
        }
        let visible_count = cand.lives.len() + cand.junk.len();
        let (base_ev, p_cont, p_place) = if cand.lives.is_empty() || cand.placeable_lives == 0 {
            let (ev0, pc, pp) = table.check_payoff_pair_ext(
                0.0,
                &[(0, 1.0)],
                p_opp,
                &opp_dist,
                my_succ,
                opp_succ,
                i_am_first,
            );
            let utility_bonus = if !cand.lives.is_empty() && cand.placeable_lives == 0 {
                let scale = if opp_succ >= 2 {
                    0.02
                } else {
                    0.10 * (1.0 - 0.65 * p_opp)
                };
                cand.p_pass * scale
            } else {
                0.0
            };
            let open_fold_pen = if i_am_first && visible_count == 0 && !p.hand.cards.is_empty() {
                -0.06
            } else {
                0.0
            };
            (ev0 + utility_bonus + open_fold_pen, pc, pp)
        } else {
            table.check_payoff_pair_ext(
                cand.p_pass,
                &cand.score_dist,
                p_opp,
                &opp_dist,
                my_succ,
                opp_succ,
                i_am_first,
            )
        };
        let cont_adj = continuation_adjustment(
            &cand, p_cont, p_place, deck_len, deck_lives, fp, my_succ, opp_succ,
        );
        let exp_score: f64 = cand.score_dist.iter().map(|&(s, pr)| (s as f64) * pr).sum();
        out.push(LivePortfolioEval {
            lives: cand.lives,
            junk: cand.junk,
            p_pass: cand.p_pass,
            exp_score,
            base_ev,
            cont_adj,
            total: base_ev + cont_adj,
        });
    }
    out.sort_by(|a, b| b.total.total_cmp(&a.total));
    out
}

/// EVALUATION ONLY — CHEATS (`vbr15`). Same `v15` live-set portfolio solver
/// with `OppModel::omniscient` in place of `belief::build_calibrated_opp_model`,
/// measuring the exact information ceiling left in `v15`'s Live-set phase.
pub fn choose_live_set_vbr15(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    let _gen = variant::GenGuard::enter(variant::GEN_V15);
    let _rng = RngGuard::new();
    let me = gs.active_player_index();
    let (lives, junk, _val) = solve_live_set_adversarial_inner(gs, me, db, true);
    let mut desired = lives;
    desired.extend(junk);
    emit_live_set(gs, actions, &desired)
}
