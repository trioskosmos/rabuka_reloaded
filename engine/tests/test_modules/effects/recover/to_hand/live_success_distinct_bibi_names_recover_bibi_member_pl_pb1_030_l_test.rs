//! `PL!-pb1-030-L` / `PL!-pb1-030-SRL` Cutie Panther ab#1 (ライブ成功時):
//! if two or more 『BiBi』 members with DIFFERENT names are on my stage, take
//! one 『BiBi』 member card from my waitroom to hand.
//!
//! The existing `b9_more_test.rs` only drives ab#0 (ライブ開始時 heart00
//! reduction), so ab#1 was never dispatched. Every test here walks a real
//! live from `LiveCardSetFirstAttacker` through `LiveVictoryDetermination` and
//! asserts the live actually reached the success zone before checking the
//! recovery.
//!
//! @covers PL!-pb1-030 trigger = ライブ成功時
use crate::helpers::*;
use rabuka_engine::game_state::Phase;

const LIVE: &str = "PL!-pb1-030-L";
const NICO: &str = "PL!-bp6-018-N"; // 矢澤にこ, BiBi, ability-free
const MAKI: &str = "PL!-bp4-015-N"; // 西木野真姫, BiBi, ability-free
const ELI: &str = "PL!-pb1-020-N"; // 絢瀬絵里, BiBi, ability-free
const RECOVER: &str = "PL!-bp3-015-N"; // 西木野真姫, BiBi, ability-free
const NON_BIBI: &str = "PL!SP-bp1-022-N"; // 鬼塚冬毬, 5yncri5e!, ability-free
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage `stage`, put `waitroom` in the waitroom, then play Cutie Panther
/// through a real live. The three BiBi members chosen by the positive fixture
/// provide exactly 4 heart03 + 4 heart06 + 11 total, which clears the live's
/// 2/4/7 requirement; every negative fixture is built to clear it too, so a
/// missing recovery is the condition failing rather than the live failing.
fn run(stage: [&str; 3], waitroom: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);

    let mut stage_ids = [-1i16; 3];
    for (slot, card_no) in stage.iter().enumerate() {
        let id = game.id(card_no);
        game.assert_card_identity(id, card_no);
        stage_ids[slot] = id;
    }
    game.state.player1.stage.stage = stage_ids;

    let waitroom_ids: Vec<i16> = waitroom
        .iter()
        .map(|card_no| {
            let id = game.id(card_no);
            game.assert_card_identity(id, card_no);
            id
        })
        .collect();
    game.state.player1.waitroom.cards.extend(waitroom_ids.iter().copied());

    game.state.player1.hand.cards.push(live);
    let filler = game.id(FILLER);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(10);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    // LiveSuccess resolves as the live closes; Active is one full turn later
    // and guarantees every live phase was traversed.
    game.advance_to_phase(Phase::Active);
    game.drain_choices_strict(&["SelectAutoAbility", "SelectCard"], &[0]);

    (game, live, waitroom_ids)
}

fn recovered(game: &TestGame, card: i16) -> bool {
    game.state.player1.hand.cards.contains(&card)
}

#[test]
fn two_distinct_bibi_names_recover_one_bibi_member() {
    let (game, live, waitroom) = run([NICO, MAKI, ELI], &[RECOVER, NON_BIBI]);

    assert!(
        game.state.player1.success_live_card_zone.cards.contains(&live),
        "the fixture live must SUCCEED — otherwise a missing recovery proves nothing"
    );
    assert!(
        recovered(&game, waitroom[0]),
        "two distinct BiBi names on stage -> one BiBi member from the waitroom"
    );
    assert!(
        !recovered(&game, waitroom[1]),
        "the non-BiBi waitroom card is not a legal recovery target"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&waitroom[1]),
        "the non-BiBi card stays in the waitroom"
    );
}

#[test]
fn one_bibi_name_does_not_recover() {
    let (game, live, waitroom) = run([NICO, NON_BIBI, NON_BIBI], &[RECOVER, NON_BIBI]);

    assert!(
        game.state.player1.success_live_card_zone.cards.contains(&live),
        "the live still succeeds with one BiBi member plus two high-heart non-BiBi members"
    );
    assert!(
        !recovered(&game, waitroom[0]),
        "one BiBi member is below the 「2人以上」 threshold"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&waitroom[0]),
        "the BiBi card stays in the waitroom"
    );
}

#[test]
fn two_copies_of_the_same_bibi_name_do_not_recover() {
    let (game, live, waitroom) = run([MAKI, MAKI, MAKI], &[RECOVER, NON_BIBI]);

    assert!(
        game.state.player1.success_live_card_zone.cards.contains(&live),
        "three copies of one BiBi member still provide enough hearts to succeed"
    );
    assert!(
        !recovered(&game, waitroom[0]),
        "「名前の異なる」 is load-bearing: three copies of 西木野真姫 are one name"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&waitroom[0]),
        "the BiBi card stays in the waitroom"
    );
}

#[test]
fn two_non_bibi_names_do_not_recover() {
    let (game, live, waitroom) = run([NON_BIBI, NON_BIBI, NON_BIBI], &[RECOVER, NON_BIBI]);

    assert!(
        game.state.player1.success_live_card_zone.cards.contains(&live),
        "three high-heart 5yncri5e! members succeed the live"
    );
    assert!(
        !recovered(&game, waitroom[0]),
        "distinct names are not enough — the two stage members must be 『BiBi』"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&waitroom[0]),
        "the BiBi card stays in the waitroom"
    );
}
