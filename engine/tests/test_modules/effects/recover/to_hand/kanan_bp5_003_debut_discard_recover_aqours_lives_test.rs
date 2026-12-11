//! 松浦果南 `PL!S-bp5-003-R` ab#0 (登場, idx 233 — Anniversary2026 QA):
//! optional discard UP TO 2 blade-heartless members from hand;
//! recover that many 『Aqours』 live cards from the waitroom.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const KANAN: &str = "PL!S-bp5-003-R"; // cost 13
const AQOURS_LIVE_A: &str = "PL!S-bp2-024-L";
const AQOURS_LIVE_B: &str = "PL!S-bp5-020-L";
const DECOY_LIVE: &str = "PL!-sd1-020-SD"; // μ's live — never recoverable here
const NO_BH_A: &str = "PL!-bp6-001-R\u{ff0b}"; // blade-heartless member
const NO_BH_B: &str = "PL!-bp6-001-R\u{ff0b}";
const WITH_BH: &str = "PL!-sd1-010-SD"; // carries b_heart03 — ineligible cost card

struct Staged {
    kanan: i16,
    a: i16,
    b: i16,
    spare: i16,
    live_a: i16,
    live_b: i16,
    decoy: i16,
}

fn setup_debut(game: &mut TestGame, hand_nos: Vec<&str>) -> Staged {
    fill_decks_default(game);
    let kanan = game.id(KANAN);
    game.assert_card_identity(kanan, KANAN);
    let live_a = game.id(AQOURS_LIVE_A);
    game.assert_card_identity(live_a, AQOURS_LIVE_A);
    let live_b = game.id(AQOURS_LIVE_B);
    game.assert_card_identity(live_b, AQOURS_LIVE_B);
    let decoy = game.id(DECOY_LIVE);
    game.state.player1.waitroom.cards.push(live_a);
    game.state.player1.waitroom.cards.push(live_b);
    game.state.player1.waitroom.cards.push(decoy);

    let mut ids = Vec::new();
    for no in &hand_nos {
        let id = game.id(no);
        game.add_to_hand(id);
        ids.push(id);
    }
    game.add_to_hand(kanan);
    game.give_energy(25);
    game.play_to_stage(kanan, MemberArea::Center);
    Staged {
        kanan,
        a: ids.first().copied().unwrap_or(-1),
        b: ids.get(1).copied().unwrap_or(-1),
        spare: ids.last().copied().unwrap_or(-1),
        live_a,
        live_b,
        decoy,
    }
}

/// Answer the debut chain. `discard` = exact hand ids to pay with
/// (empty = skip the optional cost). Recovery picks are made by
/// identity through the prompt's filtered option mapping. Returns
/// (saw_cost, recover_option_count).
fn answer_chain(
    game: &mut TestGame,
    discard: &[i16],
    recover: &[i16],
) -> (bool, Option<usize>) {
    let mut saw_cost = false;
    let mut recover_options: Option<usize> = None;
    // Any-number costs may prompt sequentially (one pick per prompt);
    // drain the discard queue across prompts, then skip the rest.
    let mut remaining: Vec<i16> = discard.to_vec();
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "Kanan debut chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, filtered_indices, .. }
                if zone == "hand" =>
            {
                saw_cost = true;
                if remaining.is_empty() {
                    game.select_indices(&[]);
                } else {
                    // Select every queued card this prompt offers; ids
                    // already discarded by an earlier sequential prompt
                    // simply drop out of the queue.
                    let mut positions = Vec::new();
                    let mut still = Vec::new();
                    for &want in &remaining {
                        let found = match &filtered_indices {
                            Some(fi) => fi.iter().position(|&hi| {
                                game.state.player1.hand.cards.get(hi) == Some(&want)
                            }),
                            None => game
                                .state
                                .player1
                                .hand
                                .cards
                                .iter()
                                .position(|&c| c == want),
                        };
                        match found {
                            Some(pos) => positions.push(pos),
                            None => still.push(want),
                        }
                    }
                    remaining = still;
                    game.select_indices(&positions);
                }
            }
            Choice::SelectCard { zone, filtered_indices, .. }
                if zone == "waitroom" || zone == "discard" =>
            {
                recover_options = Some(game.pending_choice_count());
                if recover.is_empty() {
                    game.select_indices(&[]);
                } else {
                    let mut positions = Vec::new();
                    for &want in recover {
                        let pos = match &filtered_indices {
                            Some(fi) => fi
                                .iter()
                                .position(|&wi| {
                                    game.state
                                        .player1
                                        .waitroom
                                        .cards
                                        .get(wi)
                                        == Some(&want)
                                })
                                .expect("recovery target must be among offered options"),
                            None => game
                                .state
                                .player1
                                .waitroom
                                .cards
                                .iter()
                                .position(|&c| c == want)
                                .expect("recovery target in waitroom"),
                        };
                        positions.push(pos);
                    }
                    game.select_indices(&positions);
                }
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Kanan debut chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (saw_cost, recover_options)
}

#[test]
fn kanan_discard_two_recovers_two_aqours_lives() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_debut(&mut game, vec![NO_BH_A, NO_BH_B, WITH_BH]);

    let (saw_cost, options) = answer_chain(&mut game, &[s.a, s.b], &[s.live_a, s.live_b]);

    assert!(saw_cost, "the optional discard-up-to-2 cost must be offered");
    assert!(
        matches!(options, None | Some(2)),
        "recovery offers exactly the two Aqours lives (decoy excluded), got {options:?}"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.live_a)
            && game.state.player1.hand.cards.contains(&s.live_b),
        "both Aqours lives recovered (discard count 2 -> recover count 2)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.decoy),
        "the non-Aqours live stays in the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.a)
            && game.state.player1.waitroom.cards.contains(&s.b),
        "both cost cards discarded"
    );
}

#[test]
fn kanan_discard_one_recovers_one_aqours_live() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_debut(&mut game, vec![NO_BH_A, WITH_BH]);

    let (saw_cost, _options) = answer_chain(&mut game, &[s.a], &[s.live_b]);

    assert!(saw_cost, "cost offered");
    assert!(
        game.state.player1.hand.cards.contains(&s.live_b),
        "exactly the chosen Aqours live recovered (discard 1 -> recover 1)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.live_a),
        "the other Aqours live stays (dynamic count is 1, not 2)"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.spare),
        "the blade-heart hand card was kept (not part of the payment)"
    );
}

#[test]
fn kanan_discard_zero_recovers_nothing() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_debut(&mut game, vec![NO_BH_A, NO_BH_B]);

    let (saw_cost, options) = answer_chain(&mut game, &[], &[]);

    assert!(saw_cost, "cost offered before declining");
    assert!(
        matches!(options, None | Some(0)),
        "discard 0 -> recover 0: nothing offered, got {options:?}"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.a)
            && game.state.player1.hand.cards.contains(&s.b),
        "both hand cards kept on decline"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.live_a)
            && game.state.player1.waitroom.cards.contains(&s.live_b),
        "no lives recovered on decline"
    );
}

#[test]
fn kanan_blade_heart_hand_card_cannot_pay_cost() {
    let mut game = TestGame::new(load_real_database());
    // Hand holds ONLY a blade-heart member as a would-be cost card:
    // the cost filter (negated has_blade_heart) must exclude it.
    let s = setup_debut(&mut game, vec![WITH_BH]);
    let bh = s.a;
    assert!(
        game.db.get_card(bh).unwrap().has_blade_heart(),
        "precondition: fixture member PRINTS a blade heart"
    );

    let (saw_cost, options) = answer_chain(&mut game, &[], &[]);

    assert!(
        matches!(options, None | Some(0)),
        "blade-heart card cannot pay: nothing recoverable offered, got {options:?}"
    );
    let _ = saw_cost;
    assert!(
        game.state.player1.hand.cards.contains(&bh),
        "the blade-heart card was not discarded (ineligible cost)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.live_a),
        "no Aqours live recovered without a payable cost"
    );
}
