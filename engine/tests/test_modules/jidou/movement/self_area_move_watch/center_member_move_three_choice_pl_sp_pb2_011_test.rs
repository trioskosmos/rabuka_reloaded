//! PL!SP-pb2-011 鬼塚冬毬 ab#0 (自動・ターン1回)
//!
//!   自動 ターン1回 自分のステージのセンターエリアにいるメンバーがエリアを移動したとき、
//!   以下から1つを選ぶ。
//!   ・ライブ終了時まで、{{icon_blade.png|ブレード}}{{icon_blade.png|ブレード}}を得る。
//!   ・相手のステージにいる元々持つ{{icon_blade.png|ブレード}}の数が2つ以下の
//!     メンバー1人をウェイトにする。
//!   ・カードを1枚引く。
//!
//! The trigger arm is her own ライブ開始時 repositioning her OUT of center (Q263:
//! 「このメンバーがセンターエリアから他のエリアに移動したときも誘発しますか？」→ はい).
//! The full chain and the DRAW branch are already pinned end-to-end by
//! `jidou/movement/ability_chain_combo/ability_chain_combo_test.rs`
//! (`pb2011_own_live_start_reposition_triggers_own_three_choice`). This file pins
//! the two remaining branches:
//!
//!   - option 0: the blade grant lands as +2 on the ability's source member;
//!   - option 1: only a member whose PRINTED blade is ≤ 2 is a legal target.
//!
//! A third case was attempted and removed: a move INTO center also arms this
//! jidou, although the condition is 「センターエリアにいるメンバーが…移動した」
//! (from center). That is an engine fault in the position_change fallback
//! (`engine/src/ability/condition/movement.rs`, the `tm_match` leg ignores
//! `position`/`area_direction`); the row is recorded as FAULT in
//! docs/ALL_ABILITIES_SWEEP.md rather than pinned here as if it were correct.
//!
//! FIXED (POSITION_FALLBACK_IGNORES_DIRECTION): the fallback can no longer claim
//! a match when the condition names a position/direction it cannot verify, and
//! `a_move_into_center_does_not_arm_the_choice` below pins it.
//!
//! The first option names no recipient (「ブレード×2を得る」), so the ability
//! source is the implicit subject; the assertion pins that reading.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::Phase;

const TOUBATSU: &str = "PL!SP-pb2-011-R";
const FILLER: &str = "PL!-sd1-010-SD";
/// A member printing more than 2 blades (cost 9) — must never be waited.
const HIGH_BLADE: &str = "PL!-sd1-014-SD";

fn board() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let toubatsu = game.id(TOUBATSU);
    game.assert_card_identity(toubatsu, TOUBATSU);
    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage = [-1, toubatsu, -1];
    (game, toubatsu)
}

/// Fire her ライブ開始時, accept the optional self-reposition and move her to
/// `destination`. Returns once the reposition (and the jidou it arms) settled;
/// the jidou's 3-option choice, if any, is left pending.
fn reposition_out_of(game: &mut TestGame, toubatsu: i16, destination: &str) {
    fire_trigger(
        game,
        toubatsu,
        AbilityTrigger::LiveStart,
        "ライブ開始時",
    );
    let mut guard = 0;
    while game.has_pending_choice() && guard < 12 {
        guard += 1;
        match game.get_pending_choice() {
            Choice::SelectTarget { target, .. } if target == "conditional_optional" => {
                game.select_choice_option(1); // accept the reposition
            }
            Choice::SelectTarget { target, .. } if target == "position|destination" => {
                let actions = game.generated_actions();
                let idx = actions
                    .iter()
                    .position(|a| {
                        a.parameters
                            .as_ref()
                            .and_then(|p| p.stage_area.as_deref())
                            == Some(destination)
                    })
                    .unwrap_or_else(|| {
                        let offered: Vec<Option<&str>> = actions
                            .iter()
                            .map(|a| {
                                a.parameters
                                    .as_ref()
                                    .and_then(|p| p.stage_area.as_deref())
                            })
                            .collect();
                        panic!("destination {destination} not offered; offered={offered:?}")
                    });
                game.select_generated(idx);
            }
            // The jidou's 3-option choice: leave it pending for the test.
            Choice::SelectTarget { .. } => return,
            other => panic!("unexpected prompt after the reposition: {other:?}"),
        }
    }
    assert!(guard < 12, "prompt loop did not terminate");
}

/// Option 0 (「ブレード×2を得る」) grants exactly 2 blades to the ability's source
/// member. The grant is 「ライブ終了時まで」, so the live window has to be open for
/// the temporary modifier to be observable.
#[test]
fn option_blade_two_lands_on_the_ability_source() {
    let (mut game, toubatsu) = board();
    game.state.current_phase = Phase::FirstAttackerPerformance;

    reposition_out_of(&mut game, toubatsu, "right");
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "the center-area move must arm the 3-option choice, got {:?}",
        game.pending_choice_summary()
    );

    game.select_choice_option(0);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.mods.get_blade_modifier(toubatsu),
        2,
        "option 0 grants exactly {{icon_blade}}×2 (printed count, not 1)"
    );
}

/// Option 1 (「元々持つブレードの数が2つ以下のメンバー1人をウェイトにする」):
/// the printed blade is the filter, so a 3-blade member stays active while the
/// ≤2-blade member is waited.
#[test]
fn option_wait_targets_only_a_member_with_two_or_fewer_printed_blades() {
    let (mut game, toubatsu) = board();
    let low = game.id(FILLER);
    let high = game.id(HIGH_BLADE);
    assert!(
        game.db.get_card(low).unwrap().blade <= 2,
        "precondition: the low fixture prints ≤ 2 blades"
    );
    assert_eq!(
        game.db.get_card(high).unwrap().blade,
        3,
        "precondition: the high fixture prints 3 blades"
    );
    game.state.player2.stage.stage = [low, high, -1];

    reposition_out_of(&mut game, toubatsu, "right");
    game.select_choice_option(1);
    game.drain_choices_strict(&["SelectCard"], &[0]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(low),
        Some("wait"),
        "the ≤2-blade member is the printed target"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(high),
        None,
        "a 3-blade member is outside 「元々持つブレードの数が2つ以下」"
    );
}

/// The trigger is 「センターエリアに**いる**メンバーがエリアを移動したとき」 -
/// the member must have been IN CENTER when it moved. A move INTO center is the
/// opposite direction and must not arm the ability.
///
/// Before the fix, the `tm_match` fallback in `evaluate_movement_condition`
/// matched on card identity + batch membership only, so the left→center move
/// armed the 3-option choice even though `pce_match` (which honours
/// `position`/`area_direction`) was false.
#[test]
fn a_move_into_center_does_not_arm_the_choice() {
    let (mut game, toubatsu) = board();
    game.state.player1.stage.stage = [toubatsu, -1, -1]; // start LEFT
    game.state.current_phase = Phase::FirstAttackerPerformance;

    reposition_out_of(&mut game, toubatsu, "center");

    // The reposition itself must have resolved (she is in center now).
    assert_eq!(
        game.state.player1.stage.stage[1], toubatsu,
        "precondition: the reposition landed her in center"
    );
    assert!(
        !game.has_pending_choice(),
        "a move INTO center must not arm 「センターエリアにいるメンバーが…」; \
         got {:?}",
        game.pending_choice_summary()
    );
}
