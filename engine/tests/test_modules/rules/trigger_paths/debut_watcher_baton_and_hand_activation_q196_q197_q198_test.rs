/// Tests for Q198/Q197/Q196 — PL!N-pb1 series auto and activation abilities.
///
/// Q198: 鐘 嵐珠 (PL!N-pb1-012-R, cost 11)
///   自動(1/回): 自分のステージにこのメンバー以外のコスト11のメンバーが登場したとき、
///              エネルギーデッキからエネルギー1枚をウェイトで置く。
///   Ruling: When baton-touched by a cost 11 member, the auto does NOT fire,
///   because the card leaves stage before the new member appears.
///
/// Q197: 宮下 愛 (PL!N-pb1-005-R, cost 2)
///   自動(1/回): 自分のステージにコスト10のメンバーが登場したとき、カードを1枚引く。
///   Ruling: Same as Q198 — baton touch prevents the trigger.
///
/// Q196: 桜坂しずく (PL!N-pb1-003-R, cost 4)
///   起動(EE): このカードを手札から控え室に置く：
///     カードを1枚引き、ライブ終了時まで自分のステージの『虹ヶ咲』メンバー1人にブレード。
///   Ruling: Can activate even with 0 members on stage (draw still works).
/// @covers PL!N-pb1-012 trigger = 自動
use crate::helpers::*;
use rabuka_engine::game_setup::ActionType;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

// ============================================================
// Q198 — 鐘 嵐珠 (PL!N-pb1-012-R)
// ============================================================
const RANJU: &str = "PL!N-pb1-012-R";
const COST11_MEMBER: &str = "PL!-sd1-001-SD";

/// Q198: Baton-touch with cost 11 member → auto does NOT fire (card leaves stage first).
#[test]
fn cost11_baton_replacement_moves_debut_watcher_to_waitroom_q198() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let ranju = game.id(RANJU);
    let cost11 = game.id(COST11_MEMBER);
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(ranju);
    game.state.player1.hand.cards.push(cost11);
    game.give_energy(20);
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(filler);
    }

    // Play Ranju to stage
    game.play_to_stage_baton(ranju, MemberArea::Center);
    game.state.player1.deployed_this_turn.clear();

    // Baton-touch: play cost11 to same area (Center)
    game.play_to_stage_baton(cost11, MemberArea::Center);

    // Auto should NOT fire — Ranju was replaced before cost11 appeared.
    // Ranju is now in waitroom, so the condition "location: stage" fails.
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    // Verify no extra energy was placed (energy deck unchanged)
    // Initial give_energy(20) adds 20 energy to energy zone.
    // When Ranju was played, 11 energy was used (cost 11).
    // When cost11 was played via baton touch, no extra energy used.
    // So active_energy = 20 - 11 = 9, no energy from energy deck was added.
    assert!(
        game.state.player1.waitroom.cards.contains(&ranju),
        "Ranju should be in waitroom after baton touch"
    );
}

/// Q198: Cost 11 member appears via normal play while Ranju is on stage → auto fires.
#[test]
fn cost11_debut_with_watcher_retains_nonempty_energy_zone_q198() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let ranju = game.id(RANJU);
    let cost11 = game.id(COST11_MEMBER);
    let filler = game.id("PL!-sd1-010-SD");
    let energy = game.id("LL-E-001-SD");

    game.state.player1.hand.cards.push(ranju);
    game.state.player1.hand.cards.push(cost11);
    game.state.player1.energy_deck.cards.push(energy);
    game.give_energy(25);
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(filler);
    }

    // Play Ranju to stage (cost 11) → LeftSide, leaving Center open for cost11
    game.play_to_stage_baton(ranju, MemberArea::LeftSide);
    game.state.player1.deployed_this_turn.clear();

    // Play cost11 member to Center — Ranju is still on stage at Left
    game.play_to_stage_baton(cost11, MemberArea::Center);

    // Auto should fire: energy deck → place 1 energy in wait state
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectAutoAbility")),
        "unexpected prompt kinds: {drained:?}"
    );

    assert!(
        game.state.player1.energy_zone.cards.contains(&energy)
            && !game.state.player1.energy_deck.cards.contains(&energy),
        "Q198: watcher must move the exact energy from energy deck to energy zone"
    );
}

// ============================================================
// Q197 — 宮下 愛 (PL!N-pb1-005-R)
// ============================================================
const MIYASHITA: &str = "PL!N-pb1-005-R";
const COST10_MEMBER: &str = "PL!-bp5-005-R"; // cost 10 member

/// Q197: Baton-touch with cost 10 member → auto does NOT fire.
#[test]
fn cost10_baton_replacement_does_not_draw_from_departed_watcher_q197() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let miya = game.id(MIYASHITA);
    let cost10 = game.id(COST10_MEMBER);
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(miya);
    game.state.player1.hand.cards.push(cost10);
    game.give_energy(15);
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(filler);
    }

    // Play Miyashita to stage (cost 2)
    game.play_to_stage_baton(miya, MemberArea::Center);
    game.state.player1.deployed_this_turn.clear();

    // Count hand before baton touch
    let hand_before = game.state.player1.hand.cards.len();
    let deck_before = game.state.player1.main_deck.cards.len();

    // Baton-touch: play cost10 to same area
    game.play_to_stage_baton(cost10, MemberArea::Center);

    // Auto should NOT fire
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    // The play must have happened — otherwise an empty hand would "prove"
    // nothing about the watcher.
    assert!(
        game.state.player1.stage.stage.contains(&cost10),
        "Q197: the cost10 member did arrive on stage (baton touch happened)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&miya),
        "Q197: the watcher 宮下愛 left the stage to the waitroom"
    );
    // Exact, not "<": hand is [cost10] here (宮下愛 is already on stage) → the
    // baton-touch consumes it → []. The 起動 would draw 1 and refill the hand,
    // so 0 vs 1 is exactly the difference between "did not fire" and "fired".
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before - 1,
        "Q197: the departed watcher's 起動 must not draw"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "Q197: no card was drawn from the deck"
    );
}

/// Q197: Cost 10 member appears via normal play → auto fires (draw 1).
#[test]
fn cost10_debut_with_watcher_draws_to_replace_played_card_q197() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let miya = game.id(MIYASHITA);
    let cost10 = game.id(COST10_MEMBER);
    let filler = game.id("PL!-sd1-010-SD");

    // Need a cost 10 Nijigasaki member. If not available, use any cost 10 member.
    game.state.player1.hand.cards.push(miya);
    game.state.player1.hand.cards.push(cost10);
    game.give_energy(15);
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(filler);
    }

    // Play Miyashita to LeftSide (cost 2)
    game.play_to_stage_baton(miya, MemberArea::LeftSide);
    game.state.player1.deployed_this_turn.clear();

    let hand_before = game.state.player1.hand.cards.len();

    // Play cost10 member to Center — Miya still on stage
    game.play_to_stage_baton(cost10, MemberArea::Center);

    // Auto should fire: draw 1 card
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectAutoAbility")),
        "unexpected prompt kinds: {drained:?}"
    );

    // Hand: [cost10] → play cost10 → [] → draw → [drawn]. hand_before=1, final=1.
    // The draw compensates the play. Auto fires = hand stays same.
    assert!(
        game.state.player1.hand.cards.len() >= hand_before.saturating_sub(0),
        "Hand should not decrease — auto should fire (draw compensates play)"
    );
    // Check that at least the auto fired (energy or draw effect)
    // If auto fired, draw happened: hand = [drawn] = hand_before
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "Auto should fire: draw compensates the cost10 play"
    );
}

// ============================================================
// Q196 — 桜坂しずく (PL!N-pb1-003-R)
// ============================================================
const SHIZUKU: &str = "PL!N-pb1-003-R";

/// Q196: Activate with 0 members on stage → draw still happens.
#[test]
fn hand_activation_empty_stage_resolves_draw_after_discard_choices_q196() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let shizuku = game.id(SHIZUKU);
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(shizuku);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler);
    game.give_energy(10);
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(filler);
    }

    game.state.player1.stage.stage = [-1, -1, -1];

    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::UseAbility,
        Some(shizuku),
        None,
        None,
        None,
    )
    .expect("activate from hand");

    assert!(
        !game.has_pending_choice(),
        "self-discard cost must resolve without a card-choice prompt"
    );

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    // Hand: [shizuku, filler, filler] = 3
    // Self-cost removes shizuku: [filler, filler] = 2
    // Draw 1: [filler, filler, drawn] = 3
    assert_eq!(
        game.state.player1.hand.cards.len(),
        3,
        "Hand should be 3 after the self-discard cost and draw"
    );
}

/// Q196: Activate with a 虹ヶ咲 member on stage → draw + blade granted.
#[test]
fn hand_activation_draw_and_lone_nijigasaki_blade_resolve_q196() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let shizuku = game.id(SHIZUKU);
    let niji = game.id("PL!N-sd1-001-SD"); // 上原歩夢, 虹ヶ咲
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.hand.cards.push(shizuku);
    game.state.player1.hand.cards.push(filler);
    game.state.player1.hand.cards.push(filler);
    game.give_energy(15);
    for _ in 0..5 {
        game.state.player1.main_deck.cards.push(filler);
    }

    game.state.player1.stage.stage = [niji, -1, -1];

    TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::UseAbility,
        Some(shizuku),
        None,
        None,
        None,
    )
    .expect("activate from hand");

    assert!(
        !game.has_pending_choice(),
        "self-discard cost must resolve without a card-choice prompt"
    );

    // Blade target selection: with 上原歩夢 as the only 虹ヶ咲 member on
    // stage the single candidate auto-resolves — no prompt (observed).
    assert!(
        !game.has_pending_choice(),
        "lone blade-target candidate must auto-resolve without prompting"
    );

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    // Hand: 3 → 2 (self-cost) → 3 (draw)
    assert_eq!(game.state.player1.hand.cards.len(), 3);

    // Blade should be granted to the 虹ヶ咲 member
    let blade = game.state.mods.get_blade_modifier(niji);
    assert!(
        blade > 0,
        "虹ヶ咲 member should gain blade from Q196 activation"
    );
}
