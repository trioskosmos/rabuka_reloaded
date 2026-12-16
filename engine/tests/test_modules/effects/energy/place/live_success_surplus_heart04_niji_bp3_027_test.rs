use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

/// PL!N-bp3-027-L (La Bella Patria), ability idx 909 — the last entry
/// on the trigger-gap worklist. Printed: ライブ成功時 this turn, if you
/// have surplus heart04 >= 1 AND a 虹ヶ咲 member on stage, place 1
/// energy from your energy deck in WAIT.
fn trigger_bella_live_success(game: &mut TestGame, live: i16) {
    let ability_id = {
        let card = game.db.get_card(live).unwrap();
        let ab = card
            .resolved_abilities()
            .find(|a| a.triggers.as_deref() == Some("ライブ成功時"))
            .unwrap_or_else(|| panic!("missing ライブ成功時 ability"));
        format!("{}_{}", card.card_no, ab.full_text)
    };
    let card_no = game.db.get_card(live).unwrap().card_no.to_string();
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        ability_id,
        AbilityTrigger::LiveSuccess,
        pid.clone(),
        Some(card_no),
        Some(live),
        None,
        None,
    );
    game.state.activating_card = Some(live);
    game.state.process_pending_auto_abilities(&pid);
}

#[test]
fn bella_live_success_surplus_heart04_with_niji_places_one_waited_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    // 虹ヶ咲 members, heart04=1 each: three staged = 3 heart04 against
    // La Bella Patria's need of 2 -> surplus heart04 = 1.
    let m1 = game.new_id("PL!N-PR-003-PR");
    let m2 = game.new_id("PL!N-PR-003-PR");
    let m3 = game.new_id("PL!N-PR-003-PR");
    game.state.player1.stage.stage = [m1, m2, m3];
    let live = game.id("PL!N-bp3-027-L");
    assert_eq!(
        game.db.get_card(live).unwrap().card_no.as_ref(),
        "PL!N-bp3-027-L",
        "staged card identity"
    );
    game.state.player1.live_card_zone.cards.push(live);
    let placed_energy = game.id("LL-E-001-SD");
    game.state.player1.energy_deck.cards.push(placed_energy);

    trigger_bella_live_success(&mut game, live);

    assert!(
        game.state.player1.energy_deck.cards.is_empty(),
        "the energy must leave the energy deck"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.as_slice(),
        &[placed_energy],
        "one energy placed in the energy zone"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "placed WAITED (printed ウェイト状態で置く)"
    );
}

#[test]
fn bella_live_success_without_surplus_heart04_places_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    // Two 虹ヶ咲 members: heart04 total 2 == La Bella Patria's need,
    // so surplus heart04 = 0 and the compound condition fails.
    let m1 = game.new_id("PL!N-PR-003-PR");
    let m2 = game.new_id("PL!N-PR-003-PR");
    game.state.player1.stage.stage = [m1, m2, -1];
    let live = game.id("PL!N-bp3-027-L");
    game.state.player1.live_card_zone.cards.push(live);
    let placed_energy = game.id("LL-E-001-SD");
    game.state.player1.energy_deck.cards.push(placed_energy);

    trigger_bella_live_success(&mut game, live);

    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        0,
        "no surplus heart04 -> no energy placed"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.as_slice(),
        &[placed_energy],
        "energy deck untouched when the condition fails"
    );
}
