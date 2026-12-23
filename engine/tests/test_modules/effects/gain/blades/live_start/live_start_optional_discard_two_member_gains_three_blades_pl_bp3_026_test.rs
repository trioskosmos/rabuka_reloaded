//! `PL!-bp3-026-L` Oh,Love&Peace! ab#0 (ライブ開始時):
//!
//!   手札を2枚控え室に置いてもよい：ライブ終了時まで、自分のステージにいる
//!   メンバー1人は、{{icon_blade.png|ブレード}}{{icon_blade.png|ブレード}}
//!   {{icon_blade.png|ブレード}}を得る。
//!
//! Pinned: the optional cost is exactly two hand cards; the payoff is exactly
//! three blades on exactly ONE chosen member (the other stays at zero).
//! Declining discards nothing and grants nothing.

use crate::helpers::*;
use rabuka_engine::card::HeartColor;

const LIVE: &str = "PL!-bp3-026-L";

fn setup() -> (TestGame, i16, i16, i16) {
    let mut game = TestGame::new(load_real_database());
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    fill_decks_default(&mut game);
    let m1 = game.new_id("PL!-sd1-010-SD");
    let m2 = game.new_id("PL!-sd1-011-SD");
    game.state.player1.stage.stage = [m1, -1, m2];
    game.state.player1.live_card_zone.cards.push(live);
    game.give_energy(5);
    let h1 = game.new_id("PL!-sd1-010-SD");
    let h2 = game.new_id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(h1);
    game.state.player1.hand.cards.push(h2);
    (game, live, m1, m2)
}

#[test]
fn lovepeace_live_start_optional_discard_two_grants_three_blades_to_one_member() {
    let (mut game, live, m1, m2) = setup();
    let hand_before = game.state.player1.hand.cards.len();

    fire_live_start(&mut game, live);

    // The pair is offered whole as the optional "may pay" step (skippable)...
    game.assert_select_card("hand", 2, true);
    game.select_indices(&[0]);
    // ...then the leftover card is a mandatory re-prompt (Rule 9.4.2.3).
    game.assert_select_card("hand", 1, false);
    game.select_indices(&[0]);

    // Exactly one member is chosen.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "「メンバー1人」 asks WHICH member: {}",
        game.pending_choice_summary()
    );
    game.select_indices(&[0]); // m1
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 2,
        "the printed cost is exactly two hand cards"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(m1),
        3,
        "the chosen member gains exactly three blades"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(m2),
        0,
        "「1人」 -- the other member gains nothing"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(m1, HeartColor::Heart00),
        0,
        "no stray heart modifier from a blade grant"
    );
}

#[test]
fn lovepeace_live_start_declining_the_cost_grants_nothing() {
    let (mut game, live, m1, m2) = setup();
    let hand_before = game.state.player1.hand.cards.len();

    fire_live_start(&mut game, live);
    game.assert_select_card("hand", 2, true);
    game.select_indices(&[]); // decline
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "declining discards nothing"
    );
    assert_eq!(game.state.mods.get_blade_modifier(m1), 0);
    assert_eq!(game.state.mods.get_blade_modifier(m2), 0);
}
