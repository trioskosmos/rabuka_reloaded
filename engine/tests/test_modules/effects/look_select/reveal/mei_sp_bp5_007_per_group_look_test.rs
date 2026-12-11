//! 米女メイ `PL!SP-bp5-007-R` ab#0 (登場, idx 251 — Anniversary2026 QA):
//! optional discard 1 from hand; look at top 5; you may reveal/take
//! up to 3 (one per group name) to hand; rest to waitroom.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const MEI: &str = "PL!SP-bp5-007-R"; // cost 15
const AQOURS_A: &str = "PL!S-bp5-003-R"; // 果南 (Aqours)
const AQOURS_B: &str = "PL!S-bp5-004-R"; // ダイヤ (Aqours, same-group second)
const MUS: &str = "PL!-sd1-001-SD"; // 穂乃果 (μ's)
const LIELLA: &str = "PL!SP-bp2-006-R\u{ff0b}"; // かのん (Liella!)
const FILLER: &str = "PL!-sd1-010-SD"; // μ's too (second of that group)

fn setup_debut(game: &mut TestGame) -> (i16, i16, Vec<i16>, i16) {
    fill_decks_default(game);
    let top5: Vec<i16> = [AQOURS_A, AQOURS_B, MUS, LIELLA, FILLER]
        .iter()
        .map(|no| game.id(no))
        .collect();
    let below = game.id(FILLER);
    game.state.player1.main_deck.cards.clear();
    for id in &top5 {
        game.state.player1.main_deck.cards.push(*id);
    }
    game.state.player1.main_deck.cards.push(below);
    let filler = game.id(FILLER);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }

    let mei = game.id(MEI);
    game.assert_card_identity(mei, MEI);
    let fodder = game.id(FILLER);
    game.add_to_hand(mei);
    game.add_to_hand(fodder);
    game.give_energy(25);
    game.play_to_stage(mei, MemberArea::Center);
    (mei, fodder, top5, below)
}

fn option_index_for(
    game: &TestGame,
    filtered_indices: &Option<Vec<usize>>,
    want: i16,
) -> usize {
    match filtered_indices {
        Some(fi) => fi
            .iter()
            .position(|&li| game.state.looked_at_cards.get(li) == Some(&want))
            .expect("desired card must be among offered options"),
        None => game
            .state
            .looked_at_cards
            .iter()
            .position(|&c| c == want)
            .expect("desired card among looked-at five"),
    }
}

/// Answer the debut chain: optional discard (pay picks fodder by
/// identity; decline skips), then per-group picks one at a time in
/// `wants` order. Returns (saw_cost, saw_look).
fn answer_chain(
    game: &mut TestGame,
    pay: bool,
    fodder: i16,
    wants: &[i16],
) -> (bool, bool) {
    let mut saw_cost = false;
    let mut saw_look = false;
    let mut queue: Vec<i16> = wants.to_vec();
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "Mei debut chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, filtered_indices, .. } if zone == "hand" => {
                saw_cost = true;
                if pay {
                    let pos = match &filtered_indices {
                        Some(fi) => fi
                            .iter()
                            .position(|&hi| {
                                game.state.player1.hand.cards.get(hi) == Some(&fodder)
                            })
                            .expect("fodder must be among offered options"),
                        None => game
                            .state
                            .player1
                            .hand
                            .cards
                            .iter()
                            .position(|&c| c == fodder)
                            .expect("fodder in hand"),
                    };
                    game.select_indices(&[pos]);
                } else {
                    game.select_indices(&[]);
                }
            }
            Choice::SelectCard { zone, filtered_indices, .. }
                if zone == "looked_at" =>
            {
                saw_look = true;
                if queue.is_empty() {
                    // Stop taking more (per-group cap reached or done).
                    game.select_indices(&[]);
                } else {
                    let want = queue.remove(0);
                    let pos = option_index_for(game, &filtered_indices, want);
                    game.select_indices(&[pos]);
                }
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Mei debut chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (saw_cost, saw_look)
}

#[test]
fn mei_pay_looks_five_takes_one_per_group_up_to_three() {
    let mut game = TestGame::new(load_real_database());
    let (_mei, fodder, top5, below) = setup_debut(&mut game);
    let (aqours_a, aqours_b, mus, liella, _fifth) = (
        top5[0], top5[1], top5[2], top5[3], top5[4],
    );

    let (saw_cost, saw_look) =
        answer_chain(&mut game, true, fodder, &[aqours_a, mus, liella]);

    assert!(saw_cost, "optional discard cost offered");
    assert!(saw_look, "paying opens the look-5 selection");
    for taken in [aqours_a, mus, liella] {
        assert!(
            game.state.player1.hand.cards.contains(&taken),
            "one per group taken (Aqours/μ's/Liella!)"
        );
    }
    assert!(
        game.state.player1.waitroom.cards.contains(&aqours_b),
        "the SECOND Aqours member cannot be taken (per-group cap 1)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&_fifth),
        "the fifth looked card (second μ's) also stays (per-group cap)"
    );
    assert!(
        game.state.player1.main_deck.cards.contains(&below),
        "sixth card below the window untouched"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&fodder),
        "discard cost paid"
    );
}

/// Per-group enforcement across SEQUENTIAL answers (idx 251):
/// after taking one Aqours card, a second Aqours card in the pool
/// must no longer be offered — answering one card per prompt must
/// not walk past 「各グループ名につき1枚ずつ」.
#[test]
fn mei_per_group_blocks_second_aqours_across_prompts() {
    let mut game = TestGame::new(load_real_database());
    let (_mei, fodder, top5, _below) = setup_debut(&mut game);
    let (aqours_a, aqours_b, mus, liella, _fifth) = (
        top5[0], top5[1], top5[2], top5[3], top5[4],
    );

    // Pay, then take ONLY the first Aqours card at the first prompt.
    assert!(game.has_pending_choice(), "cost prompt expected");
    // Answer cost by identity.
    let mut guard = 0;
    let mut took_first = false;
    while game.has_pending_choice() && guard < 16 {
        guard += 1;
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, filtered_indices, .. } if zone == "hand" => {
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&hi| game.state.player1.hand.cards.get(hi) == Some(&fodder))
                        .expect("fodder offered"),
                    None => game
                        .state
                        .player1
                        .hand
                        .cards
                        .iter()
                        .position(|&c| c == fodder)
                        .expect("fodder in hand"),
                };
                game.select_indices(&[pos]);
            }
            Choice::SelectCard { zone, filtered_indices, .. } if zone == "looked_at" => {
                if !took_first {
                    let pos = option_index_for(&game, &filtered_indices, aqours_a);
                    game.select_indices(&[pos]);
                    took_first = true;
                } else {
                    // Second prompt: the other Aqours card must NOT be
                    // among the offered options any more.
                    let offered_ids: Vec<i64> = game
                        .state
                        .get_pending_choice_json()
                        .and_then(|v| v["selection_cards"].as_array().cloned())
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|c| c["id"].as_i64())
                        .collect();
                    let opt_count = game.pending_choice_option_count();
                    assert!(
                        !offered_ids.contains(&(aqours_b as i64)) || opt_count != Some(2),
                        "second Aqours card must be excluded after the first take (offered={offered_ids:?} count={opt_count:?})"
                    );
                    // Finish by taking μ's + Liella! if still prompted.
                    let mut done = true;
                    for want in [mus, liella] {
                        if game
                            .state
                            .looked_at_cards
                            .contains(&want)
                        {
                            let pos = option_index_for(&game, &filtered_indices, want);
                            game.select_indices(&[pos]);
                            done = false;
                            break;
                        }
                    }
                    if done {
                        game.select_indices(&[]);
                    }
                }
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Mei per-group chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);

    assert!(took_first, "first Aqours pick happened");
    assert!(
        game.state.player1.hand.cards.contains(&aqours_a),
        "first Aqours taken"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&aqours_b),
        "second Aqours card NOT taken (per-group cap across prompts)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&aqours_b),
        "second Aqours card remains in the waitroom"
    );
}

#[test]
fn mei_decline_skips_look_entirely() {
    let mut game = TestGame::new(load_real_database());
    let (_mei, fodder, top5, _below) = setup_debut(&mut game);
    let deck_before = game.state.player1.main_deck.cards.len();

    let (saw_cost, saw_look) = answer_chain(&mut game, false, fodder, &[]);

    assert!(saw_cost, "cost offered before declining");
    assert!(!saw_look, "declining must skip the look entirely");
    assert!(
        game.state.player1.hand.cards.contains(&fodder),
        "fodder kept on decline"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "deck untouched on decline"
    );
    for &seen in &top5 {
        assert!(
            !game.state.player1.hand.cards.contains(&seen),
            "nothing taken on decline"
        );
    }
}
