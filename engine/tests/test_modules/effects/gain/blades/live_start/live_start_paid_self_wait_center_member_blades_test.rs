use crate::helpers::*;

#[test]
fn pl_bp4_011_n_paid_self_wait_grants_two_blades_only_to_center_mus_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let me = game.id("PL!-bp4-011-N");
    game.state.player1.stage.stage[0] = me;
    let center = game.new_id("PL!-sd1-001-SD");
    game.state.player1.stage.stage[1] = center;
    let left_mu = game.new_id("PL!-sd1-007-SD");
    game.state.player1.stage.stage[2] = left_mu;
    fire_live_start(&mut game, me);
    assert!(
        game.has_pending_choice(),
        "pay-optional-cost prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "expected SelectTarget pay_optional_cost gate"
    );
    game.select_option(1);
    assert_eq!(
        game.state.mods.get_orientation_modifier(me),
        Some("wait"),
        "cost waits this member"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(center),
        2,
        "center-area μ's member gains +2 blades"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(left_mu),
        0,
        "non-center member gains nothing"
    );
}

/// Negative half: 「このメンバーをウェイトにしてもよい」 is optional, so declining
/// must leave both the member active and the centre μ's member without a blade.
#[test]
fn pl_bp4_017_n_declining_the_self_wait_grants_no_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let me = game.id("PL!-bp4-017-N");
    game.state.player1.stage.stage[0] = me;
    let center = game.new_id("PL!-sd1-001-SD");
    game.state.player1.stage.stage[1] = center;

    fire_live_start(&mut game, me);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "the pay/skip gate must be offered"
    );
    game.select_option(0); // Skip
    assert_eq!(
        game.state.mods.get_orientation_modifier(me),
        None,
        "no self-wait was paid"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(center),
        0,
        "declining the optional cost grants nothing"
    );
}

#[test]
fn pl_bp4_017_n_paid_self_wait_grants_one_blade_to_center_mus_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let me = game.id("PL!-bp4-017-N");
    game.state.player1.stage.stage[0] = me;
    let center = game.new_id("PL!-sd1-001-SD");
    game.state.player1.stage.stage[1] = center;
    fire_live_start(&mut game, me);
    assert!(
        game.has_pending_choice(),
        "pay-optional-cost prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "expected SelectTarget pay_optional_cost gate"
    );
    game.select_option(1);
    assert_eq!(
        game.state.mods.get_blade_modifier(center),
        1,
        "twin grants +1 blade to center-area μ's member"
    );
}
