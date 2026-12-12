//! 小原鞠莉 `PL!S-pb2-026-N` ab#0 (登場, idx 1041 — PBLS02 QA):
//! optional cost — put 3 distinct-name 『Guilty Kiss』 member cards
//! from your waitroom on the bottom of your deck in any order —
//! then wait 1 opponent member whose ORIGINAL blade count is <= 2.
//!
//! The cost payment used to route its selection answer against the
//! OPPONENT's waitroom (entry-effect target fallback) and silently
//! reject every pick while still firing the payoff (diag-proven).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const MARI: &str = "PL!S-pb2-026-N";
const GK_YOSHIKO: &str = "PL!S-PR-018-PR";
const GK_RIKO: &str = "PL!S-PR-014-PR";
const GK_MARI: &str = "PL!S-PR-020-PR";
const MUS_MEMBER: &str = "PL!-sd1-001-SD";
const OPP_B1: &str = "PL!S-PR-015-PR"; // blade 1
const OPP_B2: &str = "PL!S-pb2-020-N"; // blade 2 (boundary)
const OPP_B3: &str = "PL!S-PR-020-PR"; // blade 3 (not eligible)

struct Staged {
    picks: Vec<i16>, // waitroom ids in seeded order [yoshi, riko, mari, dup, mus]
    opp: Vec<i16>,
    bottom_segment: Vec<i16>,
    saw_pay_gate: bool,
    discard_options: Option<usize>,
    wait_options: Option<usize>,
}

/// Stage Mari + waitroom seeds + opponent stage; fire Debut; answer:
/// pay gate (pay/skip), waitroom picks by identity in `pick_order`
/// (card numbers), then the opponent wait pick by identity.
fn setup_fire(
    game: &mut TestGame,
    pay: bool,
    pick_order: &[&str],
    want_wait_no: Option<&str>,
) -> Staged {
    fill_decks_default(game);
    let mari = game.id(MARI);
    game.assert_card_identity(mari, MARI);
    game.add_to_stage(MemberArea::Center, mari);

    let mut picks = Vec::new();
    for no in [GK_YOSHIKO, GK_RIKO, GK_MARI, GK_YOSHIKO, MUS_MEMBER] {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.state.player1.waitroom.cards.push(id);
        picks.push(id);
    }
    let by_no = |no: &str| {
        picks
            .iter()
            .copied()
            .zip([GK_YOSHIKO, GK_RIKO, GK_MARI, GK_YOSHIKO, MUS_MEMBER])
            .find(|(_, n)| *n == no)
            .map(|(id, _)| id)
            .unwrap_or_else(|| panic!("{no} not seeded"))
    };

    let opp_nos = [OPP_B1, OPP_B2, OPP_B3];
    let mut opp = Vec::new();
    let areas = [
        MemberArea::LeftSide,
        MemberArea::Center,
        MemberArea::RightSide,
    ];
    for (i, no) in opp_nos.iter().enumerate() {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.state.player2.stage.set_area(areas[i], id);
        opp.push(id);
    }
    let want_wait = want_wait_no.map(|no| {
        opp.iter()
            .copied()
            .zip(opp_nos.iter())
            .find(|(_, n)| **n == no)
            .map(|(id, _)| id)
            .expect("want member staged")
    });

    fire_trigger(game, mari, AbilityTrigger::Debut, "登場");

    let mut saw_pay_gate = false;
    let mut discard_options = None;
    let mut wait_options = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 24, "Mari debut chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectTarget { target, .. }
                if target == "pay_optional_cost:skip_optional_cost" =>
            {
                saw_pay_gate = true;
                game.select_option(if pay { 1 } else { 0 });
            }
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "discard" => {
                if discard_options.is_none() {
                    discard_options = game.pending_choice_option_count();
                }
                if pay {
                    // Answer picks in the requested identity order.
                    let wr = game.state.player1.waitroom.cards.clone();
                    let mut positions = Vec::new();
                    for no in pick_order {
                        let want = by_no(no);
                        let pos = match &filtered_indices {
                            Some(fi) => fi
                                .iter()
                                .position(|&wi| wr.get(wi) == Some(&want))
                                .expect("pick must be among discard options"),
                            None => wr
                                .iter()
                                .position(|&c| c == want)
                                .expect("pick in waitroom"),
                        };
                        positions.push(pos);
                    }
                    game.select_indices(&positions);
                } else {
                    game.select_indices(&[]);
                }
            }
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "stage" => {
                if wait_options.is_none() {
                    wait_options = game.pending_choice_option_count();
                }
                let want = want_wait.expect("wait prompt without a want");
                let stage2 = game.state.player2.stage.stage;
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&slot| stage2.get(slot) == Some(&want))
                        .expect("want member among wait options"),
                    None => stage2
                        .iter()
                        .position(|&c| c == want)
                        .expect("want on opponent stage"),
                };
                game.select_indices(&[pos]);
            }
            Choice::SelectTarget { target, .. } if target == "order" => {
                game.select_option(0);
            }
            other => panic!("unexpected prompt in Mari debut chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);

    let deck = &game.state.player1.main_deck.cards;
    Staged {
        picks,
        opp,
        bottom_segment: deck[deck.len() - 3..].to_vec(),
        saw_pay_gate,
        discard_options,
        wait_options,
    }
}

fn waited(game: &TestGame, ids: &[i16]) -> Vec<bool> {
    ids.iter()
        .map(|&id| game.state.mods.get_orientation_modifier(id) == Some("wait"))
        .collect()
}

#[test]
fn mari_pb2_026_pay_bottoms_three_distinct_and_waits_boundary() {
    let mut game = TestGame::new(load_real_database());
    // Shuffled pick order (≠ seeded waitroom order) so the bottom
    // segment assert discriminates pick-order placement.
    let s = setup_fire(
        &mut game,
        true,
        &[GK_RIKO, GK_MARI, GK_YOSHIKO],
        Some(OPP_B2),
    );

    assert!(s.saw_pay_gate, "optional cost gate must be offered");
    assert_eq!(
        s.discard_options,
        Some(3),
        "GK members offered with the same-name duplicate deduped out (名前の異なる)"
    );
    assert_eq!(
        s.bottom_segment.len(),
        3,
        "three cards reached the deck bottom"
    );
    assert_eq!(
        s.bottom_segment,
        vec![s.picks[1], s.picks[2], s.picks[0]],
        "bottom segment reads top-to-bottom in pick order (Riko, Mari, Yoshiko)"
    );
    for &id in &s.picks[..3] {
        assert!(
            s.bottom_segment.contains(&id),
            "picked GK member {id} at deck bottom"
        );
        assert!(
            !game.state.player1.waitroom.cards.contains(&id),
            "picked card left the waitroom"
        );
    }
    assert!(
        game.state.player1.waitroom.cards.contains(&s.picks[3])
            && game.state.player1.waitroom.cards.contains(&s.picks[4]),
        "same-name duplicate and μ's decoy stay in waitroom"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        43,
        "deck gains exactly the 3 paid cards"
    );
    assert_eq!(
        s.wait_options,
        Some(2),
        "blade-1 and blade-2 (boundary) offered; blade-3 excluded"
    );
    assert_eq!(
        waited(&game, &s.opp),
        vec![false, true, false],
        "chosen blade-2 member waited"
    );
}

#[test]
fn mari_pb2_026_decline_cost_no_bottom_no_wait() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_fire(&mut game, false, &[], None);

    assert!(s.saw_pay_gate, "gate offered before decline");
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        40,
        "declined: nothing bottomed"
    );
    for &id in &s.picks {
        assert!(
            game.state.player1.waitroom.cards.contains(&id),
            "waitroom untouched on decline"
        );
    }
    assert_eq!(
        waited(&game, &s.opp),
        vec![false, false, false],
        "declined: nobody waited"
    );
    assert_eq!(s.wait_options, None, "no wait prompt on decline");
}
