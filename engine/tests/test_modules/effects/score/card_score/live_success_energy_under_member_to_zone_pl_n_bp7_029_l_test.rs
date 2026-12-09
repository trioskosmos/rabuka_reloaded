//! `PL!N-bp7-029-L` / `-SRL` Burn!! ab#0 (ライブ成功時):
//!
//!   自分のステージにいるメンバー1人の下にあるすべてのエネルギーカードを、自分の
//!   エネルギー置き場にウェイト状態で置いてもよい。これによりエネルギーカードを
//!   1枚以上置いており、かつ自分のエネルギーが10枚以上ある場合、このカードのスコアを＋1する。
//!
//! # Why this is a separate file
//!
//! The baseline listed 901 as covered-but-undriven — Burn!! only ever appeared as
//! another live's fixture, so this arm was never dispatched from a real success.
//!
//! # What "working as written" pins here
//!
//! The score bonus is gated on a COMPOUND result condition, and both halves are
//! pinned independently:
//!
//!   * 「これによりエネルギーカードを1枚以上置いており」 — the moved count must be at
//!     least one, so a member with nothing under her cannot trigger the bonus even
//!     by accepting the offer;
//!   * 「自分のエネルギーが10枚以上ある」 — the zone must reach 10 AFTER the move,
//!     which is what makes the 7+3 = 10 vs 7+2 = 9 pair a real boundary rather than
//!     a restatement of the same number.
//!
//! The moved cards arrive in WAIT state, so the zone's active count must not grow.
//!
//! @covers PL!N-bp7-029 trigger = ライブ成功時
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const BURN: &str = "PL!N-bp7-029-L"; // the live carrying this ライブ成功時 arm
// Burn!! needs heart02 ×7 and heart0 ×7, so all three stage members are
// ability-free cards with 3 heart02 each: 9 ≥ 7 clears the live comfortably.
const BIG_LEFT: &str = "PL!SP-sd2-018-SD2"; // cost 13, heart02 3, no printed ability
const BIG_CENTER: &str = "PL!SP-sd1-010-SD"; // cost 13, heart02 3, no printed ability
const BIG_RIGHT: &str = "PL!N-bp8-015-N"; // cost 13, heart02 3, no printed ability
const FILLER: &str = "PL!-sd1-010-SD";
const ENERGY: &str = "LL-E-001-SD";

/// Stage two big members around nothing in the centre, put `under` energy cards
/// beneath the LEFT member, set Burn!! and walk a real live success.
///
/// The zone starts with `zone_energy` energy in WAIT, so the post-move total is
/// `zone_energy + under` and the assertion can see the boundary exactly.
/// `auto_decline == true` skips every offer inside the walk (used by the decline
/// and no-move tests). `false` stops the walk as soon as the FIRST offer appears
/// and leaves it pending, which is what the accept tests need — answering it inside
/// the loop would consume the very prompt they came to answer.
fn run_success(under: usize, zone_energy: usize, auto_decline: bool) -> (TestGame, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    let left = game.new_id(BIG_LEFT);
    let right = game.new_id(BIG_RIGHT);
    let center = game.new_id(BIG_CENTER);
    game.state.player1.stage.stage = [left, center, right];

    for _ in 0..under {
        let e = game.id(ENERGY);
        game.state.player1.stage.place_under_card(MemberArea::LeftSide, e);
    }
    assert_eq!(
        game.state.player1.stage.get_under_cards(MemberArea::LeftSide).len(),
        under,
        "precondition: the seeded energy is under the LEFT member"
    );
    assert_eq!(
        game.state.player1.stage.get_under_cards(MemberArea::RightSide).len(),
        0,
        "precondition: the RIGHT member has nothing under her, so she is the control"
    );

    for _ in 0..zone_energy {
        let e = game.id(ENERGY);
        game.state.player1.energy_zone.cards.push(e);
    }
    let live = game.id(BURN);
    game.assert_card_identity(live, BURN);
    game.add_to_hand(live);
    for _ in 0..5 {
        game.pass();
    }
    game.set_live_card(live);
    game.state.player1.main_deck.cards.truncate(6);
    for _ in 0..10 {
        game.pass();
        if !auto_decline && game.has_pending_choice() {
            break;
        }
        decline_optionals(&mut game);
        if game
            .state
            .player1
            .success_live_card_zone
            .cards
            .contains(&live)
        {
            break;
        }
    }

    (game, live, left)
}

/// Decline every optional offer. ab#0's 「…してもよい」 is asked as
/// `SelectTarget { target: "pay_optional_cost:skip_optional_cost" }` where option 0
/// is the skip.
fn decline_optionals(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        guard += 1;
        match game.pending_choice_type().unwrap_or_default().as_str() {
            "SelectAutoAbility" | "SelectCard" => game.select_indices(&[]),
            "SelectTarget" => match game.get_pending_choice() {
                Choice::SelectTarget { target, .. }
                    if target == "pay_optional_cost:skip_optional_cost"
                        || target == "conditional_optional" =>
                {
                    game.select_option(0)
                }
                other => panic!(
                    "unexpected SelectTarget {other:?} while declining optionals:\n{}",
                    game.pending_choice_summary()
                ),
            },
            other => panic!(
                "unexpected prompt kind {other} while declining optionals:\n{}",
                game.pending_choice_summary()
            ),
        }
    }
}

/// Keep the turn going after the prompt is answered until the live lands in the
/// success zone — the ライブ成功時 resolution and the zone move are separate steps.
fn settle_after_success(game: &mut TestGame) {
    for _ in 0..6 {
        game.pass();
        decline_optionals(game);
    }
}

/// ライブ成功時 only means anything if the live actually succeeded, so every test
/// pins the success zone AFTER its own prompt is answered.
fn assert_succeeded(game: &TestGame, live: i16) {
    assert!(
        game.state
            .player1
            .success_live_card_zone
            .cards
            .contains(&live),
        "fixture: the live must actually SUCCEED — otherwise a missing score bonus \
         proves nothing"
    );
}

fn score(game: &TestGame, live: i16) -> i16 {
    game.state.mods.get_score_modifier(live)
}

/// Both halves of the result condition satisfied: 9 in the zone + 3 moved = 12 ≥ 10,
/// and 3 ≥ 1 moved → +1 on this live.
#[test]
fn moving_energy_past_ten_grants_plus_one_score() {
    let (mut game, live, _left) = run_success(3, 9, false);
    let zone_before = game.state.player1.energy_zone.cards.len();
    let under_before = game
        .state
        .player1
        .stage
        .get_under_cards(MemberArea::LeftSide)
        .len();
    assert_eq!(under_before, 3, "precondition: three cards sit under the member");

    accept_offer_and_pick_first_member(&mut game);
    // 「ウェイト状態で置く」 must be pinned BEFORE any further pass: the
    // transport effect appends to `energy_zone.cards` and tags the moved ids
    // orientation "wait" without touching `active_energy_count`, but the very
    // next Active phase (any turn boundary) refreshes the whole zone
    // (`activate_all_energy`), which correctly wakes them — that refresh is the
    // normal rule, not a violation of 「ウェイト状態で置く」.
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "ウェイト状態で置く — the moved cards arrive WAIT, so immediately after the \
         move the active count must still be 0 (the 9 pre-seeded cards were also \
         seeded WAIT and the move added no active energy)"
    );
    settle_after_success(&mut game);
    assert_succeeded(&game, live);

    assert_eq!(
        game.state.player1.stage.get_under_cards(MemberArea::LeftSide).len(),
        0,
        "すべてのエネルギーカードを…エネルギー置き場に置く — the member's under pile is emptied"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before + 3,
        "exactly the three moved cards reached the zone"
    );
    assert_eq!(
        score(&game, live),
        1,
        "12 ≥ 10 and 3 ≥ 1 moved — this live's score must go up by 1"
    );
}

/// 「エネルギーが10枚以上ある」 is the boundary: 7 + 2 = 9 does NOT qualify.
#[test]
fn reaching_nine_energy_grants_no_score() {
    let (mut game, live, _left) = run_success(2, 7, false);
    let zone_before = game.state.player1.energy_zone.cards.len();

    accept_offer_and_pick_first_member(&mut game);
    settle_after_success(&mut game);
    assert_succeeded(&game, live);

    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before + 2,
        "the two cards were moved"
    );
    assert_eq!(
        score(&game, live),
        0,
        "7 + 2 = 9 < 10 — 「10枚以上ある」 fails even though cards WERE moved, so no \
         score bonus. A bonus here would mean the energy gate is ignored"
    );
}

/// 「1枚以上置いており」 — a member with nothing under her cannot qualify.
#[test]
fn accepting_with_nothing_under_the_member_grants_no_score() {
    let (game, live, _left) = run_success(0, 12, true);
    assert_succeeded(&game, live);

    assert_eq!(
        score(&game, live),
        0,
        "no card can be moved, so 「1枚以上置いており」 fails regardless of the zone \
         count — even at 12 energy"
    );
}

/// 「…してもよい」 — declining the offer leaves the pile alone and grants nothing.
#[test]
fn declining_leaves_the_under_pile_and_grants_no_score() {
    let (mut game, live, _left) = run_success(3, 12, true);
    let under_before = game
        .state
        .player1
        .stage
        .get_under_cards(MemberArea::LeftSide)
        .len();
    let zone_before = game.state.player1.energy_zone.cards.len();

    decline_optionals(&mut game);
    game.drain_auto_ability_choices();
    assert_succeeded(&game, live);

    assert_eq!(
        game.state
            .player1
            .stage
            .get_under_cards(MemberArea::LeftSide)
            .len(),
        under_before,
        "declining 「してもよい」 must not touch the member's under pile"
    );
    assert_eq!(game.state.player1.energy_zone.cards.len(), zone_before);
    assert_eq!(
        score(&game, live),
        0,
        "nothing was moved, so the compound result condition cannot be satisfied"
    );
}

/// The 「…してもよい」 here is NOT a separate offer prompt: it is the skippable
/// `SelectCard` that asks which member's under energies to move
/// (`allow_skip = true`), and the engine only offers the members that actually
/// have energy under them (`filtered_indices`). Accepting = select the member;
/// declining = an empty selection.
fn accept_offer_and_pick_first_member(game: &mut TestGame) {
    assert!(
        game.has_pending_choice(),
        "precondition: the under-energy pick is open. Got://n{}",
        game.pending_choice_summary()
    );
    match game.get_pending_choice() {
        Choice::SelectCard { zone, allow_skip, .. } => {
            assert_eq!(zone, "stage", "the pick is a stage member");
            assert!(*allow_skip, "「してもよい」 means the pick is skippable");
        }
        other => panic!("expected the member pick, got {other:?}"),
    }
    game.select_indices(&[0]);
    game.drain_auto_ability_choices();
}
