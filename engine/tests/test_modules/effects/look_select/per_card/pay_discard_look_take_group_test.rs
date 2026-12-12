//! Debut optional-discard-cost look-and-select family
//! (idx1039 Yoshiko look4/GK, idx1040 Hanamaru look5/AZALEA,
//! idx1042 Ruby look3/CYaRon!, idx1044 Dia look5/heart04-need live):
//! discard 1 from hand (optional) -> look at the top N -> may reveal
//! and take 1 matching card to hand -> discard the rest. Declining
//! the cost forfeits the look entirely.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const SEED: &str = "PL!-sd1-013-SD";
const FILLER: &str = "PL!-sd1-013-SD";

struct Case {
    card: &'static str,
    look_n: usize,
    match_no: &'static str,
    other_no: &'static str,
}

struct Outcome {
    seed: i16,
    match_id: i16,
    looked: Vec<i16>,
    saw_cost: bool,
    saw_take: bool,
    take_options: Option<usize>,
}

/// Stage `card`, seed hand + distinct deck top with the match at
/// index 1, fire Debut. Cost prompt answered by `pay` (pick seed /
/// skip), take prompt by `take` (pick the match / skip).
fn run_case(game: &mut TestGame, case: &Case, pay: bool, take: bool) -> Outcome {
    fill_decks_default(game);
    let card = game.id(case.card);
    game.assert_card_identity(card, case.card);
    game.add_to_stage(MemberArea::Center, card);
    let seed = game.new_id(SEED);
    game.state.player1.hand.cards.push(seed);
    let mut looked = Vec::new();
    for i in 0..case.look_n {
        let no = if i == 1 { case.match_no } else { case.other_no };
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.state.player1.main_deck.cards[i] = id;
        looked.push(id);
    }
    let match_id = looked[1];

    fire_trigger(game, card, AbilityTrigger::Debut, "登場");

    let mut saw_cost = false;
    let mut saw_take = false;
    let mut take_options = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 24, "look chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "hand" => {
                saw_cost = true;
                if pay {
                    let hand = game.state.player1.hand.cards.clone();
                    let pos = match &filtered_indices {
                        Some(fi) => fi
                            .iter()
                            .position(|&hi| hand.get(hi) == Some(&seed))
                            .expect("seed among cost options"),
                        None => hand
                            .iter()
                            .position(|&c| c == seed)
                            .expect("seed in hand"),
                    };
                    game.select_indices(&[pos]);
                } else {
                    game.select_indices(&[]);
                }
            }
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "looked_at" => {
                saw_take = true;
                if take_options.is_none() {
                    take_options = game.pending_choice_option_count();
                }
                if take {
                    let pool = game.state.looked_at_cards.clone();
                    let pos = match &filtered_indices {
                        Some(fi) => fi
                            .iter()
                            .position(|&li| pool.get(li) == Some(&match_id))
                            .expect("match among take options"),
                        None => pool
                            .iter()
                            .position(|&c| c == match_id)
                            .expect("match in looked pool"),
                    };
                    game.select_indices(&[pos]);
                } else {
                    game.select_indices(&[]);
                }
            }
            other => panic!("unexpected prompt in look family chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    Outcome {
        seed,
        match_id,
        looked,
        saw_cost,
        saw_take,
        take_options,
    }
}

fn assert_paid_taken(game: &TestGame, o: &Outcome, case: &Case) {
    assert!(o.saw_cost, "cost prompt must appear");
    assert!(o.saw_take, "take prompt must appear after paying");
    assert_eq!(
        o.take_options,
        Some(1),
        "only the matching card is offered"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&o.seed),
        "cost seed discarded"
    );
    assert!(
        game.state.player1.hand.cards.contains(&o.match_id),
        "matching card revealed and taken to hand"
    );
    for (&id, i) in o.looked.iter().zip(0..) {
        if i == 1 {
            continue;
        }
        assert!(
            game.state.player1.waitroom.cards.contains(&id),
            "unselected looked card {id} discarded"
        );
    }
    assert_eq!(case.look_n, o.looked.len(), "fixture sanity");
}

#[test]
fn yoshiko_pb2_024_pay_discard_look4_take_gk() {
    let case = Case {
        card: "PL!S-pb2-024-N",
        look_n: 4,
        match_no: "PL!S-PR-014-PR", // Guilty Kiss
        other_no: FILLER,
    };
    let mut game = TestGame::new(load_real_database());
    let o = run_case(&mut game, &case, true, true);
    assert_paid_taken(&game, &o, &case);
}

#[test]
fn hanamaru_pb2_025_pay_discard_look5_take_azalea() {
    let case = Case {
        card: "PL!S-pb2-025-N",
        look_n: 5,
        match_no: "PL!S-PR-019-PR", // AZALEA
        other_no: FILLER,
    };
    let mut game = TestGame::new(load_real_database());
    let o = run_case(&mut game, &case, true, true);
    assert_paid_taken(&game, &o, &case);
}

#[test]
fn ruby_pb2_027_pay_discard_look3_take_cyaron() {
    let case = Case {
        card: "PL!S-pb2-027-N",
        look_n: 3,
        match_no: "PL!S-PR-021-PR", // CYaRon!
        other_no: FILLER,
    };
    let mut game = TestGame::new(load_real_database());
    let o = run_case(&mut game, &case, true, true);
    assert_paid_taken(&game, &o, &case);
}

#[test]
fn dia_pb2_031_pay_discard_look5_take_heart04_need_live() {
    let case = Case {
        card: "PL!S-pb2-031-N",
        look_n: 5,
        match_no: "LL-PR-004-PR", // live needing heart04
        other_no: "PL!-bp3-019-L", // live without heart04 need
    };
    let mut game = TestGame::new(load_real_database());
    let o = run_case(&mut game, &case, true, true);
    assert_paid_taken(&game, &o, &case);
}

#[test]
fn yoshiko_pb2_024_skip_take_discards_all_looked() {
    let case = Case {
        card: "PL!S-pb2-024-N",
        look_n: 4,
        match_no: "PL!S-PR-014-PR",
        other_no: FILLER,
    };
    let mut game = TestGame::new(load_real_database());
    let o = run_case(&mut game, &case, true, false);

    assert!(o.saw_take, "take prompt offered (てもよい) before declining");
    assert!(
        game.state.player1.waitroom.cards.contains(&o.seed),
        "cost still paid"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&o.match_id)
            && game.state.player1.waitroom.cards.contains(&o.match_id),
        "declined take: match discarded with the rest"
    );
    assert_eq!(game.state.player1.hand.cards.len(), 0, "hand empty after skip");
}

#[test]
fn yoshiko_pb2_024_decline_cost_looks_nothing() {
    let case = Case {
        card: "PL!S-pb2-024-N",
        look_n: 4,
        match_no: "PL!S-PR-014-PR",
        other_no: FILLER,
    };
    let mut game = TestGame::new(load_real_database());
    let o = run_case(&mut game, &case, false, true);

    assert!(o.saw_cost, "cost prompt offered before decline");
    assert!(!o.saw_take, "declining the cost forfeits the look");
    assert!(
        game.state.player1.hand.cards.contains(&o.seed),
        "seed stays in hand"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&o.match_id),
        "match never taken"
    );
    assert_eq!(
        game.state.player1.main_deck.cards[1], o.match_id,
        "deck untouched (match still at index 1)"
    );
}

#[test]
fn dia_pb2_031_live_without_heart04_need_not_offered() {
    // Looked window has NO heart04-need live: pay, then no take prompt
    // candidates — everything looked is discarded.
    let case = Case {
        card: "PL!S-pb2-031-N",
        look_n: 5,
        match_no: "PL!-bp3-019-L", // no heart04 in need
        other_no: FILLER,
    };
    let mut game = TestGame::new(load_real_database());
    let o = run_case(&mut game, &case, true, true);

    assert_eq!(
        o.take_options,
        None,
        "no qualifying live in the window -> no take offer"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&o.match_id),
        "heart04-less live not taken"
    );
    for &id in &o.looked {
        assert!(
            game.state.player1.waitroom.cards.contains(&id),
            "all looked cards discarded"
        );
    }
}
