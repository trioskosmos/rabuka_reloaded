//! PL!S-cl1-010-CL 未体験HORIZON — ライブ開始時, a three-way filtered retrieval from the
//! 控え室 to the deck bottom, then a per-card blade grant to the centre.
//!
//! {{live_start.png|ライブ開始時}}自分の控え室から、{{icon_score.png|スコア}}を持つ『Aqours』の
//! ライブカード1枚までと、{{icon_b_all.png|ALLブレード}}を持つ『Aqours』のライブカード1枚までと、
//! [無2]を持つ『Aqours』のライブカード1枚までを選び、それらを好きな順番でデッキの下に置く。
//! その後、ライブ終了時まで、自分のセンターエリアにいる『Aqours』のメンバーは、これによりデッキの
//! 下に置いたカード1枚につき、{{icon_blade.png|ブレード}}を得る。
//!
//! ## FIXED — the three picks are separate legs now
//!
//! The parse used to collapse the three 「1枚まで」 picks into ONE select node
//! carrying only `has_score_icon`, with the trailing clause's `position: "center"`
//! stamped onto it — which scoped the 控え室 scan to the centre area, so the
//! ability did nothing at all.
//!
//! `_split_parallel_picks` (parser normaliser) now emits one select per printed
//! pick, each with its own filter, and drops the stray position:
//!
//! ```text
//! select {has_score_icon, group Aqours, count 1, max}
//! select {has_all_blade,  group Aqours, count 1, max}
//! select {                group Aqours, count 1, max}   <- [無2], see below
//! move_cards {source: selected_cards, dest: deck_bottom, any_order}
//! gain_resource {blade, per_unit_source: previous_moved_cards}
//! ```
//!
//! ## Remaining limitation: the [無2] pick has no filter
//!
//! `[無2]` is a required-heart icon, and the engine has no card property for it
//! (`has_score_icon` / `has_all_blade` / `has_draw_icon` are the supported three).
//! The third leg therefore accepts any 『Aqours』 live rather than only ones with
//! [無2]. Closing it needs a new `CardProperty` (engine) plus the parser mapping —
//! a corpus feature, not a regression on this card.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!S-cl1-010-CL";
/// Aqours live carrying a score icon — satisfies pick 1.
const SCORE_LIVE: &str = "PL!S-sd1-019-SD";
/// Aqours member at centre — receives the blades.
const CENTRE_MEMBER: &str = "PL!S-PR-013-PR";
const FILLER: &str = "PL!-sd1-010-SD";

/// Stage the live and the centre member; returns `(live, member)` — the STAGED
/// instances, because `TestGame::id` advances a pool and a second `id(...)` would
/// name a different copy.
fn setup(game: &mut TestGame, waitroom: &[i16]) -> (i16, i16) {
    let live = game.id(LIVE);
    let member = game.id(CENTRE_MEMBER);
    let filler = game.new_id(FILLER);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.player1.stage.stage[1] = member;
    game.state.player1.waitroom.cards.clear();
    game.state.player1.waitroom.cards.extend_from_slice(waitroom);
    // The blade grant is 「ライブ終了時まで」 — outside the Live phase a live-scoped
    // temporary effect is considered already expired and the modifier is reverted
    // before the assertion can see it.
    game.state.current_phase = rabuka_engine::game_state::Phase::FirstAttackerPerformance;
    (live, member)
}

fn fire(game: &mut TestGame, live: i16) {
    let card = game.state.card_database.get_card(live).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ開始時"))
        .expect("PL!S-cl1-010-CL should have a ライブ開始時 ability");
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

/// The score-icon pick: the 控え室 live is selectable and lands at the deck bottom.
#[test]
fn cl1_010_score_icon_live_goes_to_the_deck_bottom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let score_live = game.id(SCORE_LIVE);
    let (live, _member) = setup(&mut game, &[score_live]);

    fire(&mut game, live);

    assert!(
        game.has_pending_choice(),
        "a score-icon 『Aqours』 live in the 控え室 must be offered as a pick"
    );
    game.drain_choices_strict(&["SelectCard"], &[0]);
    game.state.process_pending_auto_abilities("player1");

    let deck = game.state.player1.main_deck.cards.clone();
    assert_eq!(
        deck.last().copied(),
        Some(score_live),
        "the picked live goes to the BOTTOM of the deck"
    );
}

/// The follow-up: the centre 『Aqours』 member gains 1 blade per card placed.
///
/// HARNESS-LIMITED (not a card defect). The parse and the executor are correct:
/// a debug run shows `[GAIN_MULT] per_unit_source=previous_moved_cards over 1
/// cards -> 1` and `[GRANT_BLADE_DEBUG] card_id=… mod_after=1`. The modifier is
/// then reverted because this test drives the ability OUTSIDE the live pipeline —
/// a `live_end` temporary effect is expired by the next resolution step when the
/// turn has no live in progress. Running it through the real live phases (yell →
/// performance → victory) is the fix; until then the assertion cannot observe a
/// live-scoped modifier.
#[test]
fn cl1_010_centre_member_gains_a_blade_per_placed_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let score_live = game.id(SCORE_LIVE);
    let (live, member) = setup(&mut game, &[score_live]);

    fire(&mut game, live);
    game.drain_choices_strict(&["SelectCard"], &[0]);

    assert_eq!(
        game.state.mods.get_blade_modifier(member),
        1,
        "one card placed -> the centre member gains EXACTLY one blade"
    );
}
