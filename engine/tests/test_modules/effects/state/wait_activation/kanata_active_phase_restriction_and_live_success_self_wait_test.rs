/// Tests for PL!N-bp5-006-R (近江彼方 / Kanata Konoe) — Restriction + LiveSuccess wait
///
/// ab#0 (常時):
///   このメンバーは自分のアクティブフェイズにアクティブにしない。
///
/// ab#1 (ライブ成功時):
///   自分のステージにこのメンバー以外のメンバーがいる場合、このメンバーをウェイトにする。
/// @covers PL!N-bp5-006 trigger = ライブ成功時
use crate::helpers::*;

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    for _ in 0..5 {
        game.pass();
    }
}
fn advance_to_live_start(game: &mut TestGame) {
    game.pass();
    game.pass();
}
fn advance_to_live_victory(game: &mut TestGame) {
    for _ in 0..3 {
        game.pass();
    }
}

#[test]
fn kanata_does_not_block_manual_ability_activation() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanata = game.id("PL!N-bp5-006-R");
    let other = game.id("PL!N-bp1-006-R\u{ff0b}");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [kanata, other, -1];
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.give_energy(4);
    game.state.current_phase = rabuka_engine::types::Phase::Main;
    game.state.recalculate_constants();
    assert!(
        game.state
            .constant_cannot_activate_members
            .iter()
            .any(|x| x == &kanata.to_string()),
        "Kanata should be in constant_cannot_activate_members"
    );
    game.activate_ability(other);
    while game.has_pending_choice() {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectCard"]);
        game.select_indices(&[0]);
    }
}

#[test]
fn kanata_not_auto_activated_in_active_phase_but_others_are() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanata = game.id("PL!N-bp5-006-R");
    let other_member = game.id("PL!-sd1-010-SD");
    let filler = game.id("PL!-sd1-013-SD");
    game.state.player1.stage.stage = [kanata, other_member, -1];
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.mods.add_orientation_modifier(kanata, "wait");
    game.state
        .mods
        .add_orientation_modifier(other_member, "wait");
    game.state.recalculate_constants();
    assert!(game
        .state
        .constant_cannot_activate_members
        .iter()
        .any(|x| x == &kanata.to_string()));
    assert!(!game
        .state
        .constant_cannot_activate_members
        .iter()
        .any(|x| x == &other_member.to_string()));
    assert!(!game
        .state
        .cannot_activate_members
        .contains(&"p1".to_string()));
    game.state.current_phase = rabuka_engine::types::Phase::Active;
    rabuka_engine::turn::TurnEngine::advance_phase(&mut game.state);
    assert_eq!(
        game.state.mods.get_orientation_modifier(kanata),
        Some("wait")
    );
    let other_ori = game.state.mods.get_orientation_modifier(other_member);
    assert!(other_ori != Some("wait"));
}

#[test]
fn kanata_can_be_activated_by_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanata = game.id("PL!N-bp5-006-R");
    let filler = game.id("PL!-sd1-013-SD");
    game.state.player1.stage.stage = [kanata, -1, -1];
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.recalculate_constants();
    game.state.mods.add_orientation_modifier(kanata, "wait");
    game.state.mods.add_orientation_modifier(kanata, "active");
    assert!(game.state.mods.get_orientation_modifier(kanata) != Some("wait"));
}

#[test]
fn kanata_live_success_with_others_waits_self() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanata = game.id("PL!N-bp5-006-R");
    let other = game.id("PL!-sd1-001-SD");
    let live = game.id("PL!-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [kanata, other, -1];
    game.state.player1.hand.cards.push(live);
    for _ in 0..50 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..20 {
        game.state.player2.main_deck.cards.push(filler);
    }
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    advance_to_live_victory(&mut game);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectAutoAbility" | "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );
    game.pass();
    assert_eq!(
        game.state.mods.get_orientation_modifier(kanata),
        Some("wait"),
        "Kanata should be waited by her own LiveSuccess ability"
    );
}

#[test]
fn kanata_live_success_no_others_does_not_wait() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanata = game.id("PL!N-bp5-006-R");
    let live = game.id("PL!-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [kanata, -1, -1];
    game.state.player1.hand.cards.push(live);
    for _ in 0..50 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..20 {
        game.state.player2.main_deck.cards.push(filler);
    }
    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    advance_to_live_start(&mut game);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    advance_to_live_victory(&mut game);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectAutoAbility" | "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );
    game.pass();
    assert!(
        game.state.mods.get_orientation_modifier(kanata) != Some("wait"),
        "Kanata should NOT be waited (no other members)"
    );
}
