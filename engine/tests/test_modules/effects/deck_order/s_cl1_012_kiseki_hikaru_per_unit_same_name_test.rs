//! PL!S-cl1-012-CL キセキヒカル — ライブ開始時, a per-unit same-name retrieval from the
//! 控え室 to the top of the deck.
//!
//! {{live_start.png|ライブ開始時}}自分の成功ライブカード置き場にある『Aqours』の各ライブカードに
//! つき、自分の控え室から、それぞれそのカードと同じカード名を持つライブカードを1枚まで選び、
//! それらを好きな順番でデッキの上に置く。
//!
//! ## FIXED — the name filter and the per-unit gate are carried now
//!
//! The parse used to drop three clauses. Two are closed:
//!
//! 1. **同じカード名** — the names are DYNAMIC (whatever sits in the success zone), so
//!    `name_fragments` cannot carry them. The parser now sets
//!    `same_name_from_success_zone: true` on the select and the engine derives the
//!    names at resolution time (`execute_select`), filtering the 控え室 pool to lives
//!    whose `name_key` matches a 『Aqours』 live in the success zone.
//! 2. **各ライブカードにつき (per unit)** — the same flag doubles as the gate: an EMPTY
//!    success zone means zero units, the pool is cleared and no prompt is issued.
//! 3. **1枚まで** — `max: true` now yields `allow_skip: true` in the prompt (engine
//!    fix in `execute_select`), so the retrieval can be declined.
//!
//! The engine prompts once for one card; the printed text is one selection PER
//! unit, so a multi-unit board still resolves one at a time rather than in a
//! single batch. That is a batching difference, not a rule difference.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!S-cl1-012-CL";
/// Success-zone unit — 未来の僕らは知ってるよ.
const UNIT_A: &str = "PL!S-sd1-019-SD";
/// Its same-name twin in the 控え室 — the intended retrieval.
const SAME_NAME_A: &str = "PL!S-sd1-019-SD";
/// A live whose name matches no unit — must never be a candidate.
const DECOY: &str = "PL!S-bp2-021-L";
const FILLER: &str = "PL!-sd1-010-SD";

fn card_no_of(game: &TestGame, id: i16) -> String {
    game.db.get_card(id).unwrap().card_no.to_string()
}

fn setup(game: &mut TestGame, success_units: &[i16], waitroom: &[i16]) -> i16 {
    let live = game.id(LIVE);
    let filler = game.new_id(FILLER);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player1.success_live_card_zone.cards.clear();
    game.state.player1.success_live_card_zone
        .cards
        .extend_from_slice(success_units);
    game.state.player1.waitroom.cards.clear();
    game.state.player1.waitroom.cards.extend_from_slice(waitroom);
    live
}

fn fire(game: &mut TestGame, live: i16) {
    let card = game.state.card_database.get_card(live).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ開始時"))
        .expect("PL!S-cl1-012-CL should have a ライブ開始時 ability");
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        AbilityTrigger::LiveStart,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(live),
        None,
        None,
    );
    game.state.process_pending_auto_abilities(&pid);
}

/// The working half: the 控え室 live matching the success-zone unit is retrieved to
/// the TOP of the deck (the destination is デッキの上, not the hand and not the
/// bottom).
#[test]
fn cl1_012_matching_live_is_retrieved_to_the_deck_top() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let unit = game.id(UNIT_A);
    let same = game.id(SAME_NAME_A);
    let decoy = game.id(DECOY);
    let live = setup(&mut game, &[unit], &[decoy, same]);

    fire(&mut game, live);

    assert!(
        game.has_pending_choice(),
        "a 『Aqours』 live in the success zone offers its retrieval"
    );
    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));
    // The pool is filtered to same-name candidates, so the only candidate is the
    // twin — index 0 of the filtered list.
    game.select_indices(&[0]);
    game.state.process_pending_auto_abilities("player1");

    let deck: Vec<i16> = game.state.player1.main_deck.cards.iter().copied().collect();
    assert_eq!(
        deck.first().copied(),
        Some(same),
        "the retrieved live goes to the TOP of the deck, deck_head={:?}",
        deck.iter().take(3).map(|&c| card_no_of(&game, c)).collect::<Vec<_>>()
    );
    assert_eq!(deck.len(), 11, "the card moved from the 控え室 into the deck");
}

/// The 同じカード名 filter: only a live whose `name_key` equals the success-zone
/// unit's is a candidate, so the decoy (whose name matches no unit) is not
/// offered even though it is an 『Aqours』 live in the 控え室.
///
/// This is the pin for `same_name_from_success_zone: true`. Without the flag the
/// pool is every 『Aqours』 live and this count becomes 2.
#[test]
fn cl1_012_only_same_name_lives_are_candidates() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let unit = game.id(UNIT_A);
    let same = game.id(SAME_NAME_A);
    let decoy = game.id(DECOY);
    let live = setup(&mut game, &[unit], &[decoy, same]);

    fire(&mut game, live);

    assert_eq!(
        game.pending_choice_option_count(),
        Some(1),
        "only the SAME-NAME live is a candidate; a dropped name filter offers the decoy too"
    );
}

/// Q312 — 「同じカード名」 is the printed NAME, not the card number. The ruling's
/// own example: success zone `PL!S-cl1-011-CL`, candidate `PL!S-bp3-021-L`, both
/// printing 想いよひとつになれ. The engine's `same_name_from_success_zone` filter
/// compares `name_key`, so the different print must be offered and retrievable.
#[test]
fn q312_a_same_name_live_with_a_different_card_number_is_selectable() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let unit = game.id("PL!S-cl1-011-CL");
    let same_name_other_print = game.id("PL!S-bp3-021-L");
    let decoy = game.id(DECOY);
    let live = setup(&mut game, &[unit], &[decoy, same_name_other_print]);

    game.assert_card_identity(unit, "PL!S-cl1-011-CL");
    game.assert_card_identity(same_name_other_print, "PL!S-bp3-021-L");
    assert_eq!(
        game.db.get_card(unit).map(|c| c.name_key.to_string()),
        game.db.get_card(same_name_other_print).map(|c| c.name_key.to_string()),
        "precondition: the two prints must share a card NAME and differ only by number"
    );

    fire(&mut game, live);

    assert_eq!(
        game.pending_choice_option_count(),
        Some(1),
        "Q312: the differently-numbered same-name print is the only candidate"
    );
    game.select_indices(&[0]);
    game.state.process_pending_auto_abilities("player1");

    let deck: Vec<i16> = game.state.player1.main_deck.cards.iter().copied().collect();
    assert_eq!(
        deck.first().copied(),
        Some(same_name_other_print),
        "retrieving by name must take the bp3 print, not care that the success-zone \
         unit is the cl1 print"
    );
}

/// EDGE: zero units gate the whole ability.
#[test]
fn cl1_012_empty_success_zone_does_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let same = game.id(SAME_NAME_A);
    let live = setup(&mut game, &[], &[same]);

    fire(&mut game, live);

    assert!(
        !game.has_pending_choice(),
        "no 『Aqours』 live in the success zone means no retrieval unit"
    );
}

/// EDGE: 「1枚まで」 is optional — the `max` flag reaches the prompt as
/// `allow_skip`.
#[test]
fn cl1_012_retrieval_can_be_declined() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let unit = game.id(UNIT_A);
    let same = game.id(SAME_NAME_A);
    let live = setup(&mut game, &[unit], &[same]);
    let waitroom_before: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();

    fire(&mut game, live);
    game.select_indices(&[]); // skip
    game.state.process_pending_auto_abilities("player1");

    let waitroom_after: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert_eq!(
        waitroom_after, waitroom_before,
        "declining 「1枚まで」 must leave the 控え室 untouched"
    );
}

/// EDGE: units exist but the 控え室 holds NO same-name live — nothing is offered
/// and nothing moves. An implementation that filters by name only when candidates
/// exist (or not at all) would still prompt here.
#[test]
fn cl1_012_units_without_matching_candidates_do_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let unit = game.id(UNIT_A);
    let stranger = game.id(DECOY); // a live whose name matches no unit
    let live = setup(&mut game, &[unit], &[stranger]);

    fire(&mut game, live);

    assert!(
        !game.has_pending_choice(),
        "the success-zone unit has no same-name twin in the 控え室 — no selection \
         may be offered"
    );
    let deck: Vec<i16> = game.state.player1.main_deck.cards.iter().copied().collect();
    assert_eq!(deck.len(), 10, "nothing may be moved into the deck");
    let waitroom: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert_eq!(
        waitroom,
        vec![stranger],
        "the stranger stays in the 控え室 untouched"
    );
}
