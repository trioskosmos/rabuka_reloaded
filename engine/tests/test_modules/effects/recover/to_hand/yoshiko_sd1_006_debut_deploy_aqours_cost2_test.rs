//! 津島善子 `PL!S-sd1-006-SD` ab#0 (登場, idx 1010):
//! 「自分の控え室からコスト2以下の『Aqours』のメンバーカードを1枚、
//! メンバーのいないエリアに登場させる」
//!
//! Real debut (cycle 101): the waitroom Aqours member at cost ≤2
//! deploys to an empty area free; a cost-5 Aqours copy stays put.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const YOSHIKO: &str = "PL!S-sd1-006-SD"; // cost 5
const CHEAP_AQOURS: &str = "PL!S-bp2-016-N"; // 国木田花丸, Aqours, cost ≤2

fn setup(game: &mut TestGame, waitroom_no: &str) -> (i16, i16) {
    fill_decks_default(game);
    let yoshiko = game.id(YOSHIKO);
    game.assert_card_identity(yoshiko, YOSHIKO);
    game.add_to_hand(yoshiko);
    // Fodder for the optional discard cost (手札を1枚控え室に置いてもよい).
    game.add_to_hand(game.id("PL!-sd1-010-SD"));
    game.give_energy(20);
    let target = game.id(waitroom_no);
    game.add_to_discard(target);
    (yoshiko, target)
}

/// Debut Yoshiko, pay the optional discard, answer the deploy prompts.
fn debut_pay_and_deploy(game: &mut TestGame, yoshiko: i16) {
    game.play_to_stage(yoshiko, MemberArea::Center);
    game.drain_auto_ability_choices();
    let mut guard = 0;
    while game.has_pending_choice() && guard < 10 {
        guard += 1;
        match game.pending_choice_type().as_deref() {
            // Optional-cost pay gate is skip-first: index 1 pays.
            Some("SelectTarget") => game.select_option(1),
            Some("SelectPosition") => game.select_generated(0),
            Some("SelectCard") => game.select_indices(&[0]),
            Some("SelectAutoAbility") => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Yoshiko debut chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
}

#[test]
fn yoshiko_debut_deploys_cost_two_aqours_from_waitroom() {
    let mut game = TestGame::new(load_real_database());
    let (yoshiko, target) = setup(&mut game, CHEAP_AQOURS);
    let cost = game.db.get_card(target).and_then(|c| c.cost).unwrap_or(99);
    assert!(cost <= 2, "precondition: waitroom fixture costs ≤2 (got {cost})");
    game.assert_card_in_group(target, "Aqours", "fixture: waitroom card is Aqours");

    debut_pay_and_deploy(&mut game, yoshiko);

    assert!(
        game.state.player1.stage.stage.contains(&target),
        "cost≤2 Aqours member deployed from the waitroom to the stage"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&target),
        "deployed card left the waitroom"
    );
}

#[test]
fn yoshiko_debut_does_not_deploy_cost_five_aqours() {
    let mut game = TestGame::new(load_real_database());
    // A second Yoshiko copy (cost 5) in the waitroom is over the bound.
    let (yoshiko, target) = setup(&mut game, YOSHIKO);
    let cost = game.db.get_card(target).and_then(|c| c.cost).unwrap_or(0);
    assert_eq!(cost, 5, "precondition: waitroom fixture costs 5");

    debut_pay_and_deploy(&mut game, yoshiko);

    assert!(
        game.state.player1.waitroom.cards.contains(&target),
        "cost-5 Aqours member stays in the waitroom (bound is ≤2)"
    );
    assert!(
        !game.state.player1.stage.stage.contains(&target),
        "and never reaches the stage"
    );
}
