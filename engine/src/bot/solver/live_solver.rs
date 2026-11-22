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
//! 5. **Exact multivariate-hypergeometric own-pass DP** (`v10_live_solver`)
//!    fed into the **Exact 18-state outer Bellman value table** (`MacroValueTable`).

use crate::bot::strategy_common::{emit_live_set, hc_index, Acc, Pool};
use crate::bot::v10_live_solver;
use crate::bot::v8_live::{self, LiveCfg};
use crate::bot::v8_model::{self, FlipSampler, RngGuard, PLACEMENT_CREDIT};
use crate::card::{CardDatabase, CardType};
use crate::game_setup::{self, Action};
use crate::game_state::GameState;

use super::belief;
use super::choice_eval;
use super::macro_dp::MacroValueTable;

pub(crate) struct ProjectedCheck {
    pub(crate) p_pass: f64,
    pub(crate) score_dist: Vec<(i32, f64)>,
    pub(crate) placeable_lives: usize,
    pub(crate) unplaceable_lives: usize,
    pub(crate) max_printed_score: i32,
    pub(crate) has_live_success_value: bool,
}

fn card_yell_vector(
    card: &crate::card::Card,
    override_color: Option<crate::card::HeartColor>,
) -> (Pool, u8) {
    let mut hearts = crate::card::BaseHeart {
        hearts: crate::card::HeartMap::new(),
    };
    let mut total = [0u8; 8];
    let mut cheer = 0u8;
    crate::turn::live::process_yell_revealed_card_icons(
        card,
        override_color,
        &mut hearts,
        &mut total,
        &mut cheer,
    );
    (total.map(i16::from), cheer)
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
        return v10_live_solver::exact_pass_probability(&sampler, board, need);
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
    v10_live_solver::exact_pass_probability(&sampler, &post_deck_board, need)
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
    if score_icon_cards == 0 {
        return vec![(eff_base, 1.0)];
    }
    let p_hit = (score_icon_cards as f64 / pool_len as f64).clamp(0.0, 1.0);
    let max_k = pool_draws.min(4);
    let mut out = Vec::with_capacity(max_k + 1);
    let mut comb = 1.0f64;
    let mut sum_p = 0.0f64;
    for k in 0..=max_k {
        if k > 0 {
            comb = comb * (pool_draws - k + 1) as f64 / (k as f64);
        }
        let prob = comb * p_hit.powi(k as i32) * (1.0 - p_hit).powi((pool_draws - k) as i32);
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

fn compact_clone(gs: &GameState) -> GameState {
    let mut sim = gs.clone();
    sim.debug_trace.clear();
    sim.rule_log.clear();
    sim.structured_log.clear();
    sim.game_state_history.clear();
    sim
}

/// Estimate expected score bonus from `LiveSuccess` abilities on the committed
/// live cards (e.g. `deck_refreshed_this_turn` -> +2, `ALLブレード` flipped -> +1).
fn estimate_live_success_score_bonus(
    sim: &GameState,
    me: u8,
    db: &CardDatabase,
    live_ids: &[i16],
    blades: i32,
    sampler: &FlipSampler,
) -> i32 {
    let p = sim.seat_player(me);
    let mut bonus = 0i32;

    // Precompute probability of flipping >= 1 BAll (slot 7 in sampler.cats).
    let deck_len = sampler.deck_len;
    let ball_count: usize = sampler
        .cats
        .iter()
        .filter(|(vec, _)| vec[7] > 0)
        .map(|(_, cnt)| *cnt as usize)
        .sum();
    let p_hit_ball = if deck_len > 0 && blades > 0 && ball_count > 0 {
        let p_miss_one = 1.0 - (ball_count as f64 / deck_len as f64);
        1.0 - p_miss_one.powi(blades)
    } else {
        0.0
    };

    for &cid in live_ids {
        let Some(card) = db.get_card(cid) else { continue };
        let txt: &str = &card.ability;
        if !txt.contains("ライブ成功時") || !txt.contains("スコア") {
            continue;
        }
        // Refresh-this-turn score bonus (e.g. PL!S-bp2-022-L: +2 if deck refreshed this turn).
        if txt.contains("リフレッシュ") {
            if p.deck_refreshed_this_turn {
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
            if p_hit_ball >= 0.45 {
                bonus += 1;
            }
        }
    }
    bonus
}

/// Clone `gs`, place the candidate's live cards into `me`'s `live_card_zone`,
/// execute `LiveStart` abilities (resolving up to 3 pending choice prompts via
/// `choice_eval`), and read back exact post-trigger hearts, blades,
/// requirements, placeability, and score.
pub(crate) fn project_live_start_full(
    gs: &GameState,
    me: u8,
    db: &CardDatabase,
    live_hand_indices: &[usize],
    junk_hand_indices: &[usize],
) -> ProjectedCheck {
    let mut sim = compact_clone(gs);
    let me_id = sim.seat_player(me).id.clone();

    let mut live_ids: Vec<i16> = Vec::with_capacity(live_hand_indices.len());
    let mut remove_indices: Vec<usize> =
        Vec::with_capacity(live_hand_indices.len() + junk_hand_indices.len());
    {
        let hand = &sim.seat_player(me).hand.cards;
        for &hi in live_hand_indices {
            if let Some(&cid) = hand.get(hi) {
                live_ids.push(cid);
                remove_indices.push(hi);
            }
        }
        for &hi in junk_hand_indices {
            if hi < hand.len() {
                remove_indices.push(hi);
            }
        }
    }

    remove_indices.sort_unstable_by(|a, b| b.cmp(a));
    remove_indices.dedup();
    {
        let p = sim.seat_player_mut(me);
        for hi in remove_indices {
            if hi < p.hand.cards.len() {
                p.hand.cards.remove(hi);
            }
        }
        for &cid in &live_ids {
            let _ = p.live_card_zone.add_card(cid, db);
        }
        p.live_card_zone.face_up = true;
    }

    // Re-evaluate Constant (常時) abilities that read `live_card_zone` (e.g.
    // 15-cost Lanzhu's +2 ALL hearts + 2 blades when >=3 cards are in live zone)
    // before firing LiveStart abilities, matching `TurnEngine` phase order.
    crate::turn::TurnEngine::check_timing(&mut sim);
    crate::turn::TurnEngine::trigger_live_start_abilities(&mut sim, &me_id);
    sim.process_pending_auto_abilities(&me_id);
    crate::turn::TurnEngine::check_timing(&mut sim);

    for _ in 0..3 {
        if !sim.has_pending_choice() {
            break;
        }
        let acts = game_setup::generate_possible_actions(&sim);
        if acts.is_empty() {
            break;
        }
        let chosen = choice_eval::choose_choice_action(&sim, &acts, me);
        let _ = crate::bin_common::execute_and_settle(&mut sim, &chosen);
    }

    let board = v8_model::board_pool(&sim, me, db);
    let sampler = FlipSampler::build(&sim, me, db);
    let blades = v8_model::active_blades(&sim, me, db);

    let mut need: Acc = [0i16; 11];
    let mut total_score: i32 = 0;
    let mut placeable_lives = 0usize;
    let mut unplaceable_lives = 0usize;
    let mut max_printed_score = 0i32;
    let mut has_live_success_value = false;
    let zone_lives: Vec<i16> = sim
        .seat_player(me)
        .live_card_zone
        .cards
        .iter()
        .copied()
        .filter(|&cid| db.get_card(cid).is_some_and(|c| c.card_type == CardType::Live))
        .collect();

    for &cid in &zone_lives {
        let Some(card) = db.get_card(cid) else { continue };
        max_printed_score = max_printed_score.max(i32::from(card.get_score()));
        let ab: &str = &card.ability;
        if ab.contains("ライブ成功時")
            && (ab.contains("引く") || ab.contains("手札に加える") || ab.contains("エネルギー"))
        {
            has_live_success_value = true;
        }
        if sim.can_place_card_in_zone(cid, "success_live_card_zone", &me_id) {
            placeable_lives += 1;
        } else {
            unplaceable_lives += 1;
        }

        let set_score = sim.mods.get_score_set_modifier(cid);
        let additive = sim.mods.get_score_modifier(cid) - set_score;
        let s = if set_score != 0 {
            i32::from(crate::constants::overridden_stat(set_score, additive))
        } else {
            i32::from(crate::constants::effective_stat(card.get_score(), additive))
        };
        total_score += s;

        if let Some(nh) = card.need_heart.as_ref() {
            if let Some(eff) = crate::core::stats_pipeline::effective_need_heart(
                Some(nh),
                cid,
                &sim.mods.need_heart_modifiers,
            ) {
                for (color, wanted) in &eff.hearts {
                    let idx = hc_index(*color);
                    need[idx] = need[idx].saturating_add(i16::from(*wanted));
                }
            } else {
                let one = v8_model::life_need(&sim, cid);
                for (dst, src) in need.iter_mut().zip(one.iter()) {
                    *dst = dst.saturating_add(*src);
                }
            }
        }
    }
    total_score += estimate_live_success_score_bonus(&sim, me, db, &zone_lives, blades, &sampler);
    let score_dist = yell_score_distribution(&sim, me, db, total_score, blades);
    let p_pass = exact_pass_probability_with_refresh(&sim, me, db, &board, &need, blades);

    ProjectedCheck {
        p_pass,
        score_dist,
        placeable_lives,
        unplaceable_lives,
        max_printed_score,
        has_live_success_value,
    }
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

    let (mut candidates, _raw_opp) = v8_live::score_candidates(gs, me, db, LiveCfg::default());
    let opp = belief::build_calibrated_opp_model(gs, me, db);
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
            let proj = project_live_start_full(gs, me, db, &cand.lives, &cand.junk);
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
    let (_, _, val, _) = solve_live_set(gs, me, db, include_multi, 2);
    val
}

/// Ultra-fast 1-live value estimate for inner `v12` PIMC rollout steps.
pub fn evaluate_live_phase_value_fast(gs: &GameState, me: u8, db: &CardDatabase) -> f64 {
    let (_, _, val, _) = solve_live_set(gs, me, db, false, 1);
    val
}

/// Fast live-set selector for inner `v12` PIMC rollout steps.
pub fn choose_live_set_fast(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    let me = gs.active_player_index();
    let (lives, junk, _, _) = solve_live_set(gs, me, db, false, 3);
    let mut desired = lives;
    desired.extend(junk);
    emit_live_set(gs, actions, &desired)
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
