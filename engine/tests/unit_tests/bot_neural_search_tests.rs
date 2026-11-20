use std::sync::Arc;

use rabuka_engine::bin_common::{deal_default_game, execute_and_settle};
use rabuka_engine::bot::neural::PolicyNet;
use rabuka_engine::bot::neural_search::{choose_action, search_decision, NeuralSearchConfig};
use rabuka_engine::card::CardDatabase;
use rabuka_engine::card_loader::CardLoader;
use rabuka_engine::deck_parser::DeckParser;
use rabuka_engine::game_setup::{auto_advance_one, generate_possible_actions, ActionType};
use rabuka_engine::game_state::Phase;
use rabuka_engine::turn::TurnEngine;

fn test_deck_and_db() -> (Arc<CardDatabase>, rabuka_engine::deck_builder::Deck) {
    let cards = CardLoader::load_cards_from_file(std::path::Path::new("../cards/cards.json"))
        .expect("load cards.json");
    let mut db = Arc::new(CardDatabase::load_or_create(cards));
    let deck_path = std::path::Path::new("../web_ui/decks/5CP3Z idou.txt");
    let deck_list = DeckParser::parse_deck_file(deck_path).expect("parse deck");
    let nums = DeckParser::deck_list_to_card_numbers(&deck_list);
    let (deck, _) =
        rabuka_engine::game_setup::build_two_decks(&mut db, &nums, &nums).expect("build decks");
    (db, deck)
}

fn setup_main_phase_state() -> (
    rabuka_engine::game_state::GameState,
    Vec<rabuka_engine::game_setup::Action>,
    u8,
    PolicyNet,
) {
    let (db, deck) = test_deck_and_db();
    rabuka_engine::rng::seed(42);
    let mut gs = deal_default_game(&db, &deck, &deck);

    // Advance past RPS / FirstAttacker / Mulligan to reach Main phase.
    for _ in 0..80 {
        TurnEngine::check_victory_condition(&mut gs);
        if auto_advance_one(&mut gs) {
            continue;
        }
        let acts = generate_possible_actions(&gs);
        if acts.is_empty() {
            TurnEngine::advance_phase(&mut gs);
            continue;
        }
        if matches!(
            gs.current_phase,
            Phase::RockPaperScissors
                | Phase::ChooseFirstAttacker
                | Phase::MulliganFirstAttacker
                | Phase::MulliganSecondAttacker
        ) {
            let pick = acts
                .iter()
                .find(|a| {
                    matches!(
                        a.action_type,
                        ActionType::ConfirmMulligan
                            | ActionType::SkipMulligan
                            | ActionType::RockChoice
                            | ActionType::ChooseSecondAttacker
                    )
                })
                .unwrap_or(&acts[0]);
            let _ = execute_and_settle(&mut gs, pick);
            continue;
        }
        if gs.current_phase == Phase::Main && acts.len() > 1 {
            break;
        }
        let _ = execute_and_settle(&mut gs, &acts[0]);
    }

    let acts = generate_possible_actions(&gs);
    assert!(acts.len() > 1, "expected multi-action Main phase");
    let me = u8::from(!gs.can_player_act(0));

    let mut net = PolicyNet::new();
    net.init_random(0xC0FFEE);
    net.attach_card_db(&db);
    (gs, acts, me, net)
}

#[test]
fn neural_search_returns_legal_action_and_restores_rng() {
    let (gs, acts, me, net) = setup_main_phase_state();

    let cfg = NeuralSearchConfig {
        worlds: 2,
        sims: 4,
        max_depth: 6,
        ..NeuralSearchConfig::default()
    };
    let rng_before = rabuka_engine::rng::checkpoint();
    let chosen = choose_action(&net, &gs, &acts, me, &cfg);
    let rng_after = rabuka_engine::rng::checkpoint();
    assert_eq!(rng_before, rng_after, "search must restore engine RNG");

    let chosen_json = serde_json::to_string(&chosen).unwrap();
    assert!(
        acts.iter()
            .any(|a| serde_json::to_string(a).unwrap() == chosen_json),
        "chosen action must come from legal actions"
    );
}

#[test]
fn search_decision_returns_valid_improved_policy_and_value() {
    let (gs, acts, me, net) = setup_main_phase_state();
    let cfg = NeuralSearchConfig {
        worlds: 2,
        sims: 8,
        max_considered: 4,
        max_depth: 6,
        add_gumbel: true,
        ..NeuralSearchConfig::default()
    };
    let rng_before = rabuka_engine::rng::checkpoint();
    let res = search_decision(&net, &gs, &acts, me, &cfg, 0x1234_5678);
    let rng_after = rabuka_engine::rng::checkpoint();
    assert_eq!(rng_before, rng_after, "search_decision must restore engine RNG");
    assert!(res.chosen_idx < acts.len());
    assert_eq!(res.target_policy.len(), acts.len());
    assert!(res.target_policy.iter().all(|&p| p.is_finite() && p >= 0.0));
    let sum: f32 = res.target_policy.iter().sum();
    assert!((sum - 1.0).abs() < 1e-4, "target_policy sum={sum} != 1.0");
    assert!(res.root_value.is_finite() && (-1.0..=1.0).contains(&res.root_value));
    assert!(res.raw_value.is_finite() && (-1.0..=1.0).contains(&res.raw_value));
}
