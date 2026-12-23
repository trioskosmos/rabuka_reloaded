//! PL!SP-sd1-002-SD (登場): 「手札からコスト4以下の『Liella!』のメンバーカードを
//! 1枚ステージに登場させてもよい。この効果で既にメンバーがいるエリアにも登場
//! できる。ただし、このターンにステージに登場したメンバーがいるエリアには
//! 登場できない。」
//!
//! Pins the three placement rules: the occupied-area allowance and the
//! appeared-this-turn exclusion (asserted on the OFFERED positions - that is
//! where the engine applies it, see `placement.rs`'s `available_slots`).

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!SP-sd1-002-SD";
const CHEAP_LIELLA: &str = "PL!SP-PR-003-PR"; // 澁谷かのん, Liella!, cost 2 (<= 4)
const FILLER: &str = "PL!-sd1-010-SD";

/// Raw SelectPosition index (the engine answers raw slot indices, not an
/// index into the offered list): left = 0, center = 1, right = 2.
fn raw_index(name: &str) -> usize {
    match name {
        "left_side" => 0,
        "center" => 1,
        _ => 2,
    }
}

/// Stage ME at center and an occupant at left (a real debut this turn when
/// `debuted_this_turn`). Fire ME's debut and accept the deploy.
/// Returns (game, offered position names).
fn run(debuted_this_turn: bool) -> (TestGame, Vec<String>) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    let occupant = game.new_id(FILLER);
    if debuted_this_turn {
        // A REAL debut this turn: play_to_stage is what the exclusion tracks.
        game.give_energy(30);
        game.state.player1.hand.cards.push(occupant);
        game.play_to_stage(occupant, MemberArea::LeftSide);
    } else {
        game.add_to_stage(MemberArea::LeftSide, occupant);
    }
    game.state.player1.hand.cards.push(game.new_id(CHEAP_LIELLA));
    assert_eq!(
        game.state.player1.stage.stage[0], occupant,
        "precondition: the occupant sits at left"
    );
    if debuted_this_turn {
        assert!(
            game.state.player1.deployed_this_turn.contains(&occupant),
            "precondition: the occupant is tracked as deployed this turn"
        );
    }

    let mut offered: Vec<String> = Vec::new();
    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "runaway: {}", game.pending_choice_summary());
        match game.get_pending_choice() {
            rabuka_engine::ability::types::Choice::SelectTarget { target, .. }
                if target == "conditional_optional" =>
            {
                game.select_choice_option(1); // accept the optional deploy
            }
            rabuka_engine::ability::types::Choice::SelectPosition { position, .. } => {
                offered = position.split(',').map(|s| s.to_string()).collect();
                game.select_choice_option(raw_index(&offered[0]));
            }
            rabuka_engine::ability::types::Choice::SelectCard { .. } => {
                game.select_indices(&[0]); // the only cheap Liella member in hand
            }
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    (game, offered)
}

#[test]
fn a_cheap_liella_member_may_deploy_into_an_occupied_area() {
    let (game, offered) = run(false);
    assert!(
        offered.iter().any(|p| p == "left_side"),
        "an occupied area is legal for this effect, offered={offered:?}"
    );
    assert!(
        game.state
            .player1
            .stage
            .stage
            .iter()
            .any(|&c| c != -1 && game.db.get_card(c).is_some_and(|x| x.card_no == CHEAP_LIELLA)),
        "the hand member was deployed"
    );
}

#[test]
fn an_area_whose_member_debuted_this_turn_is_not_offered() {
    let (_game, offered) = run(true);
    assert!(
        !offered.iter().any(|p| p == "left_side"),
        "an area holding a member that appeared this turn cannot be chosen, \
         offered={offered:?}"
    );
    assert!(
        !offered.is_empty(),
        "the other areas are still offered"
    );
}

