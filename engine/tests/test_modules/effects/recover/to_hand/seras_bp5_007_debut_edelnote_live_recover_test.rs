//! セラス・柳田・リリエンフェルト `PL!HS-bp5-007-R` ab#0 (登場, idx 215 —
//! Anniversary2026 QA): optional discard 2 from hand; recover 1
//! 『Edel Note』 live card from the waitroom to hand.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const SERAS: &str = "PL!HS-bp5-007-R"; // cost 13
const EDEL_LIVE: &str = "PL!HS-bp5-022-L"; // Retrofuture, Edel Note live
const DECOY_LIVE: &str = "PL!-sd1-020-SD"; // μ's live (not Edel Note)
const FILLER: &str = "PL!-sd1-010-SD";

struct Staged {
    seras: i16,
    f1: i16,
    f2: i16,
    spare: i16,
    edel: i16,
    decoy: i16,
    edel_member: i16,
}

fn setup_debut(game: &mut TestGame, with_edel: bool) -> Staged {
    fill_decks_default(game);
    let seras = game.id(SERAS);
    game.assert_card_identity(seras, SERAS);
    game.assert_card_cost(seras, 13);
    let edel = game.id(EDEL_LIVE);
    game.assert_card_identity(edel, EDEL_LIVE);
    let decoy = game.id(DECOY_LIVE);
    game.state.player1.waitroom.cards.push(decoy);
    // An Edel Note MEMBER also waits in the room: the recovery is
    // live_cards only, so she must never be offered.
    let edel_member = game.id("PL!HS-bp5-008-R");
    game.assert_card_identity(edel_member, "PL!HS-bp5-008-R");
    game.state.player1.waitroom.cards.push(edel_member);
    if with_edel {
        game.state.player1.waitroom.cards.push(edel);
    }
    let f1 = game.id(FILLER);
    let f2 = game.id(FILLER);
    let spare = game.id(FILLER);
    game.add_to_hand(seras);
    game.add_to_hand(f1);
    game.add_to_hand(f2);
    game.add_to_hand(spare);
    game.give_energy(20);
    game.play_to_stage(seras, MemberArea::Center);
    Staged {
        seras,
        f1,
        f2,
        spare,
        edel,
        decoy,
        edel_member,
    }
}

/// Answer the debut chain: optional discard-2 (pay picks f1+f2 by
/// identity; decline skips), then the waitroom recovery pick.
/// Returns (saw_cost, saw_recover_prompt, recover_options).
fn answer_chain(game: &mut TestGame, pay: bool, f1: i16, f2: i16) -> (bool, bool, Option<usize>) {
    let mut saw_cost = false;
    let mut saw_recover = false;
    let mut recover_options: Option<usize> = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "Seras debut chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, count, .. } if zone == "hand" => {
                saw_cost = true;
                assert_eq!(count, 2, "the optional cost discards exactly 2");
                if pay {
                    let mut positions = Vec::new();
                    for want in [f1, f2] {
                        positions.push(
                            game.state
                                .player1
                                .hand
                                .cards
                                .iter()
                                .position(|&c| c == want)
                                .expect("cost fodder in hand"),
                        );
                    }
                    game.select_indices(&positions);
                } else {
                    game.select_indices(&[]);
                }
            }
            Choice::SelectCard { zone, .. } if zone == "waitroom" || zone == "discard" => {
                saw_recover = true;
                recover_options = Some(game.pending_choice_count());
                game.select_indices(&[0]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Seras debut chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (saw_cost, saw_recover, recover_options)
}

#[test]
fn seras_debut_pay_recovers_edelnote_live_from_waitroom() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_debut(&mut game, true);

    let (saw_cost, saw_recover, options) = answer_chain(&mut game, true, s.f1, s.f2);

    assert!(saw_cost, "the optional discard-2 cost must be offered");
    // A sole eligible candidate may auto-recover without a prompt;
    // when a prompt does appear it must offer exactly one card.
    assert!(
        matches!(options, None | Some(1)),
        "only the Edel Note live may be offered (μ's decoy live and Edel member excluded), got {options:?} saw_recover={saw_recover}"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.edel_member),
        "the Edel Note MEMBER in the waitroom is not recoverable (live_cards only)"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.edel),
        "the Edel Note live was recovered to hand"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.decoy),
        "the non-Edel live stays in the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.f1)
            && game.state.player1.waitroom.cards.contains(&s.f2),
        "both cost cards discarded"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.spare),
        "spare hand card kept"
    );
}

#[test]
fn seras_debut_decline_recovers_nothing() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_debut(&mut game, true);

    let (saw_cost, saw_recover, _) = answer_chain(&mut game, false, s.f1, s.f2);

    assert!(saw_cost, "the optional cost is offered before declining");
    assert!(!saw_recover, "declining must skip the recovery entirely");
    assert!(
        game.state.player1.hand.cards.contains(&s.f1)
            && game.state.player1.hand.cards.contains(&s.f2),
        "declining keeps both would-be cost cards"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.edel),
        "Edel live stays in the waitroom"
    );
}

#[test]
fn seras_debut_pay_with_no_edelnote_live_recovers_nothing() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_debut(&mut game, false);

    let (saw_cost, _saw_recover, options) = answer_chain(&mut game, true, s.f1, s.f2);

    assert!(saw_cost, "cost offered and paid");
    assert!(
        matches!(options, None | Some(0)),
        "no Edel Note live in waitroom: nothing may be offered (got {options:?})"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.decoy),
        "decoy live untouched"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.spare)
            && game.state.player1.hand.cards.len() == 1,
        "hand holds only the spare (no recovery)"
    );
}
