//! 桜内梨子 `PL!S-pb2-011-P＋` ab#1 (登場, idx 602 — PBLS02 QA):
//! wait 1 opponent member with FEWER (printed) blades than Riko.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const RIKO: &str = "PL!S-pb2-011-P＋"; // printed blade 4
const BLADE3: &str = "PL!S-PR-020-PR"; // Mari, blade 3 (eligible)
const BLADE1: &str = "PL!S-PR-015-PR"; // Kanan, blade 1 (eligible)
const BLADE4: &str = "PL!S-PR-037-PR"; // Kanan, blade 4 (boundary: not fewer)
const BLADE6: &str = "PL!S-PR-014-PR"; // Riko-PR, blade 6 (more)

fn waited(game: &TestGame, ids: &[i16]) -> Vec<bool> {
    ids.iter()
        .map(|&id| game.state.mods.get_orientation_modifier(id) == Some("wait"))
        .collect()
}

/// Stage Riko (p1 center) + the given opponent members (left/center/
/// right in order), fire Debut, and answer prompts by picking
/// `want` (by identity) when a choice is offered. Returns the staged
/// opponent ids and whether a target prompt appeared.
fn setup_fire(
    game: &mut TestGame,
    opp_nos: &[&str],
    want_no: Option<&str>,
) -> (Vec<i16>, bool, Option<usize>) {
    fill_decks_default(game);
    let riko = game.id(RIKO);
    game.assert_card_identity(riko, RIKO);
    assert_eq!(
        game.db.get_card(riko).map(|c| c.blade),
        Some(4),
        "precondition: Riko printed blade 4"
    );
    game.add_to_stage(MemberArea::Center, riko);
    let areas = [
        MemberArea::LeftSide,
        MemberArea::Center,
        MemberArea::RightSide,
    ];
    let mut opp = Vec::new();
    for (i, no) in opp_nos.iter().enumerate() {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.state.player2.stage.set_area(areas[i], id);
        opp.push(id);
    }
    let want_id = want_no.map(|no| {
        opp.iter()
            .copied()
            .zip(opp_nos.iter())
            .find(|(_, n)| **n == no)
            .map(|(id, _)| id)
            .expect("want member must be staged")
    });

    fire_trigger(game, riko, AbilityTrigger::Debut, "登場");

    let mut saw_prompt = false;
    let mut options: Option<usize> = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "debut wait chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "stage" => {
                saw_prompt = true;
                if options.is_none() {
                    options = game.pending_choice_option_count();
                }
                let want = want_id.expect("a choice was offered but no want given");
                let stage2 = game.state.player2.stage.stage;
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&slot| stage2.get(slot) == Some(&want))
                        .expect("want member must be among wait options"),
                    None => stage2
                        .iter()
                        .position(|&c| c == want)
                        .expect("want member on opponent stage"),
                };
                game.select_indices(&[pos]);
            }
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectPosition { .. } => game.select_option(0),
            other => panic!("unexpected prompt in Riko debut chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (opp, saw_prompt, options)
}

#[test]
fn riko_pb2_011_single_fewer_blade_member_waited_boundary_excluded() {
    let mut game = TestGame::new(load_real_database());
    // blade3 eligible; blade4 == Riko's (not fewer) and blade6 above.
    let (opp, saw, _options) = setup_fire(&mut game, &[BLADE3, BLADE4, BLADE6], Some(BLADE3));

    assert!(
        !saw,
        "single eligible target resolves without a choice prompt"
    );
    assert_eq!(
        waited(&game, &opp),
        vec![true, false, false],
        "only the fewer-blade member is waited (4 == hers is not fewer)"
    );
}

#[test]
fn riko_pb2_011_choice_among_eligible_picks_by_identity() {
    let mut game = TestGame::new(load_real_database());
    let (opp, saw, options) =
        setup_fire(&mut game, &[BLADE1, BLADE4, BLADE3], Some(BLADE3));

    assert!(saw, "two eligible members -> a choice must be offered");
    assert_eq!(
        options,
        Some(2),
        "only the two fewer-blade members are offered (blade-4 boundary excluded)"
    );
    assert_eq!(
        waited(&game, &opp),
        vec![false, false, true],
        "the chosen blade-3 member is waited, the other eligible stays active"
    );
}

#[test]
fn riko_pb2_011_own_stage_fewer_blade_member_not_waited() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let riko = game.id(RIKO);
    game.assert_card_identity(riko, RIKO);
    game.add_to_stage(MemberArea::Center, riko);
    // Own blade-1 member: fewer blades than Riko, but on YOUR stage —
    // the clause targets the opponent's stage only.
    let own = game.new_id(BLADE1);
    game.assert_card_identity(own, BLADE1);
    game.add_to_stage(MemberArea::LeftSide, own);
    let opp = game.new_id(BLADE3);
    game.assert_card_identity(opp, BLADE3);
    game.state.player2.stage.set_area(MemberArea::LeftSide, opp);
    fire_trigger(&mut game, riko, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        waited(&game, &[opp]),
        vec![true],
        "opponent blade-3 member waited"
    );
    assert!(
        game.state.mods.get_orientation_modifier(own) != Some("wait"),
        "own fewer-blade member untouched (target is opponent stage)"
    );
}

#[test]
fn riko_pb2_011_blade_comparison_uses_printed_values() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let riko = game.id(RIKO);
    game.assert_card_identity(riko, RIKO);
    game.add_to_stage(MemberArea::Center, riko);
    // Opponent blade-3 member with a +2 blade modifier (effective 5):
    // the clause compares PRINTED blades (original_value), so she is
    // still fewer than Riko's printed 4 and gets waited.
    let opp = game.new_id(BLADE3);
    game.assert_card_identity(opp, BLADE3);
    game.state.player2.stage.set_area(MemberArea::LeftSide, opp);
    game.state.mods.add_blade_modifier(opp, 2);
    fire_trigger(&mut game, riko, AbilityTrigger::Debut, "登場");
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        waited(&game, &[opp]),
        vec![true],
        "printed 3 < printed 4 -> waited despite effective 5"
    );
}

#[test]
fn riko_pb2_011_no_fewer_blade_member_waits_nothing() {
    let mut game = TestGame::new(load_real_database());
    let (opp, saw, _options) = setup_fire(&mut game, &[BLADE4, BLADE6], None);

    assert!(!saw, "no opponent member with fewer blades -> no prompt");
    assert_eq!(
        waited(&game, &opp),
        vec![false, false],
        "nothing waited when no blade count is below Riko's 4"
    );
}
