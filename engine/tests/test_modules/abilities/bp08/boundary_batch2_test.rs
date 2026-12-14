//! Exact positive/negative boundaries for BP08/SD2 abilities that had no
//! direct test. All card identities are verified against cards.json.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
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
fn bp8_007_debut_mill_four_grants_blade_only_with_a_muse_live() {
    for with_live in [false, true] {
        let mut game = TestGame::new(db());
        let me = game.new_id("PL!-bp8-007-R");
        game.assert_card_identity(me, "PL!-bp8-007-R");
        game.give_energy(5);
        stock(&mut game, 20);
        if with_live {
            game.state.player1.main_deck.cards.insert(0, game.new_id("PL!-sd1-020-SD"));
        }
        game.state.player1.hand.cards.push(me);

        game.play_to_stage(me, MemberArea::Center);
        game.state.process_pending_auto_abilities("p1");
        let mut guard = 0;
        while game.state.get_pending_choice().is_some() {
            guard += 1;
            assert!(guard < 8, "bp8-007: runaway prompt");
            game.select_indices(&[]);
        }
        if with_live {
            assert_eq!(
                game.state.mods.get_blade_modifier(me),
                1,
                "the blade requires a μ's live among the four milled cards"
            );
        } else {
            assert_eq!(
                game.state.mods.get_blade_modifier(me),
                0,
                "no μ's live among the milled cards → no blade at all"
            );
        }
        assert_eq!(game.state.player1.waitroom.cards.len(), 4, "exactly four milled");
    }
}

#[test]
fn n_bp8_014_bottomdeck_bladeless_member_grants_two_blades() {
    for pay in [false, true] {
        let mut game = TestGame::new(db());
        let me = game.id("PL!N-bp8-014-N");
        game.assert_card_identity(me, "PL!N-bp8-014-N");
        game.state.player1.stage.stage = [-1, me, -1];
        // PL!-PR-001-PR is a bladeless μ's member.
        let fodder = game.new_id("PL!-PR-001-PR");
        game.state.player1.waitroom.cards.push(fodder);
        let deck0 = game.state.player1.main_deck.cards.len();
        stock(&mut game, 10);

        fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
        let mut guard = 0;
        while let Some(_choice) = game.state.get_pending_choice().cloned() {
            guard += 1;
            assert!(guard < 8, "n-bp8-014: runaway prompt");
            let ty = game.pending_choice_type().unwrap_or_default();
            match ty.as_str() {
                "SelectTarget" => game.select_option(if pay { 1 } else { 0 }),
                "SelectCard" => {
                    if pay { game.select_indices(&[0]) } else { game.select_indices(&[]) }
                }
                other => panic!("n-bp8-014: unexpected prompt kind {other}"),
            }
        }
        assert_eq!(
            game.state.mods.get_blade_modifier(me),
            if pay { 2 } else { 0 },
            "two blades only when the printed optional move is taken"
        );
        assert_eq!(
            game.state.player1.main_deck.cards.len(),
            if pay { deck0 + 11 } else { deck0 + 10 },
            "the chosen card goes to the deck bottom"
        );
    }
}

#[test]
fn n_bp8_025_draws_one_per_niji_member_with_energy_under() {
    let mut game = TestGame::new(db());
    let me = game.id("PL!N-bp8-025-L");
    game.assert_card_identity(me, "PL!N-bp8-025-L");
    game.state.player1.stage.stage = [-1, me, -1];
    let with_under = game.new_id("PL!N-bp1-018-N");
    let without = game.new_id("PL!N-bp1-020-N");
    game.state.player1.stage.stage[0] = with_under;
    game.state.player1.stage.under_cards[0].push(game.new_id("LL-E-001-SD"));
    game.state.player2.stage.stage = [without, -1, -1];
    assert!(
        game.state.player2.stage.under_cards[0].is_empty(),
        "precondition: the opponent member must have NO energy under it"
    );
    assert!(
        game.state.player1.stage.under_cards[0].len() == 1,
        "precondition: only OUR member has energy under it"
    );
    stock(&mut game, 15);
    let deck0 = game.state.player1.main_deck.cards.len();

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck0 - 1,
        "exactly one card drawn — only OUR member with energy under counts"
    );
}

#[test]
fn n_sd2_005_choose_heart_color_gives_two_of_that_heart() {
    let mut game = TestGame::new(db());
    let me = game.id("PL!N-sd2-005-SD2");
    game.assert_card_identity(me, "PL!N-sd2-005-SD2");
    game.state.player1.stage.stage = [-1, me, -1];
    game.state.player1.hand.cards.push(game.new_id("PL!-sd1-010-SD"));
    game.state.player1.hand.cards.push(game.new_id("PL!-sd1-010-SD"));

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "sd2-005: runaway prompt");
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[0, 1]),
            rabuka_engine::ability::types::Choice::SelectHeartColor { .. } => game.select_option(2),
            other => panic!("sd2-005: unexpected prompt: {other:?}"),
        }
    }
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart03),
        2,
        "the chosen colour gives exactly two hearts"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(me, HeartColor::Heart04),
        0,
        "the other colours gain nothing"
    );
}
