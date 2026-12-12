//! New Romantic Sailors `PL!S-pb2-042-L` ab#0 (ライブ開始時, idx 1053
//! — PBLS02 QA): optional cost — wait 2 distinct-name 『Guilty Kiss』
//! members; then +1 score, and you may activate 1 Debut ability of
//! a 『Guilty Kiss』 member on your stage (paying its cost if any).
//!
//! The activate leg used to carry no source_card at all (the clause
//! chooses the member itself: 「自分のステージにいる『G』のメンバー
//! 1人が持つ登場能力」), so the engine fired nobody.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!S-pb2-042-L";
const YOSHIKO: &str = "PL!S-pb2-015-P＋"; // Debut: per-other-GK look2/take1 (no cost)
const MARI: &str = "PL!S-pb2-008-PP"; // Debut: heart02 gain if behind (no cost)
const RIKO: &str = "PL!S-pb2-011-P＋"; // Debut: wait fewer-blade opp
const SEED: &str = "PL!-sd1-013-SD";
const GK_TOP: &str = "PL!S-PR-014-PR";

struct Staged {
    live: i16,
    yoshi: i16,
    mari: i16,
    riko: i16,
    gk_top: i16,
    saw_pay_gate: bool,
}

/// Stage Yoshiko/Mari/Riko (all Guilty Kiss, distinct names), seed
/// hand + deck-top GK card, opp hand `opp_hand_n` fodder. Fire
/// LiveStart. Answers: pay gate by `pay`; wait-2 picks Yoshiko+Mari
/// by identity; activation select picks `activate_no` member (or
/// skips when None); any later prompts generic first-option.
fn setup_fire(
    game: &mut TestGame,
    pay: bool,
    activate_no: Option<&str>,
    opp_hand_n: usize,
) -> Staged {
    fill_decks_default(game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    let yoshi = game.new_id(YOSHIKO);
    let mari = game.new_id(MARI);
    let riko = game.new_id(RIKO);
    for id in [yoshi, mari, riko] {
        assert!(
            game.db.get_card(id).is_some_and(|c| c.is_member()),
            "precondition: staged GK member"
        );
    }
    game.assert_card_identity(yoshi, YOSHIKO);
    game.assert_card_identity(mari, MARI);
    game.assert_card_identity(riko, RIKO);
    game.add_to_stage(MemberArea::LeftSide, yoshi);
    game.add_to_stage(MemberArea::Center, mari);
    game.add_to_stage(MemberArea::RightSide, riko);
    let seed = game.new_id(SEED);
    game.state.player1.hand.cards.push(seed);
    let gk_top = game.new_id(GK_TOP);
    game.assert_card_identity(gk_top, GK_TOP);
    game.state.player1.main_deck.cards[1] = gk_top;
    for i in [0usize, 2, 3] {
        let id = game.new_id(SEED);
        game.state.player1.main_deck.cards[i] = id;
    }
    // Distinct deck-top seed ids for the look assertions.
    for _ in 0..opp_hand_n {
        let id = game.new_id(SEED);
        game.state.player2.hand.cards.push(id);
    }
    let by_no = |no: &str| match no {
        YOSHIKO => yoshi,
        MARI => mari,
        RIKO => riko,
        _ => panic!("unknown member {no}"),
    };

    fire_trigger(game, live, AbilityTrigger::LiveStart, "ライブ開始時");

    let mut saw_pay_gate = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 24, "sailors chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectTarget { target, .. }
                if target == "pay_optional_cost:skip_optional_cost" =>
            {
                saw_pay_gate = true;
                game.select_option(if pay { 1 } else { 0 });
            }
            Choice::SelectCard {
                zone,
                count,
                filtered_indices,
                ..
            } if zone == "stage" && count == 2 => {
                // Cost wait-2 selection: Yoshiko + Mari by identity.
                let stage = game.state.player1.stage.stage;
                let mut positions = Vec::new();
                for want in [yoshi, mari] {
                    let pos = match &filtered_indices {
                        Some(fi) => fi
                            .iter()
                            .position(|&slot| stage.get(slot) == Some(&want))
                            .expect("cost pick among stage options"),
                        None => stage
                            .iter()
                            .position(|&c| c == want)
                            .expect("cost pick on stage"),
                    };
                    positions.push(pos);
                }
                game.select_indices(&positions);
            }
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "stage" => {
                // Activation member choice.
                match activate_no {
                    Some(no) => {
                        let want = by_no(no);
                        let stage = game.state.player1.stage.stage;
                        let pos = match &filtered_indices {
                            Some(fi) => fi
                                .iter()
                                .position(|&slot| stage.get(slot) == Some(&want))
                                .expect("activation pick among stage options"),
                            None => stage
                                .iter()
                                .position(|&c| c == want)
                                .expect("activation pick on stage"),
                        };
                        game.select_indices(&[pos]);
                    }
                    None => game.select_indices(&[]),
                }
            }
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "looked_at" => {
                // Yoshiko's activated Debut look (Q362: look scales per
                // other GK member, the take stays 1): pick the seeded GK
                // deck-top card by identity instead of blind first-N.
                let pool = game.state.looked_at_cards.clone();
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&li| pool.get(li) == Some(&gk_top))
                        .expect("GK top among take options"),
                    None => pool
                        .iter()
                        .position(|&c| c == gk_top)
                        .expect("GK top in looked pool"),
                };
                game.select_indices(&[pos]);
            }
            Choice::SelectCard { count, .. } => {
                let picks: Vec<usize> = (0..count.max(1)).collect();
                game.select_indices(&picks);
            }
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectPosition { .. } => game.select_option(0),
            other => panic!("unexpected prompt in sailors chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    Staged {
        live,
        yoshi,
        mari,
        riko,
        gk_top,
        saw_pay_gate,
    }
}

fn waited(game: &TestGame, id: i16) -> bool {
    game.state.mods.get_orientation_modifier(id) == Some("wait")
}

#[test]
fn new_romantic_sailors_pb2_042_pay_waits_two_and_activates_yoshiko() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_fire(&mut game, true, Some(YOSHIKO), 0);

    assert!(s.saw_pay_gate, "optional wait-cost gate must be offered");
    assert_eq!(
        game.state.mods.get_score_modifier(s.live),
        1,
        "paying the cost grants +1 score"
    );
    assert!(waited(&game, s.yoshi), "Yoshiko waited by the cost");
    assert!(waited(&game, s.mari), "Mari waited by the cost");
    assert!(!waited(&game, s.riko), "Riko not part of the cost");
    assert!(
        game.state.player1.hand.cards.contains(&s.gk_top),
        "activated Yoshiko debut look takes the GK deck-top card"
    );
}

#[test]
fn new_romantic_sailors_pb2_042_activate_mari_obeys_her_condition() {
    let mut game = TestGame::new(load_real_database());
    // Own hand 1 (seed) < opponent hand 2 -> Mari's debut condition
    // (hand fewer) holds, so her heart02 gain fires.
    let s = setup_fire(&mut game, true, Some(MARI), 2);

    assert_eq!(game.state.mods.get_score_modifier(s.live), 1, "score leg paid");
    assert_eq!(
        game.state.mods.get_heart_modifier(s.mari, HeartColor::Heart02),
        2,
        "activated Mari debut grants heart02 x2 (hand-fewer leg)"
    );
}

#[test]
fn new_romantic_sailors_pb2_042_activate_mari_condition_false_fizzles() {
    let mut game = TestGame::new(load_real_database());
    // Mari's debut condition: success zone fewer OR hand fewer.
    // Own hand = 1 seed vs opponent 0 (NOT fewer); success zones
    // equal -> her activated debut fizzles.
    let s = setup_fire(&mut game, true, Some(MARI), 0);

    assert_eq!(game.state.mods.get_score_modifier(s.live), 1, "score leg paid");
    assert_eq!(
        game.state.mods.get_heart_modifier(s.mari, HeartColor::Heart02),
        0,
        "activated ability's own condition false -> no heart gain"
    );
}

#[test]
fn new_romantic_sailors_pb2_042_skip_activation_keeps_score_only() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_fire(&mut game, true, None, 2);

    assert_eq!(
        game.state.mods.get_score_modifier(s.live),
        1,
        "score from the paid cost stands"
    );
    assert!(waited(&game, s.yoshi) && waited(&game, s.mari), "cost waits applied");
    assert_eq!(
        game.state.mods.get_heart_modifier(s.mari, HeartColor::Heart02),
        0,
        "skipping the activation choice fires no Debut ability"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&s.gk_top),
        "Yoshiko debut never fired"
    );
}

#[test]
fn new_romantic_sailors_pb2_042_activate_costed_debut_pays_its_cost() {
    // Yoshiko pb2-024's Debut carries an OPTIONAL discard-1-hand cost.
    // Activating it through Sailors must pay that cost (parenthetical:
    // コストを持つ場合、支払って発動させる).
    const YOSHIKO_COSTED: &str = "PL!S-pb2-024-N";
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    let yoshi = game.new_id(YOSHIKO_COSTED);
    let mari = game.new_id(MARI);
    let riko = game.new_id(RIKO);
    game.assert_card_identity(yoshi, YOSHIKO_COSTED);
    game.assert_card_identity(mari, MARI);
    game.assert_card_identity(riko, RIKO);
    game.add_to_stage(MemberArea::LeftSide, yoshi);
    game.add_to_stage(MemberArea::Center, mari);
    game.add_to_stage(MemberArea::RightSide, riko);
    let seed = game.new_id(SEED);
    game.state.player1.hand.cards.push(seed);
    let gk_top = game.new_id(GK_TOP);
    game.state.player1.main_deck.cards[1] = gk_top;

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");

    let mut guard = 0;
    let mut saw_cost_prompt = false;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 24, "costed-activation chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectTarget { target, .. }
                if target == "pay_optional_cost:skip_optional_cost" =>
            {
                game.select_option(1);
            }
            Choice::SelectCard {
                zone,
                count,
                filtered_indices,
                ..
            } if zone == "stage" && count == 2 => {
                let stage = game.state.player1.stage.stage;
                let mut positions = Vec::new();
                for want in [yoshi, mari] {
                    let pos = match &filtered_indices {
                        Some(fi) => fi
                            .iter()
                            .position(|&slot| stage.get(slot) == Some(&want))
                            .expect("cost pick among stage options"),
                        None => stage
                            .iter()
                            .position(|&c| c == want)
                            .expect("cost pick on stage"),
                    };
                    positions.push(pos);
                }
                game.select_indices(&positions);
            }
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "stage" => {
                let stage = game.state.player1.stage.stage;
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&slot| stage.get(slot) == Some(&yoshi))
                        .expect("Yoshiko among activation options"),
                    None => stage
                        .iter()
                        .position(|&c| c == yoshi)
                        .expect("Yoshiko on stage"),
                };
                game.select_indices(&[pos]);
            }
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "hand" => {
                saw_cost_prompt = true;
                let hand = game.state.player1.hand.cards.clone();
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&hi| hand.get(hi) == Some(&seed))
                        .expect("seed among her cost options"),
                    None => hand
                        .iter()
                        .position(|&c| c == seed)
                        .expect("seed in hand"),
                };
                game.select_indices(&[pos]);
            }
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "looked_at" => {
                let pool = game.state.looked_at_cards.clone();
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&li| pool.get(li) == Some(&gk_top))
                        .expect("GK top among take options"),
                    None => pool
                        .iter()
                        .position(|&c| c == gk_top)
                        .expect("GK top in looked pool"),
                };
                game.select_indices(&[pos]);
            }
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectPosition { .. } => game.select_option(0),
            other => panic!("unexpected prompt in costed-activation chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        1,
        "Sailors score leg paid"
    );
    assert!(saw_cost_prompt, "activated Debut's own cost was prompted");
    assert!(
        game.state.player1.waitroom.cards.contains(&seed),
        "activated Debut's discard cost was paid"
    );
    assert!(
        game.state.player1.hand.cards.contains(&gk_top),
        "activated Debut look took the GK card"
    );
}

#[test]
fn new_romantic_sailors_pb2_042_decline_cost_no_score_no_waits() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_fire(&mut game, false, Some(YOSHIKO), 0);

    assert!(s.saw_pay_gate, "gate offered before decline");
    assert_eq!(
        game.state.mods.get_score_modifier(s.live),
        0,
        "declined cost — no score"
    );
    assert!(
        !waited(&game, s.yoshi) && !waited(&game, s.mari) && !waited(&game, s.riko),
        "declined: nobody waited"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&s.gk_top),
        "no activation on decline"
    );
}
