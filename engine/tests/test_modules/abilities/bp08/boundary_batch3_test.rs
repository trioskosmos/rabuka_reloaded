//! Exact positive/negative boundaries for BP08 abilities with no direct test.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

fn db() -> std::sync::Arc<rabuka_engine::card::CardDatabase> {
    load_real_database()
}

fn stock(game: &mut TestGame, n: usize) {
    let f = game.id("PL!-sd1-010-SD");
    for _ in 0..n {
        game.state.player1.main_deck.cards.push(f);
    }
}

#[test]
fn hs_bp8_013_live_start_grants_three_blades_only_with_dollchestra_live() {
    for present in [false, true] {
        let mut game = TestGame::new(db());
        let me = game.id("PL!HS-bp8-013-N");
        game.assert_card_identity(me, "PL!HS-bp8-013-N");
        game.state.player1.stage.stage = [-1, me, -1];
        if present {
            // find a DOLLCHESTRA live card
            let dc_live = game.new_id("PL!HS-bp8-020-L");
            game.state.player1.live_card_zone.cards.push(dc_live);
        }
        fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
        let mut guard = 0;
        while let Some(choice) = game.state.get_pending_choice().cloned() {
            guard += 1;
            assert!(guard < 8, "hs-bp8-013: runaway prompt");
            match choice {
                rabuka_engine::ability::types::Choice::SelectTarget { .. } => game.select_option(0),
                rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[]),
                other => panic!("hs-bp8-013: unexpected prompt {other:?}"),
            }
        }
        assert_eq!(
            game.state.mods.get_blade_modifier(me),
            if present { 3 } else { 0 },
            "three blades only with a DOLLCHESTRA card in the live zone"
        );
    }
}

#[test]
fn hs_bp8_016_live_success_recovers_score_three_or_less_hasunosora_live() {
    for score in [2u8, 4] {
        let mut game = TestGame::new(db());
        let me = game.id("PL!HS-bp8-016-N");
        game.assert_card_identity(me, "PL!HS-bp8-016-N");
        game.state.player1.stage.stage = [-1, me, -1];
        // The optional cost discards up to two hand cards; provide two spares.
        game.state.player1.hand.cards.push(game.new_id("PL!-sd1-010-SD"));
        game.state.player1.hand.cards.push(game.new_id("PL!-sd1-010-SD"));
        // PL!HS-bp1-020-L scores 2; PL!-bp4-022-SECL scores 7 (above 3).
        let live = if score <= 3 {
            game.new_id("PL!HS-bp1-020-L")
        } else {
            game.new_id("PL!-bp4-022-SECL")
        };
        game.state.player1.waitroom.cards.push(live);

        fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
        let mut guard = 0;
        while let Some(choice) = game.state.get_pending_choice().cloned() {
            guard += 1;
            assert!(guard < 8, "hs-bp8-016: runaway prompt");
            game.select_indices(&[0, 1]);
        }
        assert_eq!(
            game.state.player1.hand.cards.contains(&live),
            score <= 3,
            "score≤3 蓮ノ空 live is recoverable, score>3 is not"
        );
    }
}

#[test]
fn pb8_008_live_success_takes_a_mus_card_from_yell_reveal() {
    let mut game = TestGame::new(db());
    let me = game.id("PL!-bp8-008-R");
    game.assert_card_identity(me, "PL!-bp8-008-R");
    game.state.player1.stage.stage = [-1, me, -1];
    game.state.player1.hand.cards.push(game.new_id("PL!-sd1-010-SD"));
    let mus = game.new_id("PL!-PR-001-PR");
    game.state.push_revealed_card(mus, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    let other = game.new_id("PL!N-PR-001-PR");
    game.state.push_revealed_card(other, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "pb8-008: runaway prompt");
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[0]),
            rabuka_engine::ability::types::Choice::SelectTarget { .. } => game.select_option(1),
            other => panic!("pb8-008: unexpected prompt {other:?}"),
        }
    }
    assert!(
        game.state.player1.hand.cards.contains(&mus) != game.state.player1.hand.cards.contains(&other),
        "exactly one card from the yell reveal reaches hand"
    );
}
