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
//! ## FIXED — the third leg carries the 「[無2]」 filter too
//!
//! `[無2]` is the colourless blade heart (`b_heart07`), and it now has a card
//! property of its own, `has_colourless_blade_heart`, with the parser mapping
//! behind it. The third leg therefore accepts only 『Aqours』 lives that print
//! it — `cl1_010_plain_aqours_live_satisfies_none_of_the_three_picks` is the
//! negative that fails if the filter is ever dropped again, and
//! `cl1_010_colourless_blade_heart_live_is_the_third_pick` is the positive.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!S-cl1-010-CL";
/// Aqours live carrying a score icon — satisfies pick 1.
const SCORE_LIVE: &str = "PL!S-sd1-019-SD";
/// Aqours live carrying an ALL-blade icon — satisfies pick 2.
const ALL_BLADE_LIVE: &str = "PL!S-bp2-020-L";
/// Aqours live printing the 「[無2]」 colourless blade heart (`b_heart07`) —
/// satisfies pick 3 and nothing else.
const COLOURLESS_LIVE: &str = "PL!S-bp7-022-L";
/// Aqours live with a ドロー icon and a colour blade heart: no score icon, no
/// ALL-blade icon, no 「[無2]」. Satisfies NONE of the three picks.
const PLAIN_LIVE: &str = "PL!S-bp2-019-L";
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
/// The blade grant is 「ライブ終了時まで」, i.e. a live-scoped temporary modifier.
/// `setup` puts the game into `FirstAttackerPerformance` so the live window is
/// open — outside a live phase such a modifier is expired by the next resolution
/// step and the assertion could never observe it. Inside the window it does:
/// `[GAIN_MULT] per_unit_source=previous_moved_cards over 1 cards -> 1` and
/// `[GRANT_BLADE_DEBUG] card_id=… mod_after=1`.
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

/// Pick 3 is 「[無2]を持つ『Aqours』のライブカード」 — the COLOURLESS blade heart
/// (`b_heart07`), not "any 『Aqours』 live".
///
/// `PL!S-bp2-019-L` (WATER BLUE NEW WORLD) is 『Aqours』 and is a live, but it prints
/// a ドロー icon and a colour blade heart: no score icon, no ALL-blade icon, no
/// 「[無2]」. It satisfies none of the three picks, so the ability must offer
/// NOTHING and leave it in the 控え室. Before the `has_colourless_blade_heart`
/// property existed the third leg carried no filter at all and took this card.
#[test]
fn cl1_010_plain_aqours_live_satisfies_none_of_the_three_picks() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let plain = game.id(PLAIN_LIVE);
    let (live, _member) = setup(&mut game, &[plain]);

    fire(&mut game, live);

    assert!(
        !game.has_pending_choice(),
        "a 『Aqours』 live with no score icon, no ALL-blade icon and no [無2] is not a \
         legal pick for any of the three legs — no prompt may appear"
    );
    let deck = game.state.player1.main_deck.cards.clone();
    assert!(
        !deck.contains(&plain),
        "nothing was picked, so nothing may reach the deck"
    );
    let waitroom: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert_eq!(waitroom, vec![plain], "the live stays in the 控え室");
}

/// The positive half of pick 3: a live that DOES print 「[無2]」 is offered and lands
/// at the deck bottom.
#[test]
fn cl1_010_colourless_blade_heart_live_is_the_third_pick() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let colourless = game.id(COLOURLESS_LIVE);
    let (live, _member) = setup(&mut game, &[colourless]);

    fire(&mut game, live);

    assert!(
        game.has_pending_choice(),
        "「[無2]を持つ『Aqours』のライブカード」 — this live is exactly that, so it must \
         be offered"
    );
    game.drain_choices_strict(&["SelectCard"], &[0]);
    game.state.process_pending_auto_abilities("player1");

    let deck = game.state.player1.main_deck.cards.clone();
    assert_eq!(
        deck.last().copied(),
        Some(colourless),
        "the picked live goes to the BOTTOM of the deck"
    );
}

/// Answer the ability's prompt sequence: exactly three `SelectCard` legs (pick the
/// first candidate of each), then the 「好きな順番で」 ordering prompts the
/// `placement_order: any_order` move raises — one per placed card, each asking for
/// the next slot.
///
/// Written as a fixed sequence rather than a drain loop: the COUNT and ORDER of the
/// prompts is part of what is being pinned here, so an extra prompt, a missing leg or
/// a reordered phase has to fail loudly instead of being answered with index 0.
fn answer_all(game: &mut TestGame) {
    for leg in 0..3 {
        assert_eq!(
            game.pending_choice_type().as_deref(),
            Some("SelectCard"),
            "leg {leg} of the three picks must be a SelectCard prompt, got {:?}",
            game.pending_choice_summary()
        );
        game.select_indices(&[0]);
    }
    // Three cards were placed; the ordering is asked once per slot except the last
    // (choosing the first two fixes the third), i.e. N-1 = 2 prompts.
    for slot in 0..2 {
        assert_eq!(
            game.pending_choice_type().as_deref(),
            Some("SelectTarget"),
            "「それらを好きな順番でデッキの下に置く」 must ask for slot {slot} of the \
             order, got {:?}",
            game.pending_choice_summary()
        );
        game.select_option(0);
    }
    assert!(
        !game.has_pending_choice(),
        "the ability is finished, got a further {:?}",
        game.pending_choice_summary()
    );
}

/// The three legs are DISJOINT: one live per printed pick, and each leg takes only
/// its own. Answering all three prompts must move exactly those three cards.
#[test]
fn cl1_010_each_leg_takes_only_its_own_icon() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let score_live = game.id(SCORE_LIVE);
    let all_blade_live = game.id(ALL_BLADE_LIVE);
    let colourless_live = game.id(COLOURLESS_LIVE);
    let plain = game.id(PLAIN_LIVE);
    let (live, _member) = setup(
        &mut game,
        &[plain, score_live, all_blade_live, colourless_live],
    );

    fire(&mut game, live);
    // Three legs -> three prompts. `plain` must never be among the candidates, so
    // each prompt's index 0 is a different icon live.
    answer_all(&mut game);
    game.state.process_pending_auto_abilities("player1");

    let deck = game.state.player1.main_deck.cards.clone();
    for picked in [score_live, all_blade_live, colourless_live] {
        assert!(
            deck.contains(&picked),
            "each icon live is picked by its own leg and lands in the deck"
        );
    }
    // 「それらを好きな順番でデッキの**下**に置く」 — all three at the BOTTOM, in a
    // block. `contains` alone passed while the ordering prompt inserted them at the
    // FRONT of the deck, so this pins the position, not just membership.
    let mut bottom: Vec<i16> = deck[deck.len() - 3..].to_vec();
    bottom.sort_unstable();
    let mut expected = vec![score_live, all_blade_live, colourless_live];
    expected.sort_unstable();
    assert_eq!(
        bottom, expected,
        "the three picked lives occupy the last three slots of the deck — under it, \
         not on top of it"
    );
    assert!(
        !deck.contains(&plain),
        "the live that satisfies no leg is still not a candidate"
    );
    let waitroom: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert_eq!(waitroom, vec![plain], "only the non-matching live remains");
}
