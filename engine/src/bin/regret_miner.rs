//! Decision-level regret miner & oracle decomposition for `v15`.
//!
//! Plays `v15 vs v15` games in parallel across decks. At every non-trivial
//! decision point (`actions.len() >= 2`), evaluates `v15`'s chosen action
//! against legal alternatives via:
//!   1. **Fair-CRN Oracle** (`D` determinizations with own deck & opponent
//!      hidden zones shuffled identically across candidates, played to
//!      completion by `v15` on both seats).
//!      Reports BOTH raw max-over-candidates regret AND **unbiased split-half
//!      cross-validated regret** (pick `a*` on worlds `0..D/2`, evaluate
//!      `win(a*) - win(a_bot)` on held-out worlds `D/2..D`) so winner's curse
//!      is strictly eliminated.
//!   2. **Hindsight / Exact-Deck Oracle** (1 rollout on the unshuffled true
//!      state) to separate hidden-info/draw-luck headroom from fair-play error.
//!
//! Usage:
//!   regret_miner [--time SECS] [--games N] [--dets D] [--max-cands K] [--seed S] [--jobs J] [deck1 deck2 ...]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use rabuka_engine::bin_common::{deal_default_game, fresh_database, load_deck};
use rabuka_engine::bot::registry::BotKind;
use rabuka_engine::bot::solver::{self, live_game};
use rabuka_engine::card::CardDatabase;
use rabuka_engine::game_setup::{self, Action, ActionType};
use rabuka_engine::game_state::{GameResult, GameState, Phase};
use rabuka_engine::turn::TurnEngine;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Bucket {
    Mulligan,
    Main,
    MainChoice,
    LiveSet,
    PerfChoice,
}

impl Bucket {
    const ALL: [Bucket; 5] = [
        Bucket::Mulligan,
        Bucket::Main,
        Bucket::MainChoice,
        Bucket::LiveSet,
        Bucket::PerfChoice,
    ];

    fn name(self) -> &'static str {
        match self {
            Bucket::Mulligan => "Mulligan",
            Bucket::Main => "Main",
            Bucket::MainChoice => "MainChoice",
            Bucket::LiveSet => "LiveSet",
            Bucket::PerfChoice => "PerfChoice",
        }
    }
}

#[derive(Clone, Debug)]
struct DecisionRegret {
    deck: String,
    game_idx: u32,
    turn: u8,
    bucket: Bucket,
    me: u8,
    my_succ: usize,
    opp_succ: usize,
    active_energy: usize,
    n_eval: usize,
    bot_desc: String,
    best_desc: String,
    bot_fair_wr: f64,
    best_fair_wr: f64,
    raw_fair_regret: f64,
    unbiased_fair_regret: f64,
    both_halves_agree: bool,
    hindsight_regret: f64,
    disagreed: bool,
}

#[inline]
fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut x = *state;
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

fn shuffle_slice<T>(slice: &mut [T], rng: &mut u64) {
    for i in (1..slice.len()).rev() {
        let j = (splitmix64(rng) as usize) % (i + 1);
        slice.swap(i, j);
    }
}

fn determinize_fair(gs: &GameState, me: u8, det_idx: u64) -> GameState {
    let mut sim = gs.sim_clone();
    let mut rng = (u64::from(gs.turn_number) << 40)
        ^ (u64::from(me) << 32)
        ^ (gs.action_history.len() as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ det_idx.wrapping_mul(0xD1B5_4A32_D192_ED03)
        ^ 0xA076_1D64_78BD_642F;

    shuffle_slice(&mut sim.seat_player_mut(me).main_deck.cards, &mut rng);

    let opp_idx = 1 - me;
    let opp = sim.seat_player_mut(opp_idx);
    let hand_len = opp.hand.cards.len();
    let hide_live = !opp.live_card_zone.face_up && !opp.live_card_zone.cards.is_empty();
    let live_len = if hide_live {
        opp.live_card_zone.cards.len()
    } else {
        0
    };

    let mut hidden: Vec<i16> =
        Vec::with_capacity(hand_len + opp.main_deck.cards.len() + live_len);
    hidden.extend_from_slice(&opp.hand.cards);
    hidden.extend_from_slice(&opp.main_deck.cards);
    if hide_live {
        hidden.extend_from_slice(&opp.live_card_zone.cards);
    }
    shuffle_slice(&mut hidden, &mut rng);

    let mut cursor = 0usize;
    opp.hand.cards.clear();
    opp.hand
        .cards
        .extend_from_slice(&hidden[cursor..cursor + hand_len]);
    cursor += hand_len;
    if hide_live {
        opp.live_card_zone.cards.clear();
        opp.live_card_zone
            .cards
            .extend_from_slice(&hidden[cursor..cursor + live_len]);
        cursor += live_len;
    }
    opp.main_deck.cards.clear();
    opp.main_deck.cards.extend_from_slice(&hidden[cursor..]);
    sim
}

fn v15_choose(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    if actions.len() == 1 {
        return actions[0].clone();
    }
    if gs.has_pending_choice() {
        let me = gs.active_player_index();
        return solver::choose_action_v15(gs, actions, me);
    }
    match gs.current_phase {
        Phase::RockPaperScissors => {
            let idx = (gs.action_history.len() + usize::from(gs.active_player_index())) % actions.len();
            actions[idx].clone()
        }
        Phase::ChooseFirstAttacker => BotKind::V15.choose_first_attacker(gs, actions),
        Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker => {
            solver::choose_mulligan(gs, actions, db)
        }
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker => {
            live_game::choose_live_set_v15(gs, actions, db)
        }
        _ => {
            let me = gs.active_player_index();
            solver::choose_action_v15(gs, actions, me)
        }
    }
}

fn action_sig(a: &Action) -> String {
    let p = a.parameters.as_ref();
    format!(
        "{:?}|{:?}|{:?}|{:?}|{:?}|{:?}|{:?}",
        a.action_type,
        p.and_then(|x| x.card_id),
        p.and_then(|x| x.card_index),
        p.and_then(|x| x.stage_area.as_deref()),
        p.and_then(|x| x.ability_index),
        p.and_then(|x| x.use_baton_touch),
        p.and_then(|x| x.card_indices.as_ref()),
    )
}

fn short_action_desc(gs: &GameState, a: &Action) -> String {
    let p = a.parameters.as_ref();
    let card_str = p
        .and_then(|x| x.card_id)
        .and_then(|id| gs.card_database.get_card(id))
        .map(|c| format!("{}({})", c.card_no, c.name))
        .unwrap_or_default();
    let pos = p
        .and_then(|x| x.stage_area.as_deref())
        .unwrap_or("");
    let baton = if p.and_then(|x| x.use_baton_touch) == Some(true) {
        " [baton]"
    } else {
        ""
    };
    if !card_str.is_empty() {
        format!("{:?} {} {}{}", a.action_type, card_str, pos, baton)
            .trim()
            .to_string()
    } else if !a.description.is_empty() {
        format!("{:?}: {}", a.action_type, a.description)
    } else {
        format!("{:?}", a.action_type)
    }
}

/// Fast rollout policy for the tail (matches `v18`'s rollout actors — ~20x faster
/// than full 3-pass Main DAG + Live-Set simulation on every future turn).
fn rollout_choose_fast(sim: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    if actions.len() == 1 {
        return actions[0].clone();
    }
    let actor = sim.active_player_index();
    if sim.has_pending_choice() {
        return match sim.current_phase {
            Phase::Main => solver::main_dag::choose_fast_in_dag_choice(sim, actions, actor),
            _ => solver::choice_eval::choose_choice_action(sim, actions, actor),
        };
    }
    match sim.current_phase {
        Phase::RockPaperScissors => {
            let idx = (sim.action_history.len() + usize::from(actor)) % actions.len();
            actions[idx].clone()
        }
        Phase::ChooseFirstAttacker => BotKind::V15.choose_first_attacker(sim, actions),
        Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker => {
            solver::mulligan::choose_mulligan_heuristic(sim, actions, db)
        }
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker => {
            solver::live_solver::choose_live_set_fast_nosim(sim, actions, db)
        }
        Phase::Main => solver::main_dag::choose_main_action_fast(sim, actions, actor),
        _ => solver::choose_action_v15(sim, actions, actor),
    }
}

/// Play a cloned state out to game end: exact `v15` on the current turn,
/// fast `v15` actors on subsequent turns.
/// Returns `1.0` if `me` wins, `0.0` if `me` loses, `0.5` on draw/cap.
fn rollout_v15(mut sim: GameState, first_action: &Action, me: u8, rng_seed: u32) -> f64 {
    let saved_rng = rabuka_engine::rng::checkpoint();
    rabuka_engine::rng::seed(rng_seed);
    let start_turn = sim.turn_number;
    let _ = game_setup::execute_action(&mut sim, first_action);
    game_setup::settle_single_player_state(&mut sim);

    let db = Arc::clone(&sim.card_database);
    let mut steps = 0u32;
    while steps < 500 {
        steps += 1;
        TurnEngine::check_victory_condition(&mut sim);
        if sim.game_result != GameResult::Ongoing {
            break;
        }
        if game_setup::auto_advance_one(&mut sim) {
            continue;
        }
        let actions = game_setup::generate_possible_actions(&sim);
        if actions.is_empty() {
            TurnEngine::advance_phase(&mut sim);
            continue;
        }
        let act = if sim.turn_number == start_turn {
            v15_choose(&sim, &actions, &db)
        } else {
            rollout_choose_fast(&sim, &actions, &db)
        };
        let _ = game_setup::execute_action(&mut sim, &act);
        game_setup::settle_single_player_state(&mut sim);
    }

    rabuka_engine::rng::restore(saved_rng);
    let me_first = sim.seat_player(me).is_first_attacker;
    match sim.game_result {
        GameResult::FirstAttackerWins => if me_first { 1.0 } else { 0.0 },
        GameResult::SecondAttackerWins => if !me_first { 1.0 } else { 0.0 },
        GameResult::Draw | GameResult::Ongoing => 0.5,
    }
}

/// Select up to `max_cands` distinct candidate indices, always including `bot_idx`,
/// plus Pass / UseAbility / Confirm actions and diverse card_ids.
fn pick_candidates(actions: &[Action], bot_idx: usize, max_cands: usize) -> Vec<usize> {
    if actions.len() <= max_cands {
        return (0..actions.len()).collect();
    }
    let mut chosen = Vec::with_capacity(max_cands);
    let mut seen_idx = HashSet::new();
    chosen.push(bot_idx);
    seen_idx.insert(bot_idx);

    // Always include Pass / Confirm / Skip if present
    for (i, a) in actions.iter().enumerate() {
        if chosen.len() >= max_cands {
            break;
        }
        if matches!(
            a.action_type,
            ActionType::Pass
                | ActionType::ConfirmLiveCardSet
                | ActionType::ConfirmMulligan
                | ActionType::SkipMulligan
                | ActionType::UseAbility
        ) && seen_idx.insert(i)
        {
            chosen.push(i);
        }
    }

    // Add diverse card_ids / hand_indices
    let mut seen_cards = HashSet::new();
    if let Some(cid) = actions[bot_idx].parameters.as_ref().and_then(|p| p.card_id) {
        seen_cards.insert(cid);
    }
    for (i, a) in actions.iter().enumerate() {
        if chosen.len() >= max_cands {
            break;
        }
        if seen_idx.contains(&i) {
            continue;
        }
        let cid = a.parameters.as_ref().and_then(|p| p.card_id);
        if cid.is_none() || seen_cards.insert(cid.unwrap()) {
            seen_idx.insert(i);
            chosen.push(i);
        }
    }

    // Fill any remaining slots evenly
    for i in 0..actions.len() {
        if chosen.len() >= max_cands {
            break;
        }
        if seen_idx.insert(i) {
            chosen.push(i);
        }
    }
    chosen
}

fn classify_bucket(gs: &GameState) -> Option<Bucket> {
    match gs.current_phase {
        Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker => Some(Bucket::Mulligan),
        Phase::Main => {
            if gs.has_pending_choice() {
                Some(Bucket::MainChoice)
            } else {
                Some(Bucket::Main)
            }
        }
        Phase::LiveCardSetFirstAttacker | Phase::LiveCardSetSecondAttacker => Some(Bucket::LiveSet),
        Phase::FirstAttackerPerformance
        | Phase::SecondAttackerPerformance
        | Phase::LiveVictoryDetermination => {
            if gs.has_pending_choice() {
                Some(Bucket::PerfChoice)
            } else {
                None
            }
        }
        _ => None,
    }
}

fn mine_one_game(
    db: &Arc<CardDatabase>,
    deck_name: &str,
    deck_cards: &[String],
    game_idx: u32,
    base_seed: u32,
    n_dets: usize,
    max_cands: usize,
) -> Vec<DecisionRegret> {
    let mut db_mut = Arc::clone(db);
    let (t1, t2) =
        game_setup::build_two_decks(&mut db_mut, deck_cards, deck_cards).expect("build decks");

    let game_seed = base_seed
        .wrapping_mul(2_654_435_761)
        .wrapping_add(game_idx.wrapping_mul(1_013_904_223))
        .wrapping_add(17);
    rabuka_engine::rng::seed(game_seed);

    let mut gs = deal_default_game(&db_mut, &t1, &t2);
    let mut out = Vec::new();
    let half = (n_dets / 2).max(1);

    let mut steps = 0u32;
    while steps < 500 {
        steps += 1;
        TurnEngine::check_victory_condition(&mut gs);
        if gs.game_result != GameResult::Ongoing {
            break;
        }
        if game_setup::auto_advance_one(&mut gs) {
            continue;
        }
        let actions = game_setup::generate_possible_actions(&gs);
        if actions.is_empty() {
            TurnEngine::advance_phase(&mut gs);
            continue;
        }

        let bot_act = v15_choose(&gs, &actions, &db_mut);
        let bucket = classify_bucket(&gs);

        if let Some(b) = bucket {
            if actions.len() >= 2 {
                let bot_sig = action_sig(&bot_act);
                let bot_idx = actions
                    .iter()
                    .position(|a| action_sig(a) == bot_sig)
                    .unwrap_or(0);
                let cand_indices = pick_candidates(&actions, bot_idx, max_cands);

                let me = if matches!(
                    gs.current_phase,
                    Phase::MulliganFirstAttacker | Phase::MulliganSecondAttacker
                ) {
                    gs.mulligan_owner_index()
                        .map(|i| i as u8)
                        .unwrap_or_else(|| gs.active_player_index())
                } else {
                    gs.active_player_index()
                };

                // Fair-CRN worlds: evaluate every candidate on identical determinizations
                let mut scores_h1 = vec![0.0f64; cand_indices.len()];
                let mut scores_h2 = vec![0.0f64; cand_indices.len()];

                for d in 0..n_dets {
                    let det_state = determinize_fair(&gs, me, (d as u64) + (game_idx as u64) * 97);
                    let r_seed = game_seed
                        .wrapping_add(steps.wrapping_mul(7919))
                        .wrapping_add((d as u32).wrapping_mul(104_729));
                    for (ci, &ai) in cand_indices.iter().enumerate() {
                        let w = rollout_v15(det_state.sim_clone(), &actions[ai], me, r_seed);
                        if d < half {
                            scores_h1[ci] += w;
                        } else {
                            scores_h2[ci] += w;
                        }
                    }
                }

                let h1_n = half as f64;
                let h2_n = (n_dets - half).max(1) as f64;
                let total_n = n_dets as f64;

                let mut best_all_ci = 0usize;
                let mut best_all_wr = -1.0f64;
                let mut best_h1_ci = 0usize;
                let mut best_h1_wr = -1.0f64;

                for ci in 0..cand_indices.len() {
                    let wr_all = (scores_h1[ci] + scores_h2[ci]) / total_n;
                    let wr_h1 = scores_h1[ci] / h1_n;
                    if wr_all > best_all_wr + 1e-9 {
                        best_all_wr = wr_all;
                        best_all_ci = ci;
                    }
                    if wr_h1 > best_h1_wr + 1e-9 {
                        best_h1_wr = wr_h1;
                        best_h1_ci = ci;
                    }
                }

                // bot_idx is always cand_indices[0]
                let bot_wr_all = (scores_h1[0] + scores_h2[0]) / total_n;
                let raw_fair_regret = (best_all_wr - bot_wr_all).max(0.0);

                // Unbiased split-half regret: pick best_h1_ci on half 1, measure delta on half 2
                let unbiased_fair_regret = (scores_h2[best_h1_ci] - scores_h2[0]) / h2_n;
                let both_halves_agree =
                    best_h1_ci != 0 && scores_h1[best_h1_ci] > scores_h1[0] && scores_h2[best_h1_ci] > scores_h2[0];

                // Exact-deck / hindsight oracle (1 rollout on true unshuffled state)
                let h_seed = game_seed.wrapping_add(steps.wrapping_mul(31_337));
                let bot_exact = rollout_v15(gs.sim_clone(), &actions[cand_indices[0]], me, h_seed);
                let mut best_exact = bot_exact;
                for &ai in &cand_indices[1..] {
                    let w = rollout_v15(gs.sim_clone(), &actions[ai], me, h_seed);
                    if w > best_exact {
                        best_exact = w;
                    }
                }
                let hindsight_regret = (best_exact - bot_exact).max(0.0);

                let my_p = gs.seat_player(me);
                let opp_p = gs.seat_player(1 - me);
                out.push(DecisionRegret {
                    deck: deck_name.to_string(),
                    game_idx,
                    turn: gs.turn_number,
                    bucket: b,
                    me,
                    my_succ: my_p.success_live_card_zone.cards.len(),
                    opp_succ: opp_p.success_live_card_zone.cards.len(),
                    active_energy: usize::from(my_p.energy_zone.active_count()),
                    n_eval: cand_indices.len(),
                    bot_desc: short_action_desc(&gs, &actions[cand_indices[0]]),
                    best_desc: short_action_desc(&gs, &actions[cand_indices[best_all_ci]]),
                    bot_fair_wr: bot_wr_all,
                    best_fair_wr: best_all_wr,
                    raw_fair_regret,
                    unbiased_fair_regret,
                    both_halves_agree,
                    hindsight_regret,
                    disagreed: best_all_ci != 0 && raw_fair_regret > 1e-6,
                });
            }
        }

        let _ = game_setup::execute_action(&mut gs, &bot_act);
        game_setup::settle_single_player_state(&mut gs);
    }

    out
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut games_per_deck: u32 = 8;
    let mut n_dets: usize = 8;
    let mut max_cands: usize = 6;
    let mut seed: u32 = 101;
    let mut jobs: usize = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let mut decks: Vec<String> = Vec::new();

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--games" => {
                i += 1;
                games_per_deck = args[i].parse().expect("--games");
            }
            "--dets" => {
                i += 1;
                n_dets = args[i].parse().expect("--dets");
            }
            "--max-cands" => {
                i += 1;
                max_cands = args[i].parse().expect("--max-cands");
            }
            "--seed" => {
                i += 1;
                seed = args[i].parse().expect("--seed");
            }
            "--jobs" => {
                i += 1;
                jobs = args[i].parse().expect("--jobs");
            }
            s => decks.push(s.to_string()),
        }
        i += 1;
    }
    if decks.is_empty() {
        decks = vec![
            "aqours_cup".to_string(),
            "nijigaku_cup".to_string(),
            "5CP3Z idou".to_string(),
        ];
    }

    let t0 = Instant::now();
    let db = fresh_database();
    let mut deck_lists: Vec<(String, Vec<String>)> = Vec::new();
    for d in &decks {
        deck_lists.push((d.clone(), load_deck(d)));
    }

    let mut tasks: Vec<(usize, u32)> = Vec::new();
    for (di, _) in deck_lists.iter().enumerate() {
        for g in 0..games_per_deck {
            tasks.push((di, g));
        }
    }

    eprintln!(
        "REGRET MINER: decks={:?} games/deck={} dets={} (split {}/{}) max_cands={} jobs={}",
        decks,
        games_per_deck,
        n_dets,
        n_dets / 2,
        n_dets - n_dets / 2,
        max_cands,
        jobs
    );

    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let results: Vec<Vec<DecisionRegret>> = std::thread::scope(|s| {
        let mut handles = Vec::new();
        for _ in 0..jobs.min(tasks.len().max(1)) {
            handles.push(s.spawn(|| {
                let mut local = Vec::new();
                loop {
                    let idx = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if idx >= tasks.len() {
                        break;
                    }
                    let (di, g) = tasks[idx];
                    let (ref dname, ref dcards) = deck_lists[di];
                    let recs = mine_one_game(
                        &db,
                        dname,
                        dcards,
                        g,
                        seed.wrapping_add((di as u32) * 997),
                        n_dets,
                        max_cands,
                    );
                    eprintln!("  done {} g{} ({} decisions)", dname, g, recs.len());
                    local.extend(recs);
                }
                local
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let all: Vec<DecisionRegret> = results.into_iter().flatten().collect();
    let elapsed = t0.elapsed().as_secs_f64();

    println!(
        "\n=== REGRET MINER SUMMARY ({} games, {} decisions, {:.1}s) ===",
        tasks.len(),
        all.len(),
        elapsed
    );
    println!(
        "{:<12} {:>6} {:>6} {:>8} {:>9} {:>11} {:>11} {:>10}",
        "Phase", "Decs", "Cands", "Disag%", "RawReg%", "UnbiasReg%", "UnbiasMass", "HindReg%"
    );
    println!("{}", "-".repeat(82));

    let mut total_unbias_mass = 0.0f64;
    for b in Bucket::ALL {
        let sub: Vec<&DecisionRegret> = all.iter().filter(|r| r.bucket == b).collect();
        if sub.is_empty() {
            println!("{:<12} {:>6}", b.name(), 0);
            continue;
        }
        let n = sub.len() as f64;
        let avg_cands = sub.iter().map(|r| r.n_eval as f64).sum::<f64>() / n;
        let disag = 100.0 * sub.iter().filter(|r| r.disagreed).count() as f64 / n;
        let raw_reg = 100.0 * sub.iter().map(|r| r.raw_fair_regret).sum::<f64>() / n;
        let unbias_reg = 100.0 * sub.iter().map(|r| r.unbiased_fair_regret).sum::<f64>() / n;
        let unbias_mass = sub.iter().map(|r| r.unbiased_fair_regret).sum::<f64>();
        let hind_reg = 100.0 * sub.iter().map(|r| r.hindsight_regret).sum::<f64>() / n;
        total_unbias_mass += unbias_mass;
        println!(
            "{:<12} {:>6} {:>6.1} {:>7.1}% {:>8.2}% {:>+10.2}% {:>+11.2} {:>9.2}%",
            b.name(),
            sub.len(),
            avg_cands,
            disag,
            raw_reg,
            unbias_reg,
            unbias_mass,
            hind_reg
        );
    }
    println!(
        "Total unbiased fair regret mass across all phases: {:+.2} expected wins over {} games ({:+.2} pp/game-seat)",
        total_unbias_mass,
        tasks.len(),
        100.0 * total_unbias_mass / (2.0 * tasks.len() as f64)
    );

    println!("\n=== PER-DECK UNBIASED REGRET MASS BY PHASE ===");
    println!(
        "{:<16} {:>9} {:>9} {:>10} {:>9} {:>10} {:>9}",
        "Deck", "Mulligan", "Main", "MainChoice", "LiveSet", "PerfChoice", "Total"
    );
    for d in &decks {
        let mut by_b: HashMap<Bucket, f64> = HashMap::new();
        let mut tot = 0.0;
        for r in all.iter().filter(|r| &r.deck == d) {
            *by_b.entry(r.bucket).or_insert(0.0) += r.unbiased_fair_regret;
            tot += r.unbiased_fair_regret;
        }
        println!(
            "{:<16} {:>+9.2} {:>+9.2} {:>+10.2} {:>+9.2} {:>+10.2} {:>+9.2}",
            d,
            by_b.get(&Bucket::Mulligan).copied().unwrap_or(0.0),
            by_b.get(&Bucket::Main).copied().unwrap_or(0.0),
            by_b.get(&Bucket::MainChoice).copied().unwrap_or(0.0),
            by_b.get(&Bucket::LiveSet).copied().unwrap_or(0.0),
            by_b.get(&Bucket::PerfChoice).copied().unwrap_or(0.0),
            tot
        );
    }

    // Top 15 concrete high-regret decisions where BOTH halves agree
    let mut confirmed: Vec<&DecisionRegret> =
        all.iter().filter(|r| r.both_halves_agree).collect();
    confirmed.sort_by(|a, b| {
        b.raw_fair_regret
            .total_cmp(&a.raw_fair_regret)
            .then_with(|| b.unbiased_fair_regret.total_cmp(&a.unbiased_fair_regret))
    });

    println!(
        "\n=== TOP 15 CONFIRMED HIGH-REGRET DECISIONS (both split-halves agree a* > a_bot) ==="
    );
    for (rank, r) in confirmed.iter().take(15).enumerate() {
        println!(
            "#{:<2} [{} g{} T{} {} P{} score={}-{} E={}] bot={:.0}% -> oracle={:.0}% (raw {:+.0}%, heldout {:+.0}%)\n    v15   : {}\n    oracle: {}",
            rank + 1,
            r.deck,
            r.game_idx,
            r.turn,
            r.bucket.name(),
            r.me + 1,
            r.my_succ,
            r.opp_succ,
            r.active_energy,
            100.0 * r.bot_fair_wr,
            100.0 * r.best_fair_wr,
            100.0 * r.raw_fair_regret,
            100.0 * r.unbiased_fair_regret,
            r.bot_desc,
            r.best_desc,
        );
    }
}
