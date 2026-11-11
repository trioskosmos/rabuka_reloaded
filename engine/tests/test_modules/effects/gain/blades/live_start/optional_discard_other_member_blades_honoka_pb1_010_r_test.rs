use crate::helpers::*;

#[test]
fn honoka_pb1_010_r_paid_discard_grants_other_members_one_blade_each() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let honoka = game.id("PL!-pb1-010-R");
    game.state.player1.live_card_zone.cards.push(honoka);

    let mate_a = game.id("PL!S-sd1-001-SD");
    let mate_b = game.id("PL!-sd1-007-SD");
    game.state.player1.stage.stage[0] = mate_a;
    game.state.player1.stage.stage[1] = mate_b;

    let hand_fodder = game.new_id("PL!-sd1-010-SD");
    game.add_to_hand(hand_fodder);

    fire_live_start(&mut game, honoka);
    assert!(game.has_pending_choice());
    game.select_indices(&[0]);

    assert_eq!(game.state.mods.get_blade_modifier(mate_a), 1);
    assert_eq!(game.state.mods.get_blade_modifier(mate_b), 1);
    assert_eq!(
        game.state.mods.get_blade_modifier(honoka),
        0,
        "ほかのメンバー excludes Honoka herself"
    );
}

#[test]
fn honoka_pb1_010_r_empty_hand_skips_discard_and_other_member_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let honoka = game.id("PL!-pb1-010-R");
    game.state.player1.live_card_zone.cards.push(honoka);
    let mate_a = game.id("PL!S-sd1-001-SD");
    game.state.player1.stage.stage[0] = mate_a;

    fire_live_start(&mut game, honoka);
    assert!(
        !game.has_pending_choice(),
        "unpayable optional cost (empty hand) must auto-skip without prompting"
    );

    assert_eq!(game.state.mods.get_blade_modifier(mate_a), 0);
}

#[test]
fn honoka_pb1_010_r_paid_discard_without_other_members_grants_no_blades() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    let honoka = game.id("PL!-pb1-010-R");
    game.state.player1.live_card_zone.cards.push(honoka);

    let hand_fodder = game.new_id("PL!-sd1-010-SD");
    game.add_to_hand(hand_fodder);

    fire_live_start(&mut game, honoka);
    game.select_indices(&[0]);

    assert_eq!(
        game.state.mods.get_blade_modifier(honoka),
        0,
        "no other members -> no blades, and Honoka never boosts herself"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&hand_fodder),
        "cost fodder was discarded"
    );
}
