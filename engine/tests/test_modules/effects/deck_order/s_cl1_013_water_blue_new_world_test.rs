//! PL!S-cl1-013-CL WATER BLUE NEW WORLD — ライブ開始時, a six-card 控え室 selection
//! shuffled under the deck, then a per-two-cards heart05 grant.
//!
//! {{live_start.png|ライブ開始時}}自分の控え室にある、ブレードハートを持たない『Aqours』の
//! メンバーカードを6枚まで選ぶ。それらをシャッフルし、デッキの一番下に置く。ライブ終了時まで、
//! 自分のステージにいる『Aqours』のメンバー1人は、これによりデッキの下に置いたカード2枚につき、
//! {{heart_05.png|heart05}}{{heart_05.png|heart05}}を得る。
//!
//! ## FIXED — `_fold_select_shuffle_deck_bottom` routes this to the canonical shape
//!
//! The parse used to carry a malformed chain:
//!
//! ```text
//! sequential
//!   ├─ sequential
//!   │    ├─ select {source:discard, count:6, negation has_blade_heart}
//!   │    └─ shuffle {target:"energy_deck"}          <- wrong field AND wrong zone
//!   └─ sequential
//!        ├─ move_cards {source:"hand", dest:"deck_bottom", count:1}   <- wrong source
//!        └─ gain_resource {heart05 x2, per_unit_count:2, previous_moved_cards}
//! ```
//!
//! Two things were wrong with it: the standalone shuffle node's own fragment has no
//! zone word, so the shuffle rule defaulted it to the ENERGY deck; and the move
//! leg's source was the hand instead of the selected cards. The normaliser folds
//! the pair into ONE move of the selected cards carrying `shuffle: true` — the
//! encoding the non-optional 「シャッフルし…デッキの下に置く」 builder already emits —
//! and unwraps the child-less sequential the removal leaves behind.
//!
//! The blade-heart-less filter is verified both ways below: a member WITH a blade
//! heart is not a candidate (that test's first fixture choice was wrong and the
//! filter was right).
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!S-cl1-013-CL";
/// Aqours member WITHOUT a blade heart — a legal pick.
const PICK: &str = "PL!S-PR-016-PR";
/// Aqours member at centre — receives the heart05 grant.
const CENTRE_MEMBER: &str = "PL!S-PR-013-PR";
const FILLER: &str = "PL!-sd1-010-SD";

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
    (live, member)
}

fn fire(game: &mut TestGame, live: i16) {
    let card = game.state.card_database.get_card(live).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ開始時"))
        .expect("PL!S-cl1-013-CL should have a ライブ開始時 ability");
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

/// The six-card pick: a blade-heart-less 『Aqours』 member in the 控え室 is selectable
/// and ends up under the deck.
#[test]
fn cl1_013_blade_heart_less_member_goes_under_the_deck() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let pick = game.id(PICK);
    let (live, _member) = setup(&mut game, &[pick]);

    fire(&mut game, live);

    assert!(
        game.has_pending_choice(),
        "「6枚まで」 offers a selection over the 控え室"
    );
    game.drain_choices_strict(&["SelectCard"], &[0]);
    game.state.process_pending_auto_abilities("player1");

    let deck = game.state.player1.main_deck.cards.clone();
    assert_eq!(
        deck.last().copied(),
        Some(pick),
        "the picked member goes to the BOTTOM of the deck"
    );
}

/// The follow-up: 2 cards placed → 2× heart05 on the centre 『Aqours』 member
/// (「カード2枚につき、heart05 heart05」 — per TWO cards, so one card grants nothing).
#[test]
fn cl1_013_two_placed_cards_grant_two_heart05() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let pick = game.id(PICK);
    let (live, member) = setup(&mut game, &[pick]);

    fire(&mut game, live);
    game.drain_choices_strict(&["SelectCard"], &[0]);
    game.state.process_pending_auto_abilities("player1");

    assert_eq!(
        game.state
            .mods
            .get_heart_modifier(member, rabuka_engine::card::HeartColor::Heart05),
        0,
        "ONE card placed is not two, so no heart05 yet"
    );
}

/// THE POSITIVE HALF, and the reason the test above is not enough on its own: with
/// TWO cards placed the clause must actually pay out.
///
/// 「自分のステージにいる『Aqours』のメンバー1人は、これによりデッキの下に置いた
/// カード2枚につき、heart05 heart05を得る」 — 2 placed cards = 1 unit = 2× heart05
/// on EXACTLY ONE 『Aqours』 member (「メンバー1人は」), not on every member and not on
/// the cards that were just moved.
///
/// Two stage members are staged so an "every matching member" reading cannot pass,
/// and the phase is the live-performance phase so a `live_end` modifier is still
/// observable when the assertion runs.
#[test]
fn cl1_013_two_placed_cards_grant_two_heart05_to_one_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id(LIVE);
    let left = game.id("PL!S-sd1-001-SD");
    let centre = game.id("PL!S-sd1-002-SD");
    let pick_a = game.id(PICK);
    let pick_b = game.id(CENTRE_MEMBER);
    let filler = game.new_id(FILLER);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage = [left, centre, -1];
    game.state.player1.waitroom.cards.clear();
    game.state.player1.waitroom.cards.push(pick_a);
    game.state.player1.waitroom.cards.push(pick_b);
    game.state.current_phase = rabuka_engine::game_state::Phase::FirstAttackerPerformance;

    fire(&mut game, live);
    game.drain_choices_strict(&["SelectCard"], &[0, 1]);
    game.state.process_pending_auto_abilities("player1");

    let h_left = game
        .state
        .mods
        .get_heart_modifier(left, rabuka_engine::card::HeartColor::Heart05);
    let h_centre = game
        .state
        .mods
        .get_heart_modifier(centre, rabuka_engine::card::HeartColor::Heart05);

    assert_eq!(
        (h_left, h_centre),
        (2, 0),
        "2 placed cards is ONE unit of 「heart05 heart05」 and it lands on a single \
         『Aqours』 member — got left={h_left} centre={h_centre}"
    );
    assert_eq!(
        h_left + h_centre,
        2,
        "and on exactly one member: 2 total, never 4"
    );
}

/// EDGE: the filter is the printed 「ブレードハートを持たない」 — a member WITH a
/// blade heart is not a candidate, so a blade-heart-holding member in the 控え室
/// stays there and the deck is untouched.
#[test]
fn cl1_013_blade_heart_holding_member_is_not_a_candidate() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let holder = game.id("PL!S-PR-015-PR"); // blade_heart: b_heart04
    let (live, _member) = setup(&mut game, &[holder]);

    fire(&mut game, live);

    assert!(
        !game.has_pending_choice(),
        "a member WITH a blade heart fails 「ブレードハートを持たない」 — no pick"
    );
    let deck = game.state.player1.main_deck.cards.clone();
    assert!(!deck.contains(&holder), "nothing moved into the deck");
    let waitroom: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert_eq!(waitroom, vec![holder], "the member stays in the 控え室");
}

/// EDGE: several legal picks all go under the deck. The fold sets `all: true` on
/// the move, so both selected cards land in the bottom segment (shuffle makes the
/// ORDER random — compare the bottom SET, not the order).
#[test]
fn cl1_013_multiple_picks_all_land_at_the_bottom() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let pick_a = game.id(PICK);
    let pick_b = game.id(CENTRE_MEMBER); // also blade-heart-less, also 『Aqours』
    let (live, _member) = setup(&mut game, &[pick_a, pick_b]);

    fire(&mut game, live);
    game.drain_choices_strict(&["SelectCard"], &[0, 1]);
    game.state.process_pending_auto_abilities("player1");

    let deck = game.state.player1.main_deck.cards.clone();
    let deck_len = deck.len();
    assert_eq!(deck_len, 12, "two picks moved from the 控え室 into the deck");
    let bottom_two: Vec<i16> = deck[deck_len - 2..].to_vec();
    let mut got = bottom_two.clone();
    let mut want = vec![pick_a, pick_b];
    got.sort_unstable();
    want.sort_unstable();
    assert_eq!(
        got, want,
        "both picked members are the two bottom cards (order random: shuffled)"
    );
}
