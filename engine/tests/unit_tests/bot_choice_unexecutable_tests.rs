//! The bot must not score a candidate that the engine refuses to execute.
//!
//! `choice_eval` used to discard `execute_and_settle`'s `Result` and score the
//! untouched simulation as if the option had worked. A cost-choice prompt such
//! as 「E E 支払う OR 手札を2枚控え室に置く」 offers both rows even when the
//! player has zero active energy; the bot picked the unpayable one and the
//! arena recorded an execution failure (audit_b12, `1K9K0Q` g1 d71).

use rabuka_engine::bot::solver::choice_eval::ranked_main_choice_candidates;
use rabuka_engine::bot::solver::main_dag::top_root_candidates;
use rabuka_engine::game_setup::{Action, ActionParameters, ActionType};
use rabuka_engine::game_state::Phase;

use crate::helpers::{load_real_database, TestGame};

fn action(action_type: ActionType, card_id: Option<i16>) -> Action {
    Action {
        description: String::new(),
        description_ja: None,
        action_type,
        parameters: Some(ActionParameters {
            card_id,
            card_index: None,
            card_indices: None,
            stage_area: None,
            stage_area_index: Some(0),
            use_baton_touch: None,
            card_name: None,
            card_no: None,
            ability_index: None,
            source_ability: None,
            base_cost: None,
            final_cost: None,
            available_areas: None,
            double_baton_pairs: None,
            disabled: None,
        }),
        selected: None,
    }
}

#[test]
fn an_unexecutable_candidate_is_not_ranked() {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }

    // Pass always executes; a play whose card is not in hand always fails.
    let actions = vec![
        action(ActionType::Pass, None),
        action(ActionType::PlayMemberToStage, Some(32000)),
    ];
    let ranked = ranked_main_choice_candidates(&game.state, &actions, 0);

    assert!(
        ranked.iter().any(|(idx, _)| *idx == 0),
        "the executable candidate must remain rankable: {ranked:?}"
    );
    assert!(
        !ranked.iter().any(|(idx, _)| *idx == 1),
        "a candidate the engine refuses must not be scored: {ranked:?}"
    );
}

/// The Main-phase DAG used the same discard-the-`Result` mistake at every
/// speculative root/follow-up execution. That let a 渡辺曜 起動 with only one
/// Aqours member on stage survive as a root, then fail in the arena
/// (audit_1SMJT2 g3 d42). `top_root_candidates` is the shared top-k used by
/// lookahead and PIMC reranking; an engine-refused action must never appear.
#[test]
fn an_unexecutable_main_root_is_not_a_top_candidate() {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.current_phase = Phase::Main;

    let actions = vec![
        action(ActionType::Pass, None),
        action(ActionType::PlayMemberToStage, Some(32000)),
    ];
    let ranked = top_root_candidates(&game.state, &actions, 0, 2);

    assert!(
        ranked.iter().any(|(idx, _)| *idx == 0),
        "the executable Pass root must remain: {ranked:?}"
    );
    assert!(
        !ranked.iter().any(|(idx, _)| *idx == 1),
        "a Main root the engine refuses must not be ranked: {ranked:?}"
    );
}
