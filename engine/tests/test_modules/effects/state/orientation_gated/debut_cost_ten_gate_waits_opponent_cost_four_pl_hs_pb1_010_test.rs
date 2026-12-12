//! 村野さやか `PL!HS-pb1-010-P＋` / `-R` ab#0 (登場/ライブ開始時):
//!
//!   自分のステージにコスト10以上のメンバーがいる場合、相手のステージにいる
//!   コスト4以下のメンバー1人をウェイトにする。
//!
//! # Why this is a separate file
//!
//! `q342_q344_gained_debut_timing_test.rs` mentions this print, but every test in it
//! is about *gained* abilities and debut timing — none of them drives this arm. The
//! baseline therefore still listed 427 as a covered-but-undriven ability.
//!
//! The clause has two independent gates and both are pinned here:
//!
//!   * 「コスト10以上のメンバーがいる場合」 — MY stage must contain a cost-10+ member,
//!     and the gate member is NOT さやか herself (she is cost 2);
//!   * 「コスト4以下の」 — the OPPONENT's member must be cost 4 or less, so a cost-7
//!     member is not a legal target even when the first gate passes.
//!
//! @covers PL!HS-pb1-010 trigger = 登場
//! @covers PL!HS-pb1-010 trigger = ライブ開始時
use crate::helpers::*;
use rabuka_engine::types::Phase;
use rabuka_engine::zones::MemberArea;

const SAYAKA: &str = "PL!HS-pb1-010-P＋"; // cost 2
const BIG_MEMBER: &str = "PL!-pb2-036-N"; // cost 11 — satisfies コスト10以上
const SMALL_MEMBER: &str = "PL!-sd1-010-SD"; // cost 4 — a legal target
const MID_MEMBER: &str = "PL!-bp3-016-N"; // cost 7 — above コスト4, illegal target
const FILLER: &str = "PL!-sd1-010-SD";

/// Put `opponent_card` on the opponent's centre stage, then PLAY さやか to my centre
/// so her 登場 arm is dispatched by a real play, not a synthetic trigger call.
/// `gate` decides whether a cost-10+ member stands beside her.
fn debut_sayaka(gate: bool, opponent_card: &str) -> (TestGame, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(15);

    let foe = game.id(opponent_card);
    game.assert_card_identity(foe, opponent_card);
    game.state.player2.stage.stage = [-1, foe, -1];

    if gate {
        let big = game.new_id(BIG_MEMBER);
        let cost = game.db.get_card(big).unwrap().cost;
        assert!(
            cost.is_some_and(|c| c >= 10),
            "precondition: the gate member must cost 10 or more, got {cost:?}"
        );
        game.state.player1.stage.stage[0] = big;
    }

    let sayaka = game.new_id(SAYAKA);
    game.assert_card_identity(sayaka, SAYAKA);
    game.add_to_hand(sayaka);
    game.play_to_stage(sayaka, MemberArea::Center);
    game.drain_auto_ability_choices();

    (game, sayaka, foe)
}

/// Orientation is stored as a modifier, and ABSENCE of a modifier means ACTIVE —
/// so the only thing worth asserting is whether a card is explicitly WAIT.
fn waited(game: &TestGame, id: i16) -> bool {
    game.state.mods.get_orientation_modifier(id) == Some("wait")
}

/// Both gates satisfied → the opponent's cost-4 member is waited.
#[test]
fn debut_waits_the_opponents_cost_four_member_when_a_cost_ten_member_is_present() {
    let (game, sayaka, foe) = debut_sayaka(true, SMALL_MEMBER);

    assert!(
        !waited(&game, sayaka),
        "さやか herself arrives ACTIVE — the effect does not wait her"
    );
    assert!(
        waited(&game, foe),
        "コスト10以上のメンバーがいる場合 → 相手のコスト4以下のメンバー1人をウェイトにする"
    );
}

/// The 「コスト10以上」 gate is load-bearing: with no such member, nothing happens.
#[test]
fn debut_without_a_cost_ten_member_leaves_the_opponent_active() {
    let (game, _sayaka, foe) = debut_sayaka(false, SMALL_MEMBER);

    assert!(
        !waited(&game, foe),
        "no cost-10+ member on my stage → the whole effect is skipped, so the opponent \
         stays ACTIVE"
    );
}

/// The SAME printed clause also carries a ライブ開始時 window, and the card is dual
/// trigger — a player who debuts her and then performs a live gets it twice. The
/// baseline tracks the two triggers separately, so this half has to be walked too.
///
/// The live-start arm is driven by setting a live and walking
/// Main → LiveCardSetP1 → LiveCardSetP2 → FirstAttackerPerformance.
#[test]
fn live_start_waits_the_opponents_cost_four_member_on_the_same_clause() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);
    game.give_energy(15);

    let foe = game.id(SMALL_MEMBER);
    game.state.player2.stage.stage = [-1, foe, -1];

    let big = game.new_id(BIG_MEMBER);
    let sayaka = game.new_id(SAYAKA);
    game.assert_card_identity(sayaka, SAYAKA);
    // Placed directly so the 登場 arm does NOT fire first — this test is about the
    // ライブ開始時 window only, and a debut here would wait the foe before the walk.
    game.state.player1.stage.stage = [big, sayaka, -1];

    let live = game.id("PL!-sd1-020-SD");
    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.truncate(6);
    game.pass();
    game.pass();
    game.drain_auto_ability_choices();

    assert!(
        waited(&game, foe),
        "ライブ開始時: 自分のステージにコスト10以上のメンバーがいる場合、相手の \
         コスト4以下のメンバー1人をウェイトにする — the dual-trigger clause must also fire \
         at the live-start window"
    );
}

/// The same live-start window must respect the 「コスト4以下」 gate.
#[test]
fn live_start_does_not_wait_an_opponent_member_above_cost_four() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);
    game.give_energy(15);

    let foe = game.id(MID_MEMBER);
    game.state.player2.stage.stage = [-1, foe, -1];

    let big = game.new_id(BIG_MEMBER);
    let sayaka = game.new_id(SAYAKA);
    game.state.player1.stage.stage = [big, sayaka, -1];

    let live = game.id("PL!-sd1-020-SD");
    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.state.player1.main_deck.cards.truncate(6);
    game.pass();
    game.pass();
    game.drain_auto_ability_choices();

    assert!(
        !waited(&game, foe),
        "the live-start window shares the 「コスト4以下」 gate — a cost-7 opponent member \
         must stay ACTIVE"
    );
}

/// The 「コスト4以下」 gate is a separate clause: a cost-7 opponent is out of range
/// even though the first gate passes.
#[test]
fn debut_does_not_wait_an_opponent_member_above_cost_four() {
    let (game, _sayaka, foe) = debut_sayaka(true, MID_MEMBER);

    let cost = game.db.get_card(foe).unwrap().cost;
    assert!(
        cost.is_some_and(|c| c > 4),
        "precondition: the opponent's member must be above コスト4, got {cost:?}"
    );
    assert!(
        !waited(&game, foe),
        "コスト4以下の is a separate gate — a cost-{cost:?} opponent member is not a legal \
         target, so it must stay ACTIVE"
    );
}
