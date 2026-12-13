//! Placement destination validation (place_card_in_zone_checked):
//! unknown destinations refuse visibly instead of silently landing in
//! hand; same-area deploy onto a full stage follows the waitroom
//! convention; empty destination keeps the waitroom convention.
use crate::helpers::*;
use rabuka_engine::ability::util::place_card_in_zone_checked;

#[test]
fn unknown_destination_refuses_placement_to_waitroom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let card = game.id("PL!-sd1-010-SD");

    let placed = place_card_in_zone_checked(
        &mut game.state,
        "self",
        card,
        "bogus_zone_xyz",
        None,
        false,
        1,
    );
    assert!(
        !placed,
        "unknown destination must refuse, not report success"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&card),
        "card is conserved in the waitroom"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&card),
        "card must not silently land in hand (free draw)"
    );
}

#[test]
fn empty_destination_keeps_waitroom_convention() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let card = game.id("PL!-sd1-010-SD");

    let placed = place_card_in_zone_checked(&mut game.state, "self", card, "", None, false, 1);
    assert!(placed, "empty destination keeps the waitroom convention");
    assert!(
        game.state.player1.waitroom.cards.contains(&card),
        "card lands in the waitroom"
    );
}

#[test]
fn same_area_full_stage_goes_to_waitroom_not_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let f1 = game.id("PL!-sd1-010-SD");
    let f2 = game.new_id("PL!-sd1-010-SD");
    let f3 = game.new_id("PL!-sd1-010-SD");
    let card = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [f1, f2, f3];

    // Vacated slot supplied but occupied, and no empty slot anywhere.
    let placed = place_card_in_zone_checked(
        &mut game.state,
        "self",
        card,
        "same_area",
        Some(1),
        false,
        1,
    );
    assert!(placed);
    assert!(
        game.state.player1.waitroom.cards.contains(&card),
        "full stage: card goes to waitroom (Stage-arm convention)"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&card),
        "full stage: card must not fall back to hand"
    );
}
