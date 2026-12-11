//! 矢澤にこ `PL!-bp5-009-R` ab#0 (起動, idx 203 — Anniversary2026 QA):
//! cost discard 2 from hand; recover 1 live card from the waitroom
//! whose printed need includes heart06 ×3 or more.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const NICO: &str = "PL!-bp5-009-R";
const ELIGIBLE_LIVE: &str = "PL!SP-sd1-026-SD"; // need heart06 x4
const INELIGIBLE_LIVE: &str = "PL!-sd1-022-SD"; // need heart06 x2
const FILLER: &str = "PL!-sd1-010-SD";

fn heart06_need(game: &TestGame, id: i16) -> u8 {
    game.db
        .get_card(id)
        .and_then(|c| {
            c.need_heart
                .as_ref()
                .and_then(|n| n.hearts.get(&rabuka_engine::card::HeartColor::Heart06))
                .copied()
        })
        .unwrap_or(0)
}

fn setup_nico(game: &mut TestGame) -> (i16, i16, i16, i16) {
    fill_decks_default(game);
    let nico = game.id(NICO);
    game.assert_card_identity(nico, NICO);
    game.add_to_stage(MemberArea::Center, nico);
    let f1 = game.id(FILLER);
    let f2 = game.id(FILLER);
    let spare = game.id(FILLER);
    game.add_to_hand(f1);
    game.add_to_hand(f2);
    game.add_to_hand(spare);
    (nico, f1, f2, spare)
}

#[test]
fn nico_recovers_live_needing_three_or_more_heart06() {
    let mut game = TestGame::new(load_real_database());
    let (nico, f1, f2, spare) = setup_nico(&mut game);
    let eligible = game.id(ELIGIBLE_LIVE);
    game.assert_card_identity(eligible, ELIGIBLE_LIVE);
    assert!(
        heart06_need(&game, eligible) >= 3,
        "precondition: target live needs heart06 x{} (>=3)",
        heart06_need(&game, eligible)
    );
    let ineligible = game.id(INELIGIBLE_LIVE);
    assert_eq!(heart06_need(&game, ineligible), 2, "fixture: decoy live needs heart06 x2");
    game.state.player1.waitroom.cards.push(ineligible);
    game.state.player1.waitroom.cards.push(eligible);

    game.activate_ability(nico);

    // Cost: discard exactly f1+f2 (by identity).
    let mut guard = 0;
    while game.has_pending_choice() && guard < 8 {
        guard += 1;
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, count, .. } if zone == "hand" => {
                assert_eq!(count, 2, "the cost discards exactly 2");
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
            }
            Choice::SelectCard { zone, .. } if zone == "waitroom" || zone == "discard" => {
                assert_eq!(
                    game.pending_choice_count(),
                    1,
                    "only the heart06>=3 live may be offered (heart06x2 live and members excluded)"
                );
                game.select_indices(&[0]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Nico activation: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&eligible),
        "the heart06>=3 live was recovered to hand"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ineligible),
        "the heart06x2 live was NOT eligible and stays in the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&f1)
            && game.state.player1.waitroom.cards.contains(&f2),
        "both cost cards were discarded"
    );
    assert!(
        game.state.player1.hand.cards.contains(&spare),
        "the spare hand card was kept"
    );
}

#[test]
fn nico_no_eligible_live_cost_paid_nothing_recovered() {
    let mut game = TestGame::new(load_real_database());
    let (nico, f1, f2, spare) = setup_nico(&mut game);
    let ineligible = game.id(INELIGIBLE_LIVE);
    assert_eq!(heart06_need(&game, ineligible), 2, "fixture: only an ineligible live waits");
    game.state.player1.waitroom.cards.push(ineligible);

    game.activate_ability(nico);

    // Mandatory cost is paid first (discard the two fodders); the
    // effect then finds no eligible live and recovers nothing.
    let mut guard = 0;
    while game.has_pending_choice() && guard < 8 {
        guard += 1;
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, .. } if zone == "hand" => {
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
            }
            Choice::SelectCard { .. } => game.select_indices(&[]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Nico activation: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.waitroom.cards.contains(&f1)
            && game.state.player1.waitroom.cards.contains(&f2),
        "mandatory cost was paid"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ineligible),
        "ineligible live not recovered"
    );
    assert!(
        game.state.player1.hand.cards.contains(&spare),
        "spare kept; nothing else entered hand"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "hand holds only the spare (no recovery)"
    );
}

#[test]
fn nico_activation_refused_with_fewer_than_two_hand_cards() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let nico = game.id(NICO);
    game.assert_card_identity(nico, NICO);
    game.add_to_stage(MemberArea::Center, nico);
    let only = game.id(FILLER);
    game.add_to_hand(only);
    let eligible = game.id(ELIGIBLE_LIVE);
    game.state.player1.waitroom.cards.push(eligible);

    let result = game.try_activate_ability(nico);
    assert!(
        result.is_err(),
        "discard-2 cost with 1 hand card: activation refused, got {result:?}"
    );
    assert!(
        game.state.player1.hand.cards.contains(&only),
        "hand untouched on refusal"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&eligible),
        "nothing recovered"
    );
}

/// Exact boundary: a live needing heart06 EXACTLY 3 is eligible
/// (positives elsewhere are ×4/×5, negatives ×2/×1 — threshold
/// ∈{3,4} was indistinguishable without this). A waitroom MEMBER
/// is also staged as distractor: members carry no need_heart, so
/// only the exactly-3 live may be offered.
#[test]
fn nico_recovers_live_needing_exactly_three_heart06() {
    let mut game = TestGame::new(load_real_database());
    let (nico, f1, f2, spare) = setup_nico(&mut game);
    let exact3 = game.id("PL!-bp3-022-L");
    game.assert_card_identity(exact3, "PL!-bp3-022-L");
    assert_eq!(
        heart06_need(&game, exact3),
        3,
        "precondition: target live needs heart06 exactly 3 (the bound)"
    );
    let decoy = game.id(INELIGIBLE_LIVE); // needs x2
    let member = game.id("PL!HS-bp5-008-R"); // member with heart06 base heart, no need
    game.state.player1.waitroom.cards.push(decoy);
    game.state.player1.waitroom.cards.push(member);
    game.state.player1.waitroom.cards.push(exact3);

    game.activate_ability(nico);

    let mut guard = 0;
    while game.has_pending_choice() && guard < 8 {
        guard += 1;
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, .. } if zone == "hand" => {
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
            }
            Choice::SelectCard { zone, .. } if zone == "waitroom" || zone == "discard" => {
                assert_eq!(
                    game.pending_choice_count(),
                    1,
                    "only the exactly-3 live is offered (x2 live and member excluded)"
                );
                game.select_indices(&[0]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Nico activation: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&exact3),
        "exactly-3 live recovered to hand"
    );
    assert!(
        game.state.player1.hand.cards.contains(&spare)
            && !game.state.player1.hand.cards.contains(&decoy)
            && !game.state.player1.hand.cards.contains(&member),
        "spare kept; decoy live and member stayed in waitroom"
    );
}
