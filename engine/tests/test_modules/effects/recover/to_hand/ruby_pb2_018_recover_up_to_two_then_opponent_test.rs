//! 黒澤ルビィ `PL!S-pb2-018-P＋` ab#0 (登場, idx 610 — PBLS02 QA):
//! recover up to 2 『CYaRon！』 live cards from your waitroom to
//! hand; then the opponent recovers up to 2 live cards (any group)
//! from their waitroom to hand.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const RUBY: &str = "PL!S-pb2-018-P＋";
const CY1: &str = "PL!S-bp6-022-L"; // CYaRon! live
const CY2: &str = "PL!S-bp7-023-L"; // CYaRon! live
const MUS_LIVE: &str = "PL!-sd1-020-SD";
const OPP1: &str = "PL!-sd1-019-SD"; // μ's live (opponent leg: any group)
const OPP2: &str = "PL!-sd1-021-SD";

struct Staged {
    cy: Vec<i16>,
    mus: i16,
    cy_member: Option<i16>,
    opp: Vec<i16>,
    self_options: Option<usize>,
    opp_options: Option<usize>,
    self_candidates: Option<usize>,
    opp_candidates: Option<usize>,
    self_picker: Option<String>,
    opp_picker: Option<String>,
}

/// Ruby center; seed own waitroom with CYaRon! lives (+ μ's decoy),
/// opponent waitroom with lives; fire Debut. Each prompt is answered
/// by taking all offered candidates (or declining per leg when
/// `decline_self` / `decline_opp`). Picker identity is captured per
/// prompt.
fn setup_fire(
    game: &mut TestGame,
    own_cy: &[&str],
    opp_lives: &[&str],
    decline_self: bool,
    decline_opp: bool,
    cy_member_decoy: bool,
) -> Staged {
    fill_decks_default(game);
    let ruby = game.id(RUBY);
    game.assert_card_identity(ruby, RUBY);
    game.add_to_stage(MemberArea::Center, ruby);

    let mut cy = Vec::new();
    for no in own_cy {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.assert_card_in_group(id, "CYaRon！", "own seeded live is CYaRon!");
        game.state.player1.waitroom.cards.push(id);
        cy.push(id);
    }
    let mus = game.new_id(MUS_LIVE);
    game.assert_card_identity(mus, MUS_LIVE);
    game.state.player1.waitroom.cards.push(mus);
    let cy_member = if cy_member_decoy {
        let id = game.new_id("PL!S-PR-021-PR"); // CYaRon! MEMBER (not a live)
        game.assert_card_identity(id, "PL!S-PR-021-PR");
        game.assert_card_in_group(id, "CYaRon！", "member decoy is CYaRon!");
        game.state.player1.waitroom.cards.push(id);
        Some(id)
    } else {
        None
    };
    let mut opp = Vec::new();
    for no in opp_lives {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.state.player2.waitroom.cards.push(id);
        opp.push(id);
    }

    fire_trigger(game, ruby, AbilityTrigger::Debut, "登場");

    let mut self_options = None;
    let mut opp_options = None;
    let mut self_candidates = None;
    let mut opp_candidates = None;
    let mut self_picker = None;
    let mut opp_picker = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "recover chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                count,
                target_player_id,
                filtered_indices,
                ..
            } if zone == "discard" => {
                let picker = target_player_id.clone().unwrap_or_default();
                let is_opp_picker = picker == "opponent";
                let cand = filtered_indices.as_ref().map(|v| v.len());
                if is_opp_picker {
                    if opp_options.is_none() {
                        opp_options = Some(count);
                        opp_picker = Some(picker);
                        opp_candidates = cand;
                    }
                } else if self_options.is_none() {
                    self_options = Some(count);
                    self_picker = Some(picker);
                    self_candidates = cand;
                }
                let decline_this = if is_opp_picker {
                    decline_opp
                } else {
                    decline_self
                };
                if decline_this {
                    game.select_indices(&[]);
                } else {
                    let picks: Vec<usize> = (0..count.max(1)).collect();
                    game.select_indices(&picks);
                }
            }
            other => panic!("unexpected prompt in Ruby recover chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);

    Staged {
        cy,
        mus,
        cy_member,
        opp,
        self_options,
        opp_options,
        self_candidates,
        opp_candidates,
        self_picker,
        opp_picker,
    }
}

#[test]
fn ruby_pb2_018_recovers_two_cyaron_then_opponent_two_any_group() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_fire(&mut game, &[CY1, CY2], &[OPP1, OPP2], false, false, false);

    assert_eq!(
        s.self_picker.as_deref(),
        Some("self"),
        "first prompt is yours to answer"
    );
    assert_eq!(
        s.self_options,
        Some(2),
        "only the 2 CYaRon! lives offered (μ's decoy excluded by group filter)"
    );
    assert_eq!(
        s.opp_picker.as_deref(),
        Some("opponent"),
        "second prompt is the opponent's to answer"
    );
    assert_eq!(s.opp_options, Some(2), "both opponent lives offered (any group)");
    for &id in &s.cy {
        assert!(
            game.state.player1.hand.cards.contains(&id),
            "own CYaRon! live {id} recovered"
        );
    }
    assert!(
        game.state.player1.waitroom.cards.contains(&s.mus),
        "μ's live stays in your waitroom"
    );
    for &id in &s.opp {
        assert!(
            game.state.player2.hand.cards.contains(&id),
            "opponent live {id} recovered by the opponent"
        );
    }
}

#[test]
fn ruby_pb2_018_up_to_two_with_one_available_each() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_fire(&mut game, &[CY1], &[OPP1], false, false, false);

    assert_eq!(s.self_options, Some(1), "2枚まで — one available CYaRon! live");
    assert_eq!(s.opp_options, Some(1), "opponent likewise");
    assert!(
        game.state.player1.hand.cards.contains(&s.cy[0]),
        "own single CYaRon! live recovered"
    );
    assert!(
        game.state.player2.hand.cards.contains(&s.opp[0]),
        "opponent single live recovered"
    );
}

#[test]
fn ruby_pb2_018_decline_both_recovers_nothing() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_fire(&mut game, &[CY1, CY2], &[OPP1, OPP2], true, true, false);

    assert_eq!(s.self_options, Some(2), "own prompt offered before decline");
    assert_eq!(s.opp_options, Some(2), "opponent prompt offered before decline");
    for &id in &s.cy {
        assert!(
            game.state.player1.waitroom.cards.contains(&id),
            "declined: own live {id} stays in waitroom"
        );
    }
    for &id in &s.opp {
        assert!(
            game.state.player2.waitroom.cards.contains(&id),
            "declined: opponent live {id} stays in waitroom"
        );
    }
    assert_eq!(game.state.player1.hand.cards.len(), 0, "own hand empty");
    assert_eq!(game.state.player2.hand.cards.len(), 0, "opponent hand empty");
}

#[test]
fn ruby_pb2_018_cap_two_with_three_candidates_and_member_decoy() {
    let mut game = TestGame::new(load_real_database());
    // 3 CYaRon! lives own + CYaRon! member decoy; 3 lives opponent.
    let s = setup_fire(
        &mut game,
        &[CY1, CY2, "PL!S-pb1-019-L"],
        &[OPP1, OPP2, "PL!-sd1-018-SD"],
        false,
        false,
        true,
    );
    let member_decoy = s.cy_member.expect("fixture: member decoy seeded");

    assert_eq!(
        s.self_candidates,
        Some(3),
        "3 eligible CYaRon! lives offered (member decoy is not a live)"
    );
    assert_eq!(
        s.self_options,
        Some(2),
        "prompt take-count capped at 2 (2枚まで)"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        2,
        "2枚まで — own recover capped at 2"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.cy[2]),
        "third CYaRon! live stays in waitroom (cap)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&member_decoy),
        "CYaRon! MEMBER decoy never offered (live_card leg)"
    );
    // (Opponent prompt truncates its filtered list to the cap; the
    // outcome asserts below pin the cap itself.)
    assert_eq!(s.opp_options, Some(2), "opponent prompt take-count capped at 2");
    assert_eq!(
        game.state.player2.hand.cards.len(),
        2,
        "opponent capped at 2 as well"
    );
    assert!(
        game.state.player2.waitroom.cards.contains(&s.opp[2]),
        "third opponent live stays (cap)"
    );
}

#[test]
fn ruby_pb2_018_decline_self_still_lets_opponent_recover() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_fire(&mut game, &[CY1, CY2], &[OPP1, OPP2], true, false, false);

    assert_eq!(game.state.player1.hand.cards.len(), 0, "declined own leg");
    assert_eq!(
        game.state.player2.hand.cards.len(),
        2,
        "opponent leg is independent — still recovers 2"
    );
    for &id in &s.cy {
        assert!(
            game.state.player1.waitroom.cards.contains(&id),
            "own lives stay when declined"
        );
    }
}
