//! 桜坂しずく `PL!N-bp5-003-R` 起動 (idx 220):
//! 「手札を1枚控え室に置く：自分の控え室にあるライブカードを1枚選び、そのカードの
//! スコアに等しい数のエネルギーを支払ってもよい。そうした場合、そのライブカードを手札に加える。」
//!
//! Real Main-phase activations (`activate_ability`). Branches: pay path
//! (discard 1 + pay score-equal energy + recover), decline payment (live
//! stays), multi-live pick (chosen live's score priced), turn-1 limit.

use crate::helpers::*;

const SHIZUKU: &str = "PL!N-bp5-003-R"; // cost 11
const LIVE_SCORE2: &str = "PL!HS-bp1-023-L"; // ド！ド！ド！ score 2
const LIVE_SCORE1: &str = "PL!-sd1-019-SD"; // START:DASH!! score 1
const FODDER: &str = "PL!-sd1-010-SD";

fn setup(game: &mut TestGame) -> (i16, i16, i16) {
    fill_decks_default(game);
    let shizuku = game.id(SHIZUKU);
    game.assert_card_identity(shizuku, SHIZUKU);
    game.state.player1.stage.stage = [shizuku, -1, -1];
    game.give_energy(20);
    let fodder = game.new_id(FODDER);
    let fodder2 = game.new_id(FODDER);
    game.add_to_hand(fodder);
    game.add_to_hand(fodder2);
    (shizuku, fodder, fodder2)
}

fn pay_one_fodder(game: &mut TestGame, fodder: i16) {
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));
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

/// Answer the waitroom live pick, then the optional payment gate.
/// `pay=true` selects the generated Pay action (index 0); decline selects
/// the generated Skip action (index 1) — `select_option(n)` numeric
/// mapping for this target is skip-first, which silently declines.
fn pick_live_and_pay(game: &mut TestGame, live: i16, pay: bool) {
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"), "live pick prompt");
    game.select_waitroom_card_filtered(live);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "optional payment gate must follow the pick"
    );
    game.select_generated(if pay { 0 } else { 1 });
}

#[test]
fn shizuku_pay_score_energy_recovers_chosen_live() {
    let mut game = TestGame::new(load_real_database());
    let (shizuku, fodder, _f2) = setup(&mut game);
    let live = game.new_id(LIVE_SCORE2);
    game.add_to_discard(live);
    let active_before = game.state.player1.energy_zone.active_count();

    game.activate_ability(shizuku);
    pay_one_fodder(&mut game, fodder);
    pick_live_and_pay(&mut game, live, true);
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&live),
        "chosen live recovered after paying its score in energy"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&fodder),
        "the discarded cost card is in the waitroom"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 2,
        "paid exactly the live's score (2) in energy"
    );
}

#[test]
fn shizuku_declining_payment_leaves_live_in_waitroom() {
    let mut game = TestGame::new(load_real_database());
    let (shizuku, fodder, _f2) = setup(&mut game);
    let live = game.new_id(LIVE_SCORE2);
    game.add_to_discard(live);
    let active_before = game.state.player1.energy_zone.active_count();

    game.activate_ability(shizuku);
    pay_one_fodder(&mut game, fodder);
    pick_live_and_pay(&mut game, live, false);
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.waitroom.cards.contains(&live),
        "declined payment: live stays in the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&fodder),
        "the mandatory discard cost was still paid"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before,
        "no energy spent on decline"
    );
}

#[test]
fn shizuku_turn_limit_blocks_second_activation_same_turn() {
    let mut game = TestGame::new(load_real_database());
    let (shizuku, fodder, fodder2) = setup(&mut game);
    let live = game.new_id(LIVE_SCORE1);
    game.add_to_discard(live);

    game.activate_ability(shizuku);
    pay_one_fodder(&mut game, fodder);
    pick_live_and_pay(&mut game, live, true);
    game.drain_choices_strict(&[], &[]);
    assert!(game.state.player1.hand.cards.contains(&live), "first activation recovered");

    let live2 = game.new_id(LIVE_SCORE2);
    game.add_to_discard(live2);
    let hand_before = game.state.player1.hand.cards.clone();

    // ターン1回: second activation in the same Main must not fire.
    let activated = game.try_activate_ability(shizuku);
    assert!(activated.is_err(), "second activation same turn refused: {activated:?}");
    assert_eq!(game.state.player1.hand.cards, hand_before, "hand unchanged");
    assert!(game.state.player1.waitroom.cards.contains(&live2), "second live unrecovered");
    let _ = fodder2;
}

/// Multi-live pick priced by the CHOSEN live (idx 220,
/// Anniversary2026 QA): with a score-2 live and a score-1 live both
/// waiting (plus a member decoy), picking the score-1 live charges
/// exactly 1 energy — and a waitroom MEMBER is never offered.
#[test]
fn shizuku_multi_live_pick_prices_the_chosen_live() {
    let mut game = TestGame::new(load_real_database());
    let (shizuku, fodder, _f2) = setup(&mut game);
    let live2 = game.new_id(LIVE_SCORE2); // score 2
    let live1 = game.new_id(LIVE_SCORE1); // score 1
    let member = game.new_id(FODDER); // member decoy in the waitroom
    game.add_to_discard(live2);
    game.add_to_discard(live1);
    game.add_to_discard(member);
    let active_before = game.state.player1.energy_zone.active_count();

    game.activate_ability(shizuku);
    pay_one_fodder(&mut game, fodder);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "live pick prompt"
    );
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "exactly the two waitroom LIVEs are offered (member excluded by card_type)"
    );
    pick_live_and_pay(&mut game, live1, true);
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&live1),
        "the chosen score-1 live was recovered"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&live2)
            && game.state.player1.waitroom.cards.contains(&member),
        "the score-2 live and the member stay in the waitroom"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 1,
        "paid exactly the CHOSEN live's score (1), not the other live's (2)"
    );
}
