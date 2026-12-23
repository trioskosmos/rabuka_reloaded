//! 村野さやか `PL!HS-bp5-002-R＋` ab#1 (起動, idx 66 — Anniversary2026 QA):
//! cost EE; 「自分の控え室からコスト2以下のメンバーカード1枚を、
//! メンバーのいないエリアに登場させる」 — debut one cost≤2 member
//! from the waitroom into an empty area.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_setup;
use rabuka_engine::zones::MemberArea;

const SAYAKA: &str = "PL!HS-bp5-002-R\u{ff0b}"; // cost 15
const COST2: &str = "PL!-sd1-002-SD"; // cost 2
const COST10: &str = "PL!-bp5-005-R"; // cost 10

fn cost_of(game: &TestGame, id: i16) -> Option<i16> {
    game.db.get_card(id).and_then(|c| c.cost.map(|v| v as i16))
}

fn sayaka_offer(game: &TestGame, sayaka: i16) -> Option<game_setup::Action> {
    game_setup::generate_possible_actions(&game.state)
        .into_iter()
        .find(|a| {
            a.action_type == game_setup::ActionType::UseAbility
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(sayaka)
        })
}

fn setup_sayaka(game: &mut TestGame) -> i16 {
    fill_decks_default(game);
    let sayaka = game.id(SAYAKA);
    game.assert_card_identity(sayaka, SAYAKA);
    game.add_to_stage(MemberArea::Center, sayaka);
    sayaka
}

#[test]
fn sayaka_debuts_cost_two_member_from_waitroom_into_empty_area() {
    let mut game = TestGame::new(load_real_database());
    let sayaka = setup_sayaka(&mut game);
    let cheap = game.id(COST2);
    let pricey = game.id(COST10);
    assert_eq!(cost_of(&game, cheap), Some(2), "fixture: cost-2 member");
    assert_eq!(cost_of(&game, pricey), Some(10), "fixture: cost-10 member");
    game.state.player1.waitroom.cards.push(cheap);
    game.state.player1.waitroom.cards.push(pricey);
    game.give_energy(4);
    let energy_before = game.state.player1.energy_zone.active_count();

    let offer = sayaka_offer(&game, sayaka).expect("EE available: activation offered");
    assert_eq!(
        offer.parameters.as_ref().and_then(|p| p.final_cost),
        Some(2),
        "the activation costs exactly EE"
    );

    game.activate_ability(sayaka);
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "activation chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, .. } if zone == "waitroom" || zone == "discard" => {
                assert_eq!(
                    game.pending_choice_count(),
                    1,
                    "only the cost<=2 waitroom member may be offered (cost-10 excluded)"
                );
                game.select_indices(&[0]);
            }
            Choice::SelectTarget { .. } | Choice::SelectPosition { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Sayaka activation: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.stage.stage.contains(&cheap),
        "the cost-2 member debuted onto the stage"
    );
    assert_ne!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        cheap,
        "debut went to an EMPTY area, not over Sayaka"
    );
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        sayaka,
        "Sayaka remains in center"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&cheap),
        "the debuted member left the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&pricey),
        "the cost-10 member was never eligible and stays in the waitroom"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy_before - 2,
        "exactly EE was charged"
    );
}

#[test]
fn sayaka_activation_not_offered_when_waitroom_has_no_cost_two_member() {
    let mut game = TestGame::new(load_real_database());
    let sayaka = setup_sayaka(&mut game);
    let pricey = game.id(COST10);
    assert_eq!(cost_of(&game, pricey), Some(10), "fixture: cost-10 member");
    game.state.player1.waitroom.cards.push(pricey);
    game.give_energy(4);

    // Generation parity (legal_action_parity precedent): a mandatory
    // effect component that cannot be satisfied withholds the offer
    // entirely — the activation must not be generated, charged, and
    // fizzled. (Before the generation gate this board offered the
    // activation at final_cost 2 and execution charged EE for nothing.)
    assert!(
        sayaka_offer(&game, sayaka).is_none(),
        "no cost<=2 member in the waitroom: the debut activation must not be offered"
    );
    assert!(game.state.player1.waitroom.cards.contains(&pricey));
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        4,
        "nothing was charged"
    );

    // Positive control: supplying the cost-2 member the effect needs must
    // re-open the offer, so the assertion above pins the missing member and
    // not a generation path that never offers this activation.
    let cheap = game.id(COST2);
    game.state.player1.waitroom.cards.push(cheap);
    assert!(
        sayaka_offer(&game, sayaka).is_some(),
        "control: a cost<=2 waitroom member re-opens the debut activation"
    );
}
