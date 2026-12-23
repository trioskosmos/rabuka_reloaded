//! PL!S-bp5-009-AR/P 黒澤ルビィ (登場): 「E支払ってもよい：自分の控え室から
//! 『Saint Snow』のカードを1枚手札に加える。そうした場合、ライブ終了時まで、
//! ブレード2つを得る。」
//!
//! The 「そうした場合」 gates the blades on the recovery: paying with NO Saint
//! Snow card in the waitroom must not grant them.

use crate::helpers::*;
use rabuka_engine::card::CardType;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const ME: &str = "PL!S-bp5-009-AR";
const FILLER: &str = "PL!-sd1-010-SD";

fn saint_snow_card(game: &mut TestGame) -> i16 {
    for (id, card) in game.db.iter_cards() {
        if card.card_type != CardType::Member {
            continue;
        }
        if rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            id,
            Some("Saint Snow"),
        ) {
            return game.new_id(card.card_no.as_ref());
        }
    }
    panic!("the DB must hold a Saint Snow card");
}

/// Stage ME, pay or decline the 1 energy, with or without a Saint Snow card in
/// the waitroom. Returns (blade on ME, whether the SS card is in hand).
fn run(pay: bool, ss_in_waitroom: bool) -> (i16, bool) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let me = game.id(ME);
    game.assert_card_identity(me, ME);
    game.add_to_stage(MemberArea::Center, me);
    game.give_energy(5);
    let ss = saint_snow_card(&mut game);
    if ss_in_waitroom {
        game.state.player1.waitroom.cards.push(ss);
    }
    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "runaway: {}", game.pending_choice_summary());
        match game.pending_choice_type().as_deref() {
            Some("SelectTarget") => game.select_choice_option(if pay { 1 } else { 0 }),
            Some("SelectCard") => game.select_indices(&[0]),
            other => panic!("unexpected prompt {other:?}"),
        }
    }
    (
        game.state.mods.get_blade_modifier(me),
        game.state.player1.hand.cards.contains(&ss),
    )
}

#[test]
fn paying_with_a_saint_snow_card_recovers_it_and_grants_two_blades() {
    let (blade, recovered) = run(true, true);
    assert!(recovered, "the Saint Snow card is recovered");
    assert_eq!(blade, 2, "そうした場合 -> ブレード2つ");
}

#[test]
fn declining_recovers_nothing_and_grants_nothing() {
    let (blade, recovered) = run(false, true);
    assert!(!recovered, "no payment, no recovery");
    assert_eq!(blade, 0);
}

#[test]
fn paying_without_a_saint_snow_card_grants_no_blades() {
    let (blade, recovered) = run(true, false);
    assert!(!recovered);
    assert_eq!(
        blade, 0,
        "そうした場合 is a gate: nothing recovered -> no blades"
    );
}
