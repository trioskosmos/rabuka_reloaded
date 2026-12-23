use rabuka_engine::card::CardDatabase;
use rabuka_engine::card_loader;
use rabuka_engine::deck_parser;
use rabuka_engine::game_setup;
use rabuka_engine::game_state::{GameResult, GameState};
use rabuka_engine::turn::TurnEngine;
use std::sync::Arc;

fn run_game_to_completion(
    gs: &mut GameState,
    _trace: bool,
    rng: &mut u64,
) -> u64 {
    let mut actions = 0u64;
    let mut last_turn = 0u8;
    let mut stuck = 0u32;
    let mut iterations = 0u32;

    for _ in 0..2000 {
        iterations += 1;
        TurnEngine::check_victory_condition(gs);
        if gs.game_result != GameResult::Ongoing {
            break;
        }
        if gs.turn_number == last_turn {
            stuck += 1;
            if stuck > 300 {
                break;
            }
        } else {
            stuck = 0;
            last_turn = gs.turn_number;
        }

        // If there's a pending choice, let the bot resolve it before auto-advancing.
        // (Otherwise a LiveSuccess ability that creates a choice during
        // LiveVictoryDetermination leaves it orphaned forever.)
        if game_setup::auto_advance_one(gs) {
            continue;
        }

        let action_list = game_setup::generate_possible_actions(gs);
        if action_list.is_empty() {
            TurnEngine::advance_phase(gs);
            continue;
        }

        // Self-contained xorshift64* so the run is reproducible without pulling
        // rand's `std_rng` feature into the binary. The action list is short,
        // so the modulo bias is irrelevant to what this tool measures.
        *rng ^= *rng >> 12;
        *rng ^= *rng << 25;
        *rng ^= *rng >> 27;
        let idx = ((*rng).wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize;
        let action = &action_list[idx % action_list.len()];

        let _ = TurnEngine::execute_main_phase_action(
            gs,
            &action.action_type,
            action.parameters.as_ref().and_then(|p| p.card_id),
            action
                .parameters
                .as_ref()
                .and_then(|p| p.card_indices.clone()),
            action
                .parameters
                .as_ref()
                .and_then(|p| p.stage_area.as_deref().and_then(|s| s.parse().ok())),
            action.parameters.as_ref().and_then(|p| p.use_baton_touch),
        );
        actions += 1;
    }
    if gs.game_result != GameResult::Ongoing || stuck > 300 || iterations >= 2000 {
        let tag = if gs.game_result == GameResult::Draw {
            "loop"
        } else if stuck > 300 {
            "stuck"
        } else if iterations >= 2000 {
            "timeout"
        } else {
            "finished"
        };
        if tag != "finished" {
            eprintln!(
                "  [{}] turn={} phase={:?} p1_live={} p2_live={} p1_stage={:?} p2_stage={:?} p1_hand={} p2_hand={} iter={} act={}",
                tag,
                gs.turn_number,
                gs.current_phase,
                gs.player1.success_live_card_zone.cards.len(),
                gs.player2.success_live_card_zone.cards.len(),
                gs.player1.stage.stage,
                gs.player2.stage.stage,
                gs.player1.hand.cards.len(),
                gs.player2.hand.cards.len(),
                iterations,
                actions,
            );
        }
    }
    actions
}

fn main() {
    // Match sim_bench's headless defaults so the profile reflects the
    // throughput workload: no UI Action strings, no log materialization.
    // The bots (bot_arena) and training runs use the same configuration.
    // RABUKA_ACTION_DISPLAY=1 / RABUKA_LOGS=1 restore the UI path for
    // same-binary A/B.
    let display = std::env::var("RABUKA_ACTION_DISPLAY")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    let logs = std::env::var("RABUKA_LOGS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    rabuka_engine::core::runtime_flags::set_action_display(display);
    rabuka_engine::core::runtime_flags::set_logging_enabled(logs);

    let cards_path = std::path::Path::new("../cards/cards.json");
    let cards =
        card_loader::CardLoader::load_cards_from_file(cards_path).expect("Failed to load cards");
    let mut card_database = Arc::new(CardDatabase::load_or_create(cards));

    let deck_lists = deck_parser::DeckParser::parse_all_decks().expect("Failed to load decks");
    // PROFILE_DECK selects a deck by name (or index) so a slow deck can be
    // profiled instead of always the first one. Defaults to deck_lists[0].
    let deck = std::env::var("PROFILE_DECK")
        .ok()
        .and_then(|want| {
            deck_lists
                .iter()
                .position(|d| d.name == want)
                .or_else(|| want.parse::<usize>().ok().filter(|&i| i < deck_lists.len()))
        })
        .map(|i| &deck_lists[i])
        .unwrap_or(&deck_lists[0]);
    eprintln!("PROFILE deck={}", deck.name);
    let card_numbers = deck_parser::DeckParser::deck_list_to_card_numbers(deck);

    let (p1_template, p2_template) = game_setup::build_two_decks(&mut card_database, &card_numbers, &card_numbers)
        .expect("Failed to build decks");

    let mut total_actions = 0u64;
    let mut outcomes: std::collections::HashMap<String, u32> = std::collections::HashMap::default();
    let mut p1_first_count = 0u32;
    // Time-boxed profiling: PROFILE_GAMES overrides the fixed count.
    let num_games: u32 = std::env::var("PROFILE_GAMES")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(5000);
    // SEEDED. This used to call `rand::thread_rng()` unseeded, so every run
    // played a different set of games and its wall-clock numbers were not
    // comparable to the previous run's — which makes the tool useless for the
    // one thing it is for. Two runs that differ only in the code under test
    // now play identical games, so a before/after timing is a real
    // measurement. Override with PROFILE_SEED to sample a different batch.
    let mut rng: u64 = std::env::var("PROFILE_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0x5EED_0BA5_1EED_0BA5);
    if rng == 0 {
        rng = 0x9E37_79B9_7F4A_7C15;
    }
    for _ in 0..num_games {
        let mut gs = rabuka_engine::bin_common::deal_game(
            &card_database,
            &p1_template,
            &p2_template,
            "player1",
            "Player 1",
            "player2",
            "Player 2",
        );
        total_actions += run_game_to_completion(&mut gs, false, &mut rng);
        // Record who is first attacker at game end
        if gs.player1.is_first_attacker {
            p1_first_count += 1;
        }
        let p1_success = gs.player1.success_live_card_zone.cards.len();
        let p2_success = gs.player2.success_live_card_zone.cards.len();
        let label = if p1_success >= 3 && p2_success <= 2 {
            "P1 wins".to_string()
        } else if p2_success >= 3 && p1_success <= 2 {
            "P2 wins".to_string()
        } else if p1_success >= 3 && p2_success >= 3 || gs.game_result == GameResult::Draw {
            "Draw (permanent loop)".to_string()
        } else {
            "Draw (stuck)".to_string()
        };
        *outcomes.entry(label).or_insert(0) += 1;
    }

    eprintln!(
        "\nRan {} games, total actions: {}",
        num_games, total_actions
    );
    eprintln!(
        "P1 first attacker at end: {} / {} ({:.1}%)",
        p1_first_count,
        num_games,
        p1_first_count as f64 / num_games as f64 * 100.0
    );
    eprintln!("\n=== Game Outcomes ===");
    let mut sorted: Vec<_> = outcomes.into_iter().collect();
    sorted.sort_by_key(|a| std::cmp::Reverse(a.1));
    for (label, count) in &sorted {
        eprintln!(
            "  {:30} {:>5} ({:>4.1}%)",
            label,
            count,
            *count as f64 / num_games as f64 * 100.0
        );
    }
    if cfg!(feature = "profiling") {
        rabuka_engine::timer::print_results();
        rabuka_engine::timer::print_folded();
    }
}