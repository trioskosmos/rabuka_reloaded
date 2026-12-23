use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

/// PL!N-bp8-001-P 上原歩夢 ab#0 (登場):
/// このメンバーと自分のステージにいるほかの『虹ヶ咲』のメンバー1人の下に、
/// 自分のエネルギー置き場にあるエネルギーをそれぞれ1枚まで置く。
///
/// Structural features: energy_zone → under_member with multiple_targets, so
/// one selected energy goes under each host, never two under one.
fn setup(partner: Option<&str>) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let ayumu = game.id("PL!N-bp8-001-P");
    game.assert_card_identity(ayumu, "PL!N-bp8-001-P");
    if let Some(no) = partner {
        let p = game.id(no);
        game.assert_card_in_group(p, "虹ヶ咲", "the second host must be a 虹ヶ咲 member");
        game.state.player1.stage.stage = [-1, -1, p];
    }
    game.give_energy(6);
    game.state.player1.hand.cards.push(ayumu);
    (game, ayumu)
}

#[test]
fn debut_places_one_energy_under_self_and_one_under_another_niji_member() {
    let (mut game, ayumu) = setup(Some("PL!N-bp4-010-P"));
    let zone_before = game.state.player1.energy_zone.cards.len();

    game.play_to_stage(ayumu, MemberArea::Center);

    game.assert_pending_choice_type("SelectCard", "energy cards to place under members");
    game.select_indices(&[0, 1]);

    let center = game.state.player1.stage.get_under_cards(MemberArea::Center);
    let right = game.state.player1.stage.get_under_cards(MemberArea::RightSide);
    assert_eq!(center.len(), 1, "exactly one energy under the debut member");
    assert_eq!(right.len(), 1, "exactly one energy under the other 虹ヶ咲 member");
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before - 2,
        "both selected energy cards left the energy zone"
    );
    assert!(
        !center.contains(&right[0]),
        "the two hosts received distinct cards"
    );
}

/// With no second 『虹ヶ咲』 member the surplus energy cannot stack under the
/// debut member: it returns to the energy deck instead (「それぞれ1枚まで」).
#[test]
fn without_a_second_niji_member_the_surplus_returns_to_the_energy_deck() {
    let (mut game, ayumu) = setup(None);
    let deck_before = game.state.player1.energy_deck.cards.len();

    game.play_to_stage(ayumu, MemberArea::Center);

    game.assert_pending_choice_type("SelectCard", "energy cards to place under members");
    game.select_indices(&[0, 1]);

    let center = game.state.player1.stage.get_under_cards(MemberArea::Center);
    assert_eq!(center.len(), 1, "at most one energy per host");
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        deck_before + 1,
        "the second selected energy goes back to the energy deck"
    );
}

/// Skipping the optional placement moves nothing.
#[test]
fn skipping_the_placement_moves_no_energy() {
    let (mut game, ayumu) = setup(Some("PL!N-bp4-010-P"));
    let zone_before = game.state.player1.energy_zone.cards.len();

    game.play_to_stage(ayumu, MemberArea::Center);

    game.assert_pending_choice_type("SelectCard", "energy cards to place under members");
    game.select_indices(&[]); // skip

    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before,
        "skipping leaves the energy zone untouched"
    );
    assert_eq!(
        game.state.player1.stage.get_under_cards(MemberArea::Center).len(),
        0,
        "nothing is placed under the debut member"
    );
}
