//! 中須かすみ `PL!N-bp5-014-N` 起動 (idx 462):
//! 「E E 手札を1枚控え室に置く：自分の控え室から『虹ヶ咲』のライブカードを1枚手札に加える。」
//! (ターン1回)
//
//! Real Main-phase activations (`activate_ability`, scanner-credited for
//! 起動). Branches: pay path (2 energy + 1 discard → recover the Niji
//! live, exact energy delta), multi-live pick (chosen live recovered,
//! other stays), wrong-group pool (costs paid, nothing recovered),
//! empty-pool (costs paid, nothing recovered), turn-1 limit already
//! pinned by `turn_limited_activation_offered_once_test.rs`.

use crate::helpers::*;

const KASUMI: &str = "PL!N-bp5-014-N";
const NIJI_LIVE: &str = "PL!N-bp1-026-L"; // Poppin' Up!, 虹ヶ咲-unit live, score 2
const NON_NIJI_LIVE: &str = "PL!-sd1-019-SD"; // START:DASH!! (μ's era, not 虹ヶ咲)
const FILLER: &str = "PL!-sd1-010-SD";

fn setup(game: &mut TestGame) -> (i16, i16, i16) {
    fill_decks_default(game);
    let kasumi = game.id(KASUMI);
    game.assert_card_identity(kasumi, KASUMI);
    game.state.player1.stage.stage = [-1, kasumi, -1];
    game.give_energy(10);
    let f1 = game.new_id(FILLER);
    let f2 = game.new_id(FILLER);
    game.add_to_hand(f1);
    game.add_to_hand(f2);
    (kasumi, f1, f2)
}

/// Drive the mandatory discard cost with `fodder`, then drain strictly.
fn pay_discard(game: &mut TestGame, fodder: i16) {
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "mandatory discard cost must prompt"
    );
    let pos = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .position(|&c| c == fodder)
        .expect("fodder in hand");
    game.select_indices(&[pos]);
}

#[test]
fn kasumi_pay_two_energy_and_discard_recovers_niji_live() {
    let mut game = TestGame::new(load_real_database());
    let (kasumi, fodder, _f2) = setup(&mut game);
    let live = game.new_id(NIJI_LIVE);
    game.add_to_discard(live);
    let active_before = game.state.player1.energy_zone.active_count();

    game.activate_ability(kasumi);
    pay_discard(&mut game, fodder);
    game.drain_choices_strict(&["SelectCard"], &[0]);

    assert!(
        game.state.player1.hand.cards.contains(&live),
        "虹ヶ咲 live recovered to hand"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&fodder),
        "discard cost card reached the waitroom"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 2,
        "exactly 2 energy paid"
    );
    assert!(!game.has_pending_choice());
}

#[test]
fn kasumi_multi_live_pool_recovers_only_the_chosen_one() {
    let mut game = TestGame::new(load_real_database());
    let (kasumi, fodder, _f2) = setup(&mut game);
    let live_a = game.new_id(NIJI_LIVE);
    let live_b = game.new_id(NIJI_LIVE);
    game.add_to_discard(live_a);
    game.add_to_discard(live_b);

    game.activate_ability(kasumi);
    pay_discard(&mut game, fodder);
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));
    game.select_waitroom_card_filtered(live_a);
    game.drain_choices_strict(&[], &[]);

    assert!(game.state.player1.hand.cards.contains(&live_a), "chosen live recovered");
    assert!(
        game.state.player1.waitroom.cards.contains(&live_b),
        "the other eligible live stays in the waitroom"
    );
}

#[test]
fn kasumi_wrong_group_pool_recovers_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (kasumi, fodder, _f2) = setup(&mut game);
    let wrong = game.new_id(NON_NIJI_LIVE);
    game.add_to_discard(wrong);
    let active_before = game.state.player1.energy_zone.active_count();

    game.activate_ability(kasumi);
    pay_discard(&mut game, fodder);
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.waitroom.cards.contains(&wrong),
        "non-虹ヶ咲 live stays (group filter rejects)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&fodder),
        "mandatory costs were still paid"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 2,
        "2 energy paid even with no legal recovery target"
    );
}

#[test]
fn kasumi_empty_pool_recovers_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (kasumi, fodder, _f2) = setup(&mut game);
    let active_before = game.state.player1.energy_zone.active_count();

    game.activate_ability(kasumi);
    pay_discard(&mut game, fodder);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 2,
        "costs paid, nothing recovered from an empty waitroom"
    );
    assert!(!game.has_pending_choice());
}
