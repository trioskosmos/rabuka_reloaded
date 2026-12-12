//! Real trigger-path tests for abilities that used to be "covered" only because
//! their card sat in somebody else's hand/discard/stage fixture (the 2026-12-01
//! audit's trigger-mismatched set). Each test below drives the printed trigger
//! for the card under test and asserts the printed effect — not just that the
//! card number appears in a file.
//!
//! 起動 uses the real main-phase action; ライブ開始時 / ライブ成功時 use the
//! engine's trigger dispatch with the card's actual printed ability id (the
//! phase-window dispatch itself is covered by the existing phase tests).
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::game_modifiers::CardOrientation;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
const MUS_LIVE_1: &str = "PL!-sd1-019-SD"; // score 1
const MUS_LIVE_2: &str = "PL!-sd1-020-SD"; // score 2
const HASU_LIVE_4: &str = "PL!HS-bp2-024-L"; // score 4
const AQOURS_LIVE: &str = "PL!S-bp2-020-L"; // score 2
const NIJI_LIVE: &str = "PL!N-bp1-026-L"; // score 1

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game
}

/// Take the first candidate at every prompt, naming the kinds we expect.
fn take(game: &mut TestGame) {
    game.drain_choices_taking(&[
        "SelectCard",
        "SelectTarget",
        "SelectPosition",
        "SelectAutoAbility",
    ]);
}

/// Decline every skippable prompt and answer mandatory ones with their first
/// option (heart-colour prompts need `select_option`).
fn drain(game: &mut TestGame) {
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
}

/// Pay the first `pay_optional_cost:skip_optional_cost` gate, then take the
/// first option at every following prompt. The generic drains decline these
/// gates, which silently turns 「してもよい」 into "did not".
fn pay_then_take(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 20, "pay_then_take: too many prompts");
        match game.get_pending_choice().clone() {
            Choice::SelectTarget { target, .. }
                if target == "pay_optional_cost:skip_optional_cost" =>
            {
                game.select_option(1); // option 1 = pay; indices [0] would skip
            }
            Choice::SelectCard { .. }
            | Choice::SelectTarget { .. }
            | Choice::SelectPosition { .. }
            | Choice::SelectAutoAbility { .. } => answer_choice(game, 0),
            other => panic!("pay_then_take: unexpected prompt {other:?}"),
        }
    }
}

/// Dual `登場/ライブ開始時` abilities are baked as ONE ability whose printed
/// trigger string is exactly `"ライブ開始時, 登場"`. `fire_live_start()` looks
/// for a separate `"ライブ開始時"`-only ability and panics on these cards, so
/// drive the combined trigger explicitly.
fn fire_dual_live_start(game: &mut TestGame, cid: i16) {
    fire_trigger(
        game,
        cid,
        AbilityTrigger::LiveStart,
        "ライブ開始時, 登場",
    );
}

#[test]
fn pr012_activation_waits_discards_one_and_draws_one() {
    let mut game = setup();
    let me = game.id("PL!-PR-012-PR");
    let held = game.new_id(FILLER);
    let drawn = game.new_id(FILLER);
    game.state.player1.hand.cards.push(held);
    game.state.player1.main_deck.cards.insert(0, drawn);
    game.give_energy(10);
    game.add_to_stage(MemberArea::Center, me);

    game.activate_ability(me);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "「手札を1枚控え室に置く」 must be paid from the hand"
    );
    game.select_indices(&[0]);

    assert_eq!(
        game.state.mods.get_orientation_modifier(me),
        Some("wait"),
        "「このメンバーをウェイトにし」"
    );
    assert!(
        !game.state.player1.main_deck.cards.contains(&drawn),
        "「カードを1枚引く」 — the stocked card left the deck"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        1,
        "exactly one hand card paid the discard cost"
    );
}

#[test]
fn bp3_008_activation_recovers_a_mus_live_from_the_discard() {
    let mut game = setup();
    let me = game.id("PL!-bp3-008-P");
    let mus_live = game.new_id(MUS_LIVE_1);
    let other_live = game.new_id(HASU_LIVE_4);
    game.state.player1.waitroom.cards.push(other_live); // wrong group FIRST
    game.state.player1.waitroom.cards.push(mus_live);
    game.give_energy(20);
    game.add_to_stage(MemberArea::Center, me);

    game.activate_ability(me);
    take(&mut game);

    assert_eq!(
        game.state.mods.get_orientation_modifier(me),
        Some("wait"),
        "「このメンバーをウェイトにする」"
    );
    assert!(
        game.state.player1.hand.cards.contains(&mus_live),
        "『μ's』のライブカードを1枚手札に加える"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&other_live),
        "the 蓮ノ空 live is not a legal pick"
    );
}

#[test]
fn hs_bp5_002_activation_deploys_a_cost_two_member_from_the_discard() {
    let mut game = setup();
    let me = game.id("PL!HS-bp5-002-P");
    let cheap = game.new_id("PL!-bp6-017-N"); // cost 2, no abilities
    let expensive = game.new_id("PL!-sd1-001-SD"); // cost 11
    game.state.player1.waitroom.cards.push(expensive);
    game.state.player1.waitroom.cards.push(cheap);
    game.give_energy(2);
    game.add_to_stage(MemberArea::Center, me);

    game.activate_ability(me);
    take(&mut game);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "「E E」 — both energy were paid"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&cheap),
        "the cost-2 member left the discard"
    );
    assert!(
        game.state.player1.stage.stage.contains(&cheap),
        "「メンバーのいないエリアに登場させる」"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&expensive),
        "「コスト2以下」 excludes the cost-11 member"
    );
}

#[test]
fn hs_bp6_001_live_success_pins_one_yell_revealed_card_to_deck_top() {
    let mut game = setup();
    let me = game.id("PL!HS-bp6-001-P");
    game.state.player1.stage.stage = [me, -1, -1];
    let revealed = game.new_id(FILLER);
    game.state.push_revealed_card(revealed, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);

    fire_trigger(
        &mut game,
        me,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "「カードを1枚デッキの一番上に置いてもよい」 offers a pick"
    );
    game.select_indices(&[0]);

    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        Some(revealed),
        "the revealed card must be pinned to the deck top"
    );
    assert!(
        !game.state.revealed_cards.contains(&revealed),
        "and it leaves the revealed pool"
    );
}

#[test]
fn n_bp7_011_live_success_pins_a_nijigaku_card_to_deck_top() {
    let mut game = setup();
    let me = game.id("PL!N-bp7-011-P");
    game.state.player1.stage.stage = [me, -1, -1];
    let other = game.new_id(MUS_LIVE_1);
    let niji = game.new_id(NIJI_LIVE);
    game.state.player1.waitroom.cards.push(other); // filtered out
    game.state.player1.waitroom.cards.push(niji);

    fire_trigger(
        &mut game,
        me,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    take(&mut game);

    assert_eq!(
        game.state.player1.main_deck.cards.first().copied(),
        Some(niji),
        "『虹ヶ咲』のカード1枚をデッキの一番上に置く"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&other),
        "a μ's live is not a Nijigaku card"
    );
}

#[test]
fn sp_bp7_006_live_success_adds_one_total_score_after_an_energy_return() {
    let mut game = setup();
    let me = game.id("PL!SP-bp7-006-P");
    game.state.player1.stage.stage = [-1, me, -1];
    let before = game.state.mods.p1_constant_total_score_bonus;
    push_energy_zone_change(&mut game, "p1");

    fire_trigger(
        &mut game,
        me,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        before + 1,
        "energy_zone → energy_deck this turn → ライブの合計スコア＋１"
    );

    // Control: same card and trigger, but no energy return this turn.
    let mut control = setup();
    let me2 = control.id("PL!SP-bp7-006-P");
    control.state.player1.stage.stage = [-1, me2, -1];
    let baseline = control.state.mods.p1_constant_total_score_bonus;
    fire_trigger(
        &mut control,
        me2,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert_eq!(
        control.state.mods.p1_constant_total_score_bonus,
        baseline,
        "without the energy movement the printed condition is false"
    );
}

#[test]
fn bp4_023_live_success_draws_when_surplus_heart01_exists() {
    let mut game = setup();
    let me = game.id("PL!-bp4-023-L");
    game.state.player1.stage.stage = [
        game.new_id("PL!-sd1-001-SD"),
        game.new_id("PL!-sd1-001-SD"),
        game.new_id("PL!-sd1-001-SD"),
    ];
    let drawn = game.new_id(FILLER);
    game.state.player1.main_deck.cards.insert(0, drawn);

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    assert!(
        !game.state.player1.main_deck.cards.contains(&drawn),
        "余剰ハート heart01 ≥ 1 → 「カードを1枚引く」"
    );

    // A stage with no heart01 surplus must not draw. `PL!HS-bp2-002-P` prints
    // heart05 only, unlike the μ's filler above which does print heart01.
    let mut control = setup();
    let me2 = control.id("PL!-bp4-023-L");
    control.state.player1.stage.stage = [
        control.new_id("PL!HS-bp2-002-P"),
        control.new_id("PL!HS-bp2-002-P"),
        control.new_id("PL!HS-bp2-002-P"),
    ];
    let drawn2 = control.new_id(FILLER);
    control.state.player1.main_deck.cards.insert(0, drawn2);
    fire_trigger(
        &mut control,
        me2,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert!(
        control.state.player1.main_deck.cards.contains(&drawn2),
        "no heart01 surplus → the top card stays in the deck"
    );
}

#[test]
fn s_bp3_002_live_success_returns_a_yell_revealed_riko_when_ahead_on_score() {
    let mut game = setup();
    let me = game.id("PL!S-bp3-002-P");
    game.state.push_revealed_card(me, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state.player1.success_live_card_zone.cards.push(game.id(MUS_LIVE_2));
    game.state.player2.success_live_card_zone.cards.push(game.id(MUS_LIVE_1));

    fire_trigger(
        &mut game,
        me,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "a higher total score makes the optional return available"
    );
    game.select_indices(&[0]);
    assert!(
        game.state.player1.hand.cards.contains(&me),
        "「このカードを手札に加えてもよい」"
    );

    // Losing on score must not offer the return at all.
    let mut control = setup();
    let me2 = control.id("PL!S-bp3-002-P");
    control.state.push_revealed_card(me2, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    control.state.player1.success_live_card_zone.cards.push(control.id(MUS_LIVE_1));
    control.state.player2.success_live_card_zone.cards.push(control.id(MUS_LIVE_2));
    fire_trigger(
        &mut control,
        me2,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert!(
        !control.has_pending_choice(),
        "a lower total score must not open the return prompt"
    );
    assert!(!control.state.player1.hand.cards.contains(&me2));
}

#[test]
fn hs_bp6_025_live_success_recovers_a_score_three_or_less_live_with_two_members() {
    let mut game = setup();
    let me = game.id("PL!HS-bp6-025-L");
    // The live card is not a stage member; the 2-or-more gate counts these two.
    game.state.player1.stage.stage = [game.new_id(FILLER), game.new_id(FILLER), -1];
    let too_high = game.new_id(HASU_LIVE_4); // score 4, first in the discard
    let legal = game.new_id("PL!HS-bp6-026-L"); // score 3
    game.state.player1.waitroom.cards.push(too_high);
    game.state.player1.waitroom.cards.push(legal);

    fire_trigger(
        &mut game,
        me,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    take(&mut game);

    assert!(
        game.state.player1.hand.cards.contains(&legal),
        "「スコア３以下のライブカードを1枚手札に加える」"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&too_high),
        "score 4 fails the printed ceiling"
    );

    // One member only: the 2-or-more gate is false.
    let mut control = setup();
    let me2 = control.id("PL!HS-bp6-025-L");
    control.state.player1.stage.stage = [control.new_id(FILLER), -1, -1];
    let card2 = control.new_id(MUS_LIVE_1);
    control.state.player1.waitroom.cards.push(card2);
    fire_trigger(
        &mut control,
        me2,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert!(!control.has_pending_choice());
    assert!(control.state.player1.waitroom.cards.contains(&card2));
}

#[test]
fn sp_bp7_028_live_success_scores_with_a_liella_reveal() {
    // 「すべて『Liella!』」: every revealed card is Liella! -> +1 score.
    let mut game = setup();
    let me = game.id("PL!SP-bp7-028-L");
    game.state.player1.stage.stage = [me, -1, -1];
    for _ in 0..2 {
        game.state.push_revealed_card(game.new_id("PL!SP-bp1-013-N"), None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    }
    fire_trigger(
        &mut game,
        me,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert_eq!(
        game.state.mods.get_score_modifier(me),
        1,
        "all reveals 『Liella!』 → +1 score"
    );
}

#[test]
fn sp_bp7_028_live_success_mixed_reveal_scores_nothing() {
    // One μ's card among the reveals breaks 「すべて『Liella!』」.
    let mut game = setup();
    let me = game.id("PL!SP-bp7-028-L");
    game.state.player1.stage.stage = [me, -1, -1];
    game.state.push_revealed_card(game.new_id("PL!SP-bp1-013-N"), None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state.push_revealed_card(game.new_id(FILLER), None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    fire_trigger(
        &mut game,
        me,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert_eq!(
        game.state.mods.get_score_modifier(me),
        0,
        "mixed reveal breaks the all-Liella! gate → no score"
    );
}

#[test]
fn sp_bp7_028_live_success_empty_reveal_still_scores() {
    // No yell reveal at all: the universal is vacuously true over an
    // empty pool — the repo's settled reading for 「すべて」/「〜のみ」
    // (pb2-024 empty-stage and pb2-037-L empty-reveal pins).
    let mut game = setup();
    let me = game.id("PL!SP-bp7-028-L");
    game.state.player1.stage.stage = [me, -1, -1];
    assert_eq!(game.state.revealed_cards.len(), 0, "fixture: empty reveal");
    fire_trigger(
        &mut game,
        me,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    assert_eq!(
        game.state.mods.get_score_modifier(me),
        1,
        "empty reveal vacuously satisfies すべて『Liella!』 -> +1 (pb2-037 reading)"
    );
}


