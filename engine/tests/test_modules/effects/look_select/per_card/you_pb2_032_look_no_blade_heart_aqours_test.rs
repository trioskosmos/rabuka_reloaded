//! 渡辺 曜 `PL!S-pb2-032-N` ab#0 (登場, idx 1045 — PBLS02 QA):
//! optional discard-1-hand cost -> look at top 5 -> may reveal and
//! take 1 『Aqours』 MEMBER CARD WITHOUT a blade heart -> discard rest.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const YOU: &str = "PL!S-pb2-032-N";
const NO_BH: &str = "PL!S-PR-013-PR"; // Aqours member, no blade heart
const WITH_BH: &str = "PL!S-PR-014-PR"; // Aqours member, has blade heart
const MUS_NO_BH: &str = "PL!-sd1-001-SD"; // μ's member, no blade heart (group decoy)
const FILLER: &str = "PL!-sd1-013-SD";

struct Staged {
    seed: i16,
    match_id: i16,
    decoy: i16,
    group_decoy: i16,
    saw_cost: bool,
    saw_take: bool,
    take_options: Option<usize>,
}

/// You center; hand seed; deck top5 = [BH decoy, no-BH match, fillers].
/// Cost prompt answered by `pay`, take prompt by `take`.
fn setup_fire(game: &mut TestGame, pay: bool, take: bool) -> Staged {
    fill_decks_default(game);
    let you = game.id(YOU);
    game.assert_card_identity(you, YOU);
    game.add_to_stage(MemberArea::Center, you);
    let seed = game.new_id(FILLER);
    game.state.player1.hand.cards.push(seed);
    let decoy = game.new_id(WITH_BH);
    game.assert_card_identity(decoy, WITH_BH);
    assert!(
        game.db.get_card(decoy).is_some_and(|c| c.has_blade_heart()),
        "precondition: decoy HAS a blade heart"
    );
    let match_id = game.new_id(NO_BH);
    game.assert_card_identity(match_id, NO_BH);
    assert!(
        !game.db.get_card(match_id).is_some_and(|c| c.has_blade_heart()),
        "precondition: match has NO blade heart"
    );
    game.state.player1.main_deck.cards[0] = decoy;
    game.state.player1.main_deck.cards[1] = match_id;
    let group_decoy = game.new_id(MUS_NO_BH);
    game.assert_card_identity(group_decoy, MUS_NO_BH);
    assert!(
        !game.db.get_card(group_decoy).is_some_and(|c| c.has_blade_heart()),
        "precondition: group decoy also has NO blade heart (isolates the 『Aqours』 operand)"
    );
    game.state.player1.main_deck.cards[2] = group_decoy;
    for i in 3..5 {
        let id = game.new_id(FILLER);
        game.state.player1.main_deck.cards[i] = id;
    }

    fire_trigger(game, you, AbilityTrigger::Debut, "登場");

    let mut saw_cost = false;
    let mut saw_take = false;
    let mut take_options = None;
    let mut cost_phase = true;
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
                cost_phase = false;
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
                count,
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
                    let _ = count;
                    game.select_indices(&[pos]);
                } else {
                    game.select_indices(&[]);
                }
            }
            other => panic!("unexpected prompt in You look chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    let _ = cost_phase;
    Staged {
        seed,
        match_id,
        decoy,
        group_decoy,
        saw_cost,
        saw_take,
        take_options,
    }
}

#[test]
fn you_pb2_032_pay_look5_takes_bladeless_aqours_member() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_fire(&mut game, true, true);

    assert!(s.saw_cost && s.saw_take, "both prompts appear after paying");
    assert_eq!(
        s.take_options,
        Some(1),
        "only the blade-heart-less Aqours member is offered"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.seed),
        "cost seed discarded"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.match_id),
        "blade-heart-less Aqours member taken"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.decoy),
        "blade-heart Aqours member discarded with the rest"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.group_decoy),
        "non-Aqours bladeless member also discarded (『Aqours』 operand)"
    );
}

#[test]
fn you_pb2_032_pay_skip_take_discards_all_looked() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_fire(&mut game, true, false);

    assert!(s.saw_cost && s.saw_take, "both prompts appear after paying");
    assert!(
        game.state.player1.waitroom.cards.contains(&s.seed),
        "cost still paid"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&s.match_id)
            && game.state.player1.waitroom.cards.contains(&s.match_id),
        "declined take: match discarded with the rest"
    );
    assert_eq!(game.state.player1.hand.cards.len(), 0, "hand empty after skip");
}

#[test]
fn you_pb2_032_decline_cost_looks_nothing() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_fire(&mut game, false, true);

    assert!(s.saw_cost, "cost prompt offered before decline");
    assert!(!s.saw_take, "declining the cost forfeits the look");
    assert!(
        game.state.player1.hand.cards.contains(&s.seed),
        "seed stays in hand"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&s.match_id),
        "match never taken"
    );
    assert_eq!(
        game.state.player1.main_deck.cards[0], s.decoy,
        "look never happened: deck top untouched"
    );
    assert_eq!(
        game.state.player1.main_deck.cards[1], s.match_id,
        "match still second on deck"
    );
}
