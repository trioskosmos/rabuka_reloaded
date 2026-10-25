//! PL!S-cl1-011-CL 想いよひとつになれ — ライブ成功時, a two-clause gate on the stage
//! before taking an 『Aqours』 member from the revealed cards.
//!
//! {{live_success.png|ライブ成功時}}自分のステージに『Aqours』のメンバーが3人以上おり、かつ、
//! それらのメンバーが同じ色のハートを持つ場合、エールにより公開された自分のカードの中から、
//! その色のハートを持つ『Aqours』のメンバーカード1枚を手札に加える。
//!
//! The gate is a COMPOUND of two clauses, and the two negatives are what make the
//! pair meaningful:
//!
//! | board | expected |
//! |---|---|
//! | 3 Aqours members sharing heart02 | fires, one Aqours member to hand |
//! | 2 Aqours members sharing heart02 | nothing (count clause fails) |
//! | 3 Aqours members with NO shared colour | nothing (colour clause fails) |
//!
//! Without the third board, an implementation that dropped 「同じ色のハートを持つ」
//! passes both others: any 3 Aqours members would satisfy it.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!S-cl1-011-CL";
/// Three Aqours members that all carry heart02 — the shared colour.
const SHARED_A: &str = "PL!S-PR-013-PR"; // heart02:2, heart04:1, heart05:1
const SHARED_B: &str = "PL!S-PR-014-PR"; // heart02:2, heart04:2, heart05:2
const SHARED_C: &str = "PL!S-PR-015-PR"; // heart02:1, heart04:1
/// An Aqours MEMBER revealed by the yell — the retrieval target. (The ability
/// filters `card_type: member_card`, so a live here would be correctly excluded.)
const REVEALED: &str = "PL!S-PR-016-PR";
/// A member with NO heart02 (heart03 only) — for the no-shared-colour board.
const NO_HEART02: &str = "PL!-PR-001-PR"; // heart03:2
const FILLER: &str = "PL!-sd1-010-SD";

fn card_no_of(game: &TestGame, id: i16) -> String {
    game.db.get_card(id).unwrap().card_no.to_string()
}

fn setup(game: &mut TestGame, members: &[&str], revealed: &[i16]) -> i16 {
    let live = game.id(LIVE);
    let filler = game.new_id(FILLER);
    for _ in 0..8 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage = [-1, -1, -1];
    for (slot, card_no) in members.iter().enumerate().take(3) {
        let id = game.id(card_no);
        game.state.player1.stage.stage[slot] = id;
    }
    game.state.player1.success_live_card_zone.cards.push(live);
    game.state.revealed_cards.clear();
    game.state.revealed_cards.extend_from_slice(revealed);
    live
}

fn fire(game: &mut TestGame, live: i16) {
    let card = game.state.card_database.get_card(live).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ成功時"))
        .expect("PL!S-cl1-011-CL should have a ライブ成功時 ability");
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        AbilityTrigger::LiveSuccess,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(live),
        None,
        None,
    );
    game.state.process_pending_auto_abilities(&pid);
}

/// KNOWN GAP — expected fail, kept as an executable record of the defect.
///
/// The second compound clause 「それらのメンバーが同じ色のハートを持つ場合」 has no
/// condition type in the corpus: the parser emits it as a `card_count_condition`
/// with `count: 1, operator: "=", comparison_type: "equality", location: "stage"`,
/// which the engine evaluates as "the stage holds exactly ONE member card". With
/// three members staged the gate therefore ALWAYS fails, and this card's
/// ライブ成功時 can never fire.
///
/// Closing it needs a real condition shape end to end:
///   1. parser: a `stage_members_share_heart_colour` condition (count N, group
///      filter, stage) — 「N人以上が、共通する1色のハートを持つ」;
///   2. `Condition` variant + `cards/generate_condition_decoder.py` +
///      regeneration of `condition_decoder_gen.rs`;
///   3. an evaluator: intersect the base-heart colour sets of the matching stage
///      members and test the intersection is non-empty.
/// None of that exists yet, so the test is ignored rather than deleted — when the
/// condition type lands, remove `#[ignore]` and this becomes the positive pin.
#[test]
fn cl1_011_three_aqours_sharing_a_colour_take_one_aqours_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let target = game.id(REVEALED);
    let live = setup(&mut game, &[SHARED_A, SHARED_B, SHARED_C], &[target]);

    fire(&mut game, live);

    // One matching candidate is auto-resolved by the engine (no prompt), so the
    // strict drain no-ops on an empty queue and answers the prompt if one exists.
    game.drain_choices_strict(&["SelectCard"], &[0]);
    game.state.process_pending_auto_abilities("player1");

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert!(
        hand.contains(&target),
        "the revealed Aqours member goes to hand, hand={:?}",
        hand.iter().map(|&c| card_no_of(&game, c)).collect::<Vec<_>>()
    );
}

#[test]
fn cl1_011_two_aqours_members_do_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let target = game.id(REVEALED);
    let live = setup(&mut game, &[SHARED_A, SHARED_B], &[target]);

    fire(&mut game, live);

    assert!(
        !game.has_pending_choice(),
        "only 2 Aqours members — 「3人以上」 fails, no selection may be offered"
    );
    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert!(!hand.contains(&target), "nothing may be retrieved");
}

/// Three Aqours members whose hearts share NO colour: the 「同じ色のハートを持つ」
/// clause must block the ability even though the count clause is satisfied.
#[test]
fn cl1_011_three_aqours_without_a_shared_colour_do_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let target = game.id(REVEALED);
    // SHARED_A and SHARED_B share heart02; NO_HEART02 (heart03 only) breaks the
    // shared-colour property for the trio.
    let live = setup(&mut game, &[SHARED_A, SHARED_B, NO_HEART02], &[target]);

    fire(&mut game, live);

    assert!(
        !game.has_pending_choice(),
        "3 Aqours members with no colour common to ALL of them fail 「同じ色のハートを \
         持つ」 — a count-only implementation would offer the selection here"
    );
    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert!(!hand.contains(&target), "nothing may be retrieved");
}

/// The retrieved card must be an 『Aqours』 member: a non-Aqours card among the
/// revealed is not a candidate. Two Aqours members are revealed so the engine has
/// to prompt (a single candidate is auto-resolved and would not expose the
/// candidate count); the non-Aqours card must not be in the offered set.
#[test]
fn cl1_011_non_aqours_revealed_cards_are_not_candidates() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let aqours = game.id(REVEALED);
    let aqours2 = game.id(SHARED_C);
    let non = game.id(FILLER);
    // Non-Aqours first: a dropped group filter would offer it as a candidate.
    let live = setup(
        &mut game,
        &[SHARED_A, SHARED_B, SHARED_C],
        &[non, aqours, aqours2],
    );

    fire(&mut game, live);

    assert!(
        game.has_pending_choice(),
        "two Aqours members are revealed — the engine must prompt"
    );
    assert_eq!(
        game.pending_choice_option_count(),
        Some(2),
        "only the two Aqours members are candidates — a dropped group filter would \
         offer the non-Aqours card too"
    );
    game.select_indices(&[0]);
    game.state.process_pending_auto_abilities("player1");

    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert!(
        !hand.contains(&non),
        "the non-Aqours card must not be taken, hand={:?}",
        hand.iter().map(|&c| card_no_of(&game, c)).collect::<Vec<_>>()
    );
    let revealed: Vec<i16> = game.state.revealed_cards.iter().copied().collect();
    assert!(
        revealed.contains(&non),
        "the non-Aqours card stays revealed"
    );
}

// Keep the MemberArea import meaningful if a future variant stages by area.
#[allow(dead_code)]
fn _area_marker(_: MemberArea) {}
