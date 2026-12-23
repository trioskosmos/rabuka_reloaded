//! 国木田花丸 `PL!S-pb2-007-PP` ab#0 (ライブ成功時, idx 596 — PBLS02 QA):
//! if every card revealed by your yell is 『Aqours』, you may deploy 1
//! revealed cost-≤2 『Aqours』 member card into an empty area.
//!
//! The source used to parse as selected_cards with no preceding
//! selection, so the clause silently no-opped (diag-proven); the gate
//! also lacked the all-revealed-Aqours (all_members) reading.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const HANA: &str = "PL!S-pb2-007-PP";
const CHEAP: &str = "PL!S-pb2-001-R"; // Aqours member, cost 2
const AQ_LIVE: &str = "PL!S-sd1-020-SD";
const RIKO: &str = "PL!S-pb2-002-R"; // Aqours member, cost 7 (too expensive)
const MUS_MEMBER: &str = "PL!-sd1-001-SD";

struct Staged {
    hana: i16,
    cheap: i16,
    cheap2: Option<i16>,
    others: Vec<i16>,
}

/// Reveal `cid` the way a real yell does: the card stays in a zone (the yell
/// resolution zone) while it is visible. Pushing a bare id into the reveal
/// buffer used to be answerable only through the test helper's silent
/// bypass of the engine's offered-action check.
fn reveal(game: &mut TestGame, cid: i16) {
    game.state.resolution_zone.cards.push(cid);
    game.state.push_revealed_card(
        cid,
        None,
        false,
        Some(0),
        rabuka_engine::game_state::RevealType::Yell,
    );
}

/// Stage Hanamaru at center (side areas optionally filled), seed the
/// revealed pool, fire the LiveSuccess trigger, and answer: revealed
/// prompt picks the cheap member by identity (or declines when
/// `accept` is false). Returns whether the revealed prompt appeared
/// and its option count.
fn setup_fire(
    game: &mut TestGame,
    include_cheap: bool,
    include_mus: bool,
    accept: bool,
    second_cheap: bool,
    fill_stage: bool,
) -> (Staged, bool, Option<usize>) {
    fill_decks_default(game);
    let hana = game.id(HANA);
    game.assert_card_identity(hana, HANA);
    game.add_to_stage(MemberArea::Center, hana);
    if fill_stage {
        let left = game.new_id(MUS_MEMBER);
        let right = game.new_id(MUS_MEMBER);
        game.add_to_stage(MemberArea::LeftSide, left);
        game.add_to_stage(MemberArea::RightSide, right);
    }

    let cheap = game.new_id(CHEAP);
    game.assert_card_identity(cheap, CHEAP);
    game.assert_card_in_group(cheap, "Aqours", "revealed cheap member");
    assert_eq!(
        game.db.get_card(cheap).and_then(|c| c.cost),
        Some(2),
        "precondition: cheap member really costs 2"
    );
    let mut others = Vec::new();
    let cheap2 = if second_cheap {
        let c2 = game.new_id(CHEAP);
        game.assert_card_identity(c2, CHEAP);
        Some(c2)
    } else {
        None
    };
    if include_cheap {
        reveal(game, cheap);
    }
    if let Some(c2) = cheap2 {
        reveal(game, c2);
    }
    let aq_live = game.new_id(AQ_LIVE);
    game.assert_card_in_group(aq_live, "Aqours", "revealed Aqours live");
    others.push(aq_live);
    reveal(game, aq_live);
    let riko = game.new_id(RIKO);
    game.assert_card_identity(riko, RIKO);
    others.push(riko);
    reveal(game, riko);
    if include_mus {
        let mus = game.new_id(MUS_MEMBER);
        game.assert_card_identity(mus, MUS_MEMBER);
        assert!(
            !rabuka_engine::ability::util::card_matches_group_str(&game.db, mus, Some("Aqours")),
            "precondition: breaker card is not Aqours"
        );
        others.push(mus);
        reveal(game, mus);
    }

    fire_trigger(game, hana, AbilityTrigger::LiveSuccess, "ライブ成功時");

    let mut saw_prompt = false;
    let mut options: Option<usize> = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "deploy chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "revealed_cards" => {
                saw_prompt = true;
                if options.is_none() {
                    options = game.pending_choice_option_count();
                }
                if accept {
                    let revealed = game.state.revealed_cards.clone();
                    let pos = match &filtered_indices {
                        Some(fi) => fi
                            .iter()
                            .position(|&ri| revealed.get(ri) == Some(&cheap))
                            .expect("cheap member must be among revealed options"),
                        None => revealed
                            .iter()
                            .position(|&c| c == cheap)
                            .expect("cheap member in revealed pool"),
                    };
                    game.select_indices(&[pos]);
                } else {
                    game.select_indices(&[]);
                }
            }
            Choice::SelectCard { .. } => {
                panic!("unexpected SelectCard prompt in Hanamaru deploy chain")
            }
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectPosition { .. } => game.select_option(0),
            other => panic!("unexpected prompt in Hanamaru deploy chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (
        Staged {
            hana,
            cheap,
            cheap2,
            others,
        },
        saw_prompt,
        options,
    )
}

#[test]
fn hanamaru_pb2_007_all_aqours_revealed_deploys_cheap_member_to_empty_area() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, options) = setup_fire(&mut game, true, false, true, false, false);

    assert!(saw, "revealed deploy prompt must appear when all revealed are Aqours");
    assert_eq!(
        options,
        Some(1),
        "only the cost<=2 member offered (live excluded by type, cost-7 member by cost)"
    );
    assert!(
        game.state.player1.stage.stage.contains(&s.cheap),
        "cheap member deployed onto the stage"
    );
    assert_eq!(
        game.state.player1.stage.stage[1], s.hana,
        "deployed into an EMPTY area (Hanamaru's center untouched)"
    );
    assert!(
        !game.state.revealed_cards.contains(&s.cheap),
        "deployed card left the revealed pool"
    );
    for &id in &s.others {
        assert!(
            game.state.revealed_cards.contains(&id),
            "undeployed revealed card {id} stays revealed"
        );
    }
}

#[test]
fn hanamaru_pb2_007_decline_leaves_everything_revealed() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, _options) = setup_fire(&mut game, true, false, false, false, false);

    assert!(saw, "optional deploy is offered before it can be declined");
    assert_eq!(
        game.state.player1.stage.stage,
        [-1, s.hana, -1],
        "declined: nothing deployed"
    );
    assert!(
        game.state.revealed_cards.contains(&s.cheap),
        "declined cheap member stays revealed"
    );
}

#[test]
fn hanamaru_pb2_007_non_aqours_revealed_breaks_the_gate() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, _options) = setup_fire(&mut game, true, true, true, false, false);

    assert!(
        !saw,
        "エールにより公開された自分のカードがすべて『Aqours』— one μ's card breaks the gate"
    );
    assert_eq!(
        game.state.player1.stage.stage,
        [-1, s.hana, -1],
        "nothing deployed"
    );
    assert!(
        game.state.revealed_cards.contains(&s.cheap),
        "cheap member stays revealed"
    );
}

#[test]
fn hanamaru_pb2_007_no_cost2_member_offered_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, _options) = setup_fire(&mut game, false, false, true, false, false);

    assert!(
        !saw,
        "no cost<=2 member among revealed -> no deploy prompt"
    );
    assert_eq!(
        game.state.player1.stage.stage,
        [-1, s.hana, -1],
        "nothing deployed"
    );
}

#[test]
fn hanamaru_pb2_007_two_cheap_candidates_deploys_exactly_one() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, options) = setup_fire(&mut game, true, false, true, true, false);
    let cheap2 = s.cheap2.expect("fixture: second cheap candidate seeded");

    assert!(saw, "revealed deploy prompt must appear");
    assert_eq!(
        options,
        Some(2),
        "both cost<=2 candidates offered (printed count is 1枚 — the CAP)"
    );
    let deployed = [s.cheap, cheap2]
        .iter()
        .filter(|&&id| game.state.player1.stage.stage.contains(&id))
        .count();
    assert_eq!(deployed, 1, "exactly one cheap member deployed (1枚 cap)");
    assert!(
        game.state.player1.stage.stage.contains(&s.cheap),
        "the answered candidate (cheap) is the one deployed"
    );
    assert!(
        game.state.revealed_cards.contains(&cheap2),
        "the unanswered candidate stays revealed"
    );
}

#[test]
fn hanamaru_pb2_007_full_stage_offers_no_deploy() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw, _options) = setup_fire(&mut game, true, false, true, false, true);

    assert!(
        !saw,
        "no empty area (空いているエリア) -> no deploy prompt"
    );
    assert!(
        !game.state.player1.stage.stage.contains(&s.cheap),
        "nothing deployed onto the full stage"
    );
    assert!(
        game.state.revealed_cards.contains(&s.cheap),
        "cheap member stays revealed"
    );
}
