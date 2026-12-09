//! 東條 希 `PL!-pb2-016-P＋` / `PL!-pb2-016-R` ab#0 (ライブ開始時), driven through a
//! REAL live-start phase walk instead of a hand-rolled `trigger_auto_ability` call.
//!
//! Text:
//!
//!   ライブ開始時 自分の成功ライブカード置き場にある『lily white』のカード1枚につき、
//!   以下から1つを選ぶ。同じ選択肢を2回以上選んでもよい。
//!     ・自分のセンターエリアにいるメンバーは、ライブ終了時まで、ブレードを得る。
//!     ・自分のステージにいるメンバー1人をアクティブにする。
//!     ・カードを1枚引き、手札を1枚控え室に置く。
//!
//! # Why this is a separate file
//!
//! `per_unit_choice_repeats_per_lily_white_card_pl_pb2_016_p_plus_test.rs` already
//! pins the 「1枚につき」 repeat, and `pb2_repeatable_three_option_choice_…` pins
//! that each option runs — but BOTH reach the ability by calling
//! `state.trigger_auto_ability(…)` directly. That proves the resolver works once
//! it is handed the ability; it does not prove the ライブ開始時 window ever hands
//! it over. A card whose `ライブ開始時` arm is unreachable from the real phase
//! walk would pass both files untouched.
//!
//! These tests therefore stage 希, set a live, and walk
//! Main → LiveCardSetP1 → LiveCardSetP2 → FirstAttackerPerformance with
//! `pass()`, exactly as the printed timing does, and only then look at the
//! prompt.
//!
//! @covers PL!-pb2-016 trigger = ライブ開始時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;

const RESONANCE: &str = "PL!-pb2-016-P＋";
const FILLER: &str = "PL!-sd1-010-SD"; // ability-free member
const LIVE: &str = "PL!-sd1-020-SD"; // ability-free live
/// 『lily white』 lives for the 成功ライブカード置き場. Both prints qualify, so two
/// of them are two DISTINCT instances of the counted set.
const LILY_LIVE_A: &str = "PL!-pb1-029-L";
const LILY_LIVE_B: &str = "PL!-pb1-029-SRL";

/// Option indices, in printed order.
const OPT_CENTER_BLADE: i16 = 0;
const OPT_ACTIVATE: i16 = 1;
const OPT_DRAW_DISCARD: i16 = 2;

struct Fixture {
    game: TestGame,
    center: i16,
    left: i16,
    right: i16,
}

/// Stage 希 in the centre with ability-free neighbours, seed `lily` qualifying
/// 『lily white』 lives into the success zone, then walk a real live start.
///
/// The walk stops right after the FirstAttackerPerformance pass, i.e. with the
/// ライブ開始時 prompt (if any) already on screen.
fn walk_to_live_start(lily: usize) -> Fixture {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    let center = game.id(RESONANCE);
    game.assert_card_identity(center, RESONANCE);
    let left = game.new_id(FILLER);
    let right = game.new_id(FILLER);
    game.state.player1.stage.stage = [left, center, right];

    // 成功ライブカード置き場: both prints are 『lily white』, and `id()` hands out
    // a fresh instance per call, so the two are genuinely distinct cards.
    let lily_ids = [game.id(LILY_LIVE_A), game.id(LILY_LIVE_B)];
    for id in lily_ids.iter().take(lily) {
        let unit = game.db.get_card(*id).unwrap().unit.clone();
        assert_eq!(
            unit.as_deref(),
            Some("lily white"),
            "precondition: the seeded success-zone card must be 『lily white』, otherwise \
             「『lily white』のカード1枚につき」 counts the wrong set"
        );
        game.state
            .player1
            .success_live_card_zone
            .cards
            .push(*id);
    }
    assert_eq!(
        game.state.player1.success_live_card_zone.cards.len(),
        lily,
        "precondition: the success live zone holds exactly the seeded lily white cards"
    );

    // Hand: the live to set, plus cards for the draw-and-discard option to eat.
    let live_id = game.id(LIVE);
    game.add_to_hand(live_id);
    for _ in 0..3 {
        let h = game.new_id(FILLER);
        game.add_to_hand(h);
    }
    game.give_energy(10);

    for _ in 0..5 {
        game.pass();
    }
    let live = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .copied()
        .find(|&c| {
            game.db
                .get_card(c)
                .is_some_and(|card| card.card_type == rabuka_engine::card::CardType::Live)
        })
        .expect("the fixture must still hold the live card in hand");
    game.set_live_card(live);
    // Trim the deck to a small, known size: the draw-and-discard option needs a
    // card to draw, and a full 20-card deck would make "exactly one left the
    // deck" a weaker statement than it should be.
    game.state.player1.main_deck.cards.truncate(6);
    // LiveCardSetP1 -> LiveCardSetP2 -> FirstAttackerPerformance, where the
    // ライブ開始時 window opens for the staged members.
    game.pass();
    game.pass();

    Fixture {
        game,
        center,
        left,
        right,
    }
}

fn is_option_choice(game: &TestGame) -> bool {
    if !game.has_pending_choice() {
        return false;
    }
    matches!(
        game.get_pending_choice(),
        Choice::SelectTarget { target, .. } if target == "choice"
    )
}

/// Answer whatever the taken option spawned (a stage/hand card pick) until the
/// per-card repeat offers the option list again, and report whether it did.
fn take_option_and_wait_for_repeat(game: &mut TestGame, option: i16) -> bool {
    game.assert_choice_kind(&["SelectTarget"]);
    assert!(
        is_option_choice(game),
        "precondition: the pending prompt is the three-option choice, got:\n{}",
        game.pending_choice_summary()
    );
    game.select_option(option);
    let mut guard = 0;
    while guard < 12 {
        guard += 1;
        if is_option_choice(game) {
            return true;
        }
        if !game.has_pending_choice() {
            return false;
        }
        // The option's own card pick (stage member to activate / hand card to
        // discard). Any non-empty answer resolves it.
        game.assert_choice_kind(&["SelectCard"]);
        let count = match game.get_pending_choice() {
            Choice::SelectCard { count, .. } => *count,
            _ => 1,
        };
        let answer: Vec<usize> = (0..count.max(1)).collect();
        game.select_indices(&answer);
    }
    is_option_choice(game)
}

/// THE dispatch claim: two qualifying 『lily white』 cards in the success zone
/// make the ライブ開始時 window offer the choice TWICE, from a real phase walk.
#[test]
fn two_lily_white_cards_repeat_the_choice_through_a_real_live_start() {
    let mut f = walk_to_live_start(2);
    assert!(
        is_option_choice(&f.game),
        "a real FirstAttackerPerformance pass must dispatch 希's ライブ開始時 choice; \
         got:\n{}",
        f.game.pending_choice_summary()
    );
    assert!(
        take_option_and_wait_for_repeat(&mut f.game, OPT_DRAW_DISCARD),
        "『lily white』のカード1枚につき、以下から1つを選ぶ — TWO qualifying cards are in \
         成功ライブカード置き場, so a real live start must offer the choice TWICE. It was \
         offered once and then exhausted, which drops half of the printed effect."
    );
}

/// Control: ONE qualifying card means exactly one choice, so the test above
/// cannot pass on an engine that simply re-offers the choice unconditionally.
#[test]
fn one_lily_white_card_offers_the_choice_once_through_a_real_live_start() {
    let mut f = walk_to_live_start(1);
    assert!(
        is_option_choice(&f.game),
        "precondition: one qualifying card still offers the choice, got:\n{}",
        f.game.pending_choice_summary()
    );
    assert!(
        !take_option_and_wait_for_repeat(&mut f.game, OPT_DRAW_DISCARD),
        "ONE lily white card is a multiplier of 1 — a second choice here would mean the \
         repeat is not driven by the card count"
    );
}

/// Boundary: no qualifying card means no choice at all. Without this, "offered
/// twice" could be satisfied by an engine that always offers the choice.
#[test]
fn no_lily_white_card_offers_no_choice_at_all() {
    let f = walk_to_live_start(0);
    assert!(
        !f.game.has_pending_choice(),
        "0 qualifying cards → the whole effect is skipped; a prompt here means the \
         per-card multiplier is not reading the success live zone. Got:\n{}",
        f.game.pending_choice_summary()
    );
}

/// Option 1 (センターエリアのメンバーはブレードを得る) really grants a blade to the
/// centre member — twice, because the same option may be chosen again.
#[test]
fn choosing_the_center_blade_twice_grants_two_blades_to_the_center_member() {
    let mut f = walk_to_live_start(2);
    assert_eq!(
        f.game.state.mods.get_blade_modifier(f.center),
        0,
        "precondition: no blade before the live-start choice"
    );

    for round in 0..2 {
        assert!(
            is_option_choice(&f.game),
            "round {round}: the choice must be on screen for the {round}th pick"
        );
        f.game.select_option(OPT_CENTER_BLADE);
        let mut guard = 0;
        while guard < 12 && f.game.has_pending_choice() && !is_option_choice(&f.game) {
            f.game.assert_choice_kind(&["SelectCard"]);
            f.game.select_indices(&[0]);
            guard += 1;
        }
    }

    assert_eq!(
        f.game.state.mods.get_blade_modifier(f.center),
        2,
        "センターエリアのメンバーはブレードを得る, taken twice → +2 blade on the centre member"
    );
    assert_eq!(
        f.game.state.mods.get_blade_modifier(f.left),
        0,
        "the option is scoped to センターエリア — the left member must not gain a blade"
    );
    assert_eq!(
        f.game.state.mods.get_blade_modifier(f.right),
        0,
        "the option is scoped to センターエリア — the right member must not gain a blade"
    );
}

/// Option 2 (ステージのメンバー1人をアクティブにする) turns a WAIT member active.
#[test]
fn choosing_the_activate_option_brings_a_wait_member_back_to_active() {
    let mut f = walk_to_live_start(1);
    f.game
        .state
        .mods
        .add_orientation_modifier(f.right, "wait");
    assert_eq!(
        f.game.state.mods.get_orientation_modifier(f.right),
        Some("wait"),
        "precondition: the right member starts the live in WAIT"
    );

    assert!(
        is_option_choice(&f.game),
        "precondition: the choice is on screen, got:\n{}",
        f.game.pending_choice_summary()
    );
    f.game.select_option(OPT_ACTIVATE);

    let mut guard = 0;
    while guard < 12 && f.game.has_pending_choice() && !is_option_choice(&f.game) {
        f.game.assert_choice_kind(&["SelectCard"]);
        let (zone, count) = match f.game.get_pending_choice() {
            Choice::SelectCard { zone, count, .. } => (zone.clone(), *count),
            _ => unreachable!(),
        };
        assert_eq!(zone, "stage", "アクティブにする picks a stage member");
        assert_eq!(count, 1, "アクティブにする picks exactly one member");
        // The only WAIT member on stage is `right`, and the engine only offers
        // members it can actually flip, so the first candidate is it.
        f.game.select_indices(&[0]);
        guard += 1;
    }
    assert!(guard < 12, "the activate option must resolve");

    assert_eq!(
        f.game.state.mods.get_orientation_modifier(f.right),
        Some("active"),
        "自分のステージにいるメンバー1人をアクティブにする — the WAIT member must be \
         flipped back to ACTIVE"
    );
}

/// Option 3 (カードを1枚引き、手札を1枚控え室に置く) draws one and discards one, so
/// the hand size is unchanged and the waitroom grows by one.
#[test]
fn choosing_the_draw_discard_option_draws_one_and_discards_one() {
    let mut f = walk_to_live_start(1);
    let hand_before = f.game.state.player1.hand.cards.len();
    let waitroom_before = f.game.state.player1.waitroom.cards.len();
    let deck_before = f.game.state.player1.main_deck.cards.len();
    assert!(deck_before > 0, "precondition: a card is available to draw");

    assert!(
        is_option_choice(&f.game),
        "precondition: the choice is on screen, got:\n{}",
        f.game.pending_choice_summary()
    );
    f.game.select_option(OPT_DRAW_DISCARD);

    let mut guard = 0;
    while guard < 12 && f.game.has_pending_choice() && !is_option_choice(&f.game) {
        f.game.assert_choice_kind(&["SelectCard"]);
        f.game.select_indices(&[0]);
        guard += 1;
    }
    assert!(guard < 12, "the draw-and-discard option must resolve");

    assert_eq!(
        f.game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "カードを1枚引き — exactly one card left the deck"
    );
    assert_eq!(
        f.game.state.player1.waitroom.cards.len(),
        waitroom_before + 1,
        "手札を1枚控え室に置く — exactly one card reached the waitroom"
    );
    assert_eq!(
        f.game.state.player1.hand.cards.len(),
        hand_before,
        "draw one + discard one nets zero hand cards"
    );
}
