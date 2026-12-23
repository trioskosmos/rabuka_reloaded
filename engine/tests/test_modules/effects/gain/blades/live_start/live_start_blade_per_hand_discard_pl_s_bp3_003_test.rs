//! PL!S-bp3-003-P 松浦果南 ab#1 - ライブ開始時: discard up to 2 cards from hand;
//! for each card discarded this way, gain ブレード ブレード (2 blades).
//!
//! The sibling ability ab#0 (登場: discard a live → draw 3) is covered by
//! `debut_live_discard_draw_three_test.rs`; this file pins the any-number
//! discard + per-unit blade payout, including its "up to 2" cap.
use crate::helpers::*;
use rabuka_engine::core::game_modifiers::ModifierEntry;

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}

fn advance_to_live_start(game: &mut TestGame) {
    game.pass();
    game.pass();
}

/// Stage the member with `hand` discardable cards + a live, then set the live.
fn setup(hand: usize) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let stage = game.id("PL!S-bp3-003-P");
    game.assert_card_identity(stage, "PL!S-bp3-003-P");
    let live = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage[1] = stage;
    game.give_energy(15);
    for _ in 0..hand {
        game.state.player1.hand.cards.push(game.new_id("PL!-sd1-016-SD"));
    }
    game.state.player1.hand.cards.push(live);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    (game, stage)
}

fn blade_of(game: &TestGame, card: i16) -> i16 {
    game.state
        .mods
        .blade_modifiers
        .get(&card)
        .map_or(0, ModifierEntry::total)
}

/// Answer every prompt, discarding at most `picks` cards, and return how many
/// were actually discarded.
fn play(game: &mut TestGame, picks: usize) -> usize {
    let mut left = picks;
    let mut discarded = 0;
    let mut guard = 0;
    while game.has_pending_choice() && guard < 12 {
        guard += 1;
        match game.pending_choice_type().as_deref() {
            Some("SelectAutoAbility") => game.select_option(0),
            Some("SelectCard") if left > 0 => {
                game.select_indices(&[0]);
                left -= 1;
                discarded += 1;
            }
            _ => game.select_indices(&[]),
        }
    }
    discarded
}

#[test]
fn discarding_two_grants_four_blades() {
    let (mut game, stage) = setup(3);
    advance_to_live_start(&mut game);
    assert!(game.has_pending_choice(), "the optional discard must be offered");
    assert_eq!(play(&mut game, 2), 2, "two selects must discard two cards");
    assert_eq!(
        blade_of(&game, stage),
        4,
        "2 discarded cards x 2 blades each = 4"
    );
}

#[test]
fn discarding_one_grants_two_blades() {
    let (mut game, stage) = setup(3);
    advance_to_live_start(&mut game);
    assert_eq!(play(&mut game, 1), 1);
    assert_eq!(blade_of(&game, stage), 2, "1 discarded card x 2 blades");
}

#[test]
fn declining_grants_nothing() {
    let (mut game, stage) = setup(3);
    advance_to_live_start(&mut game);
    assert_eq!(play(&mut game, 0), 0);
    assert_eq!(blade_of(&game, stage), 0);
}

/// 「2枚まで」 is a cap: with three discardable cards in hand the third select
/// must not be offered, so the payout stops at 4.
#[test]
fn at_most_two_cards_can_be_discarded() {
    let (mut game, stage) = setup(3);
    advance_to_live_start(&mut game);
    let discarded = play(&mut game, 3);
    assert_eq!(discarded, 2, "the printed cap is 2 cards, discarded={discarded}");
    assert_eq!(blade_of(&game, stage), 4, "cap 2 x 2 blades");
}
