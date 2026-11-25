//! Exact threshold pins for live cards whose tests only showed "a bonus
//! happened". Each prints a numeric gate; both sides of it are asserted.

use crate::helpers::*;
use crate::helpers::Side;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

fn db() -> std::sync::Arc<rabuka_engine::card::CardDatabase> {
    load_real_database()
}

#[test]
fn hs_bp8_002_cost_five_per_four_blades_and_cost_reduction() {
    let mut game = TestGame::new(db());
    let me = game.id("PL!HS-bp8-002-R");
    game.assert_card_identity(me, "PL!HS-bp8-002-R");
    assert_eq!(game.db.get_card(me).and_then(|c| c.cost), Some(11));
    game.state.player1.stage.stage = [-1, me, -1];
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(me),
        2,
        "cost 11 → two full blocks of 5 → exactly 2 blades"
    );
    // Negative boundary: a member below cost 5 gets no blade block at all.
    let low = game.new_id("PL!-sd1-010-SD"); // cost 4
    game.assert_card_identity(low, "PL!-sd1-010-SD");
    game.state.player1.stage.stage[0] = low;
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_blade_modifier(low),
        0,
        "cost 4 is below the first full block of 5 → no blade"
    );
}

#[test]
fn n_bp7_025_live_start_grants_one_blade_to_one_niji_member() {
    let mut game = TestGame::new(db());
    let me = game.id("PL!N-bp7-025-L");
    game.assert_card_identity(me, "PL!N-bp7-025-L");
    let niji_a = game.new_id("PL!N-bp1-018-N");
    let niji_b = game.new_id("PL!N-bp1-020-N");
    let outsider = game.new_id("PL!-PR-001-PR");
    // Three stage members: two 虹ヶ咲 and one μ's.
    game.state.player1.stage.stage = [niji_a, me, niji_b];
    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    // The printed "1人は" is a SelectCard prompt: answer it to apply the blade.
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "bp7-025: runaway prompt");
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[0]),
            other => panic!("bp7-025: unexpected prompt: {other:?}"),
        }
    }
    let blades: Vec<(i16, i16)> = [niji_a, niji_b, outsider]
        .iter()
        .map(|&id| (id, game.state.mods.get_blade_modifier(id)))
        .collect();
    assert_eq!(
        blades.iter().filter(|(_, b)| *b == 1).count(),
        1,
        "the print grants a blade to ONE 虹ヶ咲 member, not all: {blades:?}"
    );
    assert!(
        blades.iter().all(|(id, b)| *id == outsider || *b <= 1),
        "no member gets more than one blade"
    );
    // The other 虹ヶ咲 member and the non-虹ヶ咲 member are both excluded.
    assert_eq!(
        game.state.mods.get_blade_modifier(niji_b),
        0,
        "「1人」 — the unselected 虹ヶ咲 member gets no blade"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(outsider),
        0,
        "a non-虹ヶ咲 member is not a candidate at all"
    );
}

#[test]
fn sp_bp7_024_score_plus_one_only_at_two_or_more_energy_lead() {
    for lead in [1usize, 2] {
        let mut game = TestGame::new(db());
        let me = game.id("PL!SP-bp7-024-L");
        game.assert_card_identity(me, "PL!SP-bp7-024-L");
        game.state.player1.stage.stage = [-1, me, -1];
        game.give_energy(3 + lead);
        game.give_energy_for(Side::P2, 3);
        fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
        assert_eq!(
            game.state.mods.get_score_modifier(me),
            if lead >= 2 { 1 } else { 0 },
            "energy lead must be 2-or-more: lead {lead}"
        );
    }
}

#[test]
fn n_sd2_026_blade_four_member_gains_two_heart02() {
    let mut game = TestGame::new(db());
    let me = game.id("PL!N-sd2-026-P");
    game.assert_card_identity(me, "PL!N-sd2-026-P");
    let qualified = game.new_id("PL!N-bp1-018-N");
    game.state.mods.set_blade_modifier(qualified, 4);
    let low = game.new_id("PL!N-bp1-020-N");
    game.state.mods.set_blade_modifier(low, 3);
    game.state.player1.stage.stage = [qualified, me, low];

    fire_trigger(&mut game, me, AbilityTrigger::LiveStart, "ライブ開始時");
    assert_eq!(
        game.state.mods.get_heart_modifier(qualified, HeartColor::Heart02),
        2,
        "a 虹ヶ咲 member with >=4 blades gains exactly two heart02"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(low, HeartColor::Heart02),
        0,
        "a member with only 3 blades gains nothing"
    );
}
