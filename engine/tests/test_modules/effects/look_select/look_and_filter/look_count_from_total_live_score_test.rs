/// Tests for PL!-bp5-001-R＋ / P / AR / SEC (高坂穂乃果) ab#0 — LiveSuccess:
///   手札を1枚控え室に置いてもよい：自分のデッキの上から、自分のライブの
///   合計スコアに2を足した数に等しい枚数見る。その中からカードを1枚手札に加える。
///   残りを控え室に置く。
///
/// Ability: [LiveSuccess] You may discard 1 card from hand:
///   Look at (your total live score + 2) cards from top of deck.
///   Add 1 card to hand, send the rest to waitroom.
///
/// Key behavior: dynamic_count references "total_live_score" + calculation "add" 2.
///   total_live_score = sum of scores of cards in live_card_zone (NOT success zone).
///   BUG WAS: resolve_dynamic_count read from success_live_card_zone which is empty
///   during a live — should read from live_card_zone.
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn trigger_live_success(game: &mut TestGame, card_id: i16) {
    fire_trigger(
        game,
        card_id,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
}

/// Setup: Honoka on stage, hand cards, deck filled with known filler cards.
/// Returns (honoka_id, deck_before_count).
fn setup_honoka(
    game: &mut TestGame,
    honoka_card_no: &str,
    hand_count: usize,
    deck_count: usize,
) -> (i16, usize) {
    let honoka = game.id(honoka_card_no);
    let filler = game.id_ref("PL!-sd1-010-SD");

    game.state.player1.stage.stage[0] = honoka;

    for _ in 0..hand_count {
        game.state
            .player1
            .hand
            .cards
            .push(game.id("PL!-sd1-010-SD"));
    }

    game.state.player1.main_deck.cards.clear();
    for _ in 0..deck_count {
        game.state.player1.main_deck.cards.push(filler);
    }

    let deck_before = game.state.player1.main_deck.cards.len();
    (honoka, deck_before)
}

/// Pay the optional cost. OBSERVED on every variant: the cost is offered
/// directly as a skippable SelectCard ("Select 1 card(s) from hand
/// (or skip)") — no SelectTarget gate precedes it.
fn pay_optional_cost(game: &mut TestGame) {
    assert!(game.has_pending_choice(), "Should have cost choice");
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "expected SelectCard skippable discard-cost prompt"
    );
    game.select_indices(&[0]);
}

/// Pay cost and return the looked_at_cards count.
fn pay_cost_and_get_look_count(game: &mut TestGame) -> usize {
    pay_optional_cost(game);
    assert!(
        game.has_pending_choice(),
        "Should have look_and_select choice after paying cost"
    );
    game.state.looked_at_cards.len()
}

/// Answer the outstanding looked_at pick with [0], then drain any trailing
/// SelectAutoAbility prompts.
fn drain_after_look(game: &mut TestGame) {
    assert!(
        game.has_pending_choice(),
        "looked_at pick must still be pending"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "expected SelectCard looked_at prompt"
    );
    game.select_indices(&[0]);
    while game.has_pending_choice() {
        let ct = game.pending_choice_type();
        match ct.as_deref() {
            Some("SelectAutoAbility") => {
                game.select_indices(&[]);
            }
            _ => break,
        }
    }
}

/// Skip the optional cost entirely. OBSERVED: skippable SelectCard; the
/// empty answer declines.
fn skip_optional_cost(game: &mut TestGame) {
    assert!(game.has_pending_choice(), "Should have cost choice");
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "expected SelectCard skippable discard-cost prompt"
    );
    game.select_indices(&[]);
}

// ---------------------------------------------------------------------------
// Test: score=1 → look at 3 (1+2)
// ---------------------------------------------------------------------------

#[test]
fn honoka_bp5_score_1_looks_at_3() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (honoka, deck_before) = setup_honoka(&mut game, "PL!-bp5-001-R\u{ff0b}", 3, 20);

    let live = game.id("PL!-sd1-019-SD"); // score=1
    game.state.player1.live_card_zone.cards.push(live);

    trigger_live_success(&mut game, honoka);
    let looked = pay_cost_and_get_look_count(&mut game);
    assert_eq!(looked, 3, "score=1 → 1+2 = 3 cards looked at");

    drain_after_look(&mut game);

    // hand: 3 start - 1 cost + 1 picked = 3
    assert_eq!(game.state.player1.hand.cards.len(), 3);
    // waitroom: 2 remaining looked_at + 1 cost = 3
    assert_eq!(game.state.player1.waitroom.cards.len(), 3);
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before - 3);
    assert!(game.state.player1.stage.stage.contains(&honoka));
}

// ---------------------------------------------------------------------------
// Test: score=2 → look at 4 (2+2)
// ---------------------------------------------------------------------------

fn perform_honoka_score_two_live() -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let deck: Vec<i16> = (0..30).map(|_| game.id("PL!-sd1-010-SD")).collect();
    let opponent_deck: Vec<i16> = (0..10).map(|_| game.id("PL!-sd1-010-SD")).collect();
    game.state.player1.main_deck.cards = deck.into();
    game.state.player2.main_deck.cards = opponent_deck.into();
    let honoka = game.id("PL!-bp5-001-R\u{ff0b}");
    let rin = game.id("PL!-sd1-014-SD");
    let live = game.id("PL!-sd1-020-SD");
    let cost = game.id("PL!-sd1-017-SD");
    game.add_to_hand(honoka);
    game.add_to_hand(rin);
    game.add_to_hand(live);
    game.add_to_hand(cost);
    game.give_energy(13);
    game.play_to_stage(honoka, rabuka_engine::zones::MemberArea::Center);
    game.play_to_stage(rin, rabuka_engine::zones::MemberArea::LeftSide);
    assert!(!game.has_pending_choice());
    for _ in 0..5 {
        game.pass();
        assert!(!game.has_pending_choice());
    }
    game.set_live_card(live);
    for _ in 0..4 {
        game.pass();
        assert!(!game.has_pending_choice());
    }
    game.pass();
    game.assert_select_card("hand", 1, true);
    assert!(game.state.player1.stage.stage.contains(&honoka));
    assert_eq!(game.state.player1.live_card_zone.cards.as_slice(), &[live]);
    assert!(game.state.player1.success_live_card_zone.cards.is_empty());
    (game, live)
}

#[test]
fn honoka_bp5_score_2_looks_at_4() {
    let (mut game, live) = perform_honoka_score_two_live();
    let deck = game.state.player1.main_deck.cards.to_vec();
    let mut hand = game.state.player1.hand.cards.to_vec();
    let mut waitroom = game.state.player1.waitroom.cards.to_vec();
    let opponent_deck = game.state.player2.main_deck.cards.clone();
    let opponent_hand = game.state.player2.hand.cards.clone();
    let cost = hand.remove(0);
    game.select_indices(&[0]);
    waitroom.push(cost);
    game.assert_select_card("looked_at", 1, false);
    assert_eq!(game.state.looked_at_cards.as_slice(), &deck[..4]);
    assert_eq!(game.state.player1.hand.cards.as_slice(), hand.as_slice());
    assert_eq!(game.state.player1.waitroom.cards.as_slice(), waitroom.as_slice());
    game.select_indices(&[2]);
    hand.push(deck[2]);
    waitroom.extend([deck[0], deck[1], deck[3]]);
    assert!(!game.has_pending_choice());
    assert!(game.state.looked_at_cards.is_empty());
    assert_eq!(game.state.player1.hand.cards.as_slice(), hand.as_slice());
    assert_eq!(game.state.player1.waitroom.cards.as_slice(), waitroom.as_slice());
    assert_eq!(game.state.player1.main_deck.cards.as_slice(), &deck[4..]);
    assert_eq!(game.state.player2.main_deck.cards, opponent_deck);
    assert_eq!(game.state.player2.hand.cards, opponent_hand);
    game.pass();
    assert_eq!(game.state.player1.success_live_card_zone.cards.as_slice(), &[live]);
}

#[test]
fn honoka_bp5_failed_live_never_offers_discard_or_inspection() {
    let mut game = TestGame::new(load_real_database());
    let deck: Vec<i16> = (0..30).map(|_| game.id("PL!-sd1-010-SD")).collect();
    let opponent_deck: Vec<i16> = (0..10).map(|_| game.id("PL!-sd1-010-SD")).collect();
    game.state.player1.main_deck.cards = deck.into();
    game.state.player2.main_deck.cards = opponent_deck.into();
    let honoka = game.id("PL!-bp5-001-R\u{ff0b}");
    let live = game.id("PL!-sd1-020-SD");
    let cost = game.id("PL!-sd1-017-SD");
    game.add_to_hand(honoka);
    game.add_to_hand(live);
    game.add_to_hand(cost);
    game.give_energy(4);
    game.play_to_stage(honoka, rabuka_engine::zones::MemberArea::Center);
    for _ in 0..5 {
        game.pass();
        assert!(!game.has_pending_choice());
    }
    game.set_live_card(live);
    game.pass();
    game.pass();
    let deck_before = game.state.player1.main_deck.cards.to_vec();
    let hand_before = game.state.player1.hand.cards.clone();
    let mut expected_waitroom = game.state.player1.waitroom.cards.to_vec();
    expected_waitroom.push(live);
    expected_waitroom.extend_from_slice(&deck_before[..2]);
    for _ in 0..4 {
        game.pass();
        assert!(!game.has_pending_choice());
        assert!(game.state.looked_at_cards.is_empty());
    }
    assert_eq!(game.state.player1.hand.cards, hand_before);
    assert!(game.state.player1.hand.cards.contains(&cost));
    assert_eq!(game.state.player1.main_deck.cards.as_slice(), &deck_before[2..]);
    let mut actual_waitroom = game.state.player1.waitroom.cards.to_vec();
    actual_waitroom.sort_unstable();
    expected_waitroom.sort_unstable();
    assert_eq!(actual_waitroom, expected_waitroom);
    assert!(game.state.player1.live_card_zone.cards.is_empty());
    assert!(game.state.player1.success_live_card_zone.cards.is_empty());
    assert!(game.state.player1.stage.stage.contains(&honoka));
}

#[test]
fn honoka_bp5_success_declined_cost_preserves_hand_and_deck() {
    let (mut game, live) = perform_honoka_score_two_live();
    let deck = game.state.player1.main_deck.cards.clone();
    let hand = game.state.player1.hand.cards.clone();
    let waitroom = game.state.player1.waitroom.cards.clone();
    game.select_indices(&[]);
    assert!(!game.has_pending_choice());
    assert!(game.state.looked_at_cards.is_empty());
    assert_eq!(game.state.player1.main_deck.cards, deck);
    assert_eq!(game.state.player1.hand.cards, hand);
    assert_eq!(game.state.player1.waitroom.cards, waitroom);
    game.pass();
    assert_eq!(game.state.player1.success_live_card_zone.cards.as_slice(), &[live]);
}

// ---------------------------------------------------------------------------
// Test: score=1+2=3 → look at 5 (3+2)
// ---------------------------------------------------------------------------

#[test]
fn honoka_bp5_score_3_looks_at_5() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (honoka, deck_before) = setup_honoka(&mut game, "PL!-bp5-001-R\u{ff0b}", 3, 20);

    let live1 = game.id("PL!-sd1-019-SD"); // score=1
    let live2 = game.id("PL!-sd1-020-SD"); // score=2
    game.state.player1.live_card_zone.cards.push(live1);
    game.state.player1.live_card_zone.cards.push(live2);

    trigger_live_success(&mut game, honoka);
    let looked = pay_cost_and_get_look_count(&mut game);
    assert_eq!(looked, 5, "score=1+2=3 → 3+2 = 5 cards looked at");

    drain_after_look(&mut game);

    assert_eq!(game.state.player1.hand.cards.len(), 3);
    assert_eq!(game.state.player1.waitroom.cards.len(), 5);
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before - 5);
}

// ---------------------------------------------------------------------------
// Test: score=0 (empty live zone) → look at 2 (0+2)
// ---------------------------------------------------------------------------

#[test]
fn honoka_bp5_score_0_looks_at_2() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (honoka, deck_before) = setup_honoka(&mut game, "PL!-bp5-001-R\u{ff0b}", 3, 20);

    trigger_live_success(&mut game, honoka);
    let looked = pay_cost_and_get_look_count(&mut game);
    assert_eq!(looked, 2, "score=0 → 0+2 = 2 cards looked at");

    drain_after_look(&mut game);

    assert_eq!(game.state.player1.hand.cards.len(), 3);
    assert_eq!(game.state.player1.waitroom.cards.len(), 2);
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before - 2);
}

// ---------------------------------------------------------------------------
// Test: score=4 (4x score=1 cards) → look at 6 (4+2)
// ---------------------------------------------------------------------------

#[test]
fn honoka_bp5_score_4_looks_at_6() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (honoka, deck_before) = setup_honoka(&mut game, "PL!-bp5-001-R\u{ff0b}", 3, 20);

    for _ in 0..4 {
        let live = game.id("PL!-sd1-019-SD"); // score=1
        game.state.player1.live_card_zone.cards.push(live);
    }

    trigger_live_success(&mut game, honoka);
    let looked = pay_cost_and_get_look_count(&mut game);
    assert_eq!(looked, 6, "score=4 → 4+2 = 6 cards looked at");

    drain_after_look(&mut game);

    assert_eq!(game.state.player1.hand.cards.len(), 3);
    assert_eq!(game.state.player1.waitroom.cards.len(), 6);
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before - 6);
}

// ---------------------------------------------------------------------------
// Test: skip optional cost → effect does not fire
// ---------------------------------------------------------------------------

#[test]
fn honoka_bp5_skip_cost_no_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (honoka, _) = setup_honoka(&mut game, "PL!-bp5-001-R\u{ff0b}", 3, 20);

    let live = game.id("PL!-sd1-019-SD");
    game.state.player1.live_card_zone.cards.push(live);

    trigger_live_success(&mut game, honoka);
    skip_optional_cost(&mut game);

    assert!(
        !game.has_pending_choice(),
        "No more choices after skipping cost"
    );
    assert_eq!(game.state.player1.main_deck.cards.len(), 20);
    assert_eq!(game.state.player1.hand.cards.len(), 3);
    assert!(game.state.looked_at_cards.is_empty());
}

// ---------------------------------------------------------------------------
// Test: deck has fewer cards than score+2 → refresh mid-look
// ---------------------------------------------------------------------------

#[test]
fn honoka_bp5_deck_refresh_during_look() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (honoka, _) = setup_honoka(&mut game, "PL!-bp5-001-R\u{ff0b}", 3, 1);

    let live = game.id("PL!-sd1-019-SD"); // score=1 → look at 3
    game.state.player1.live_card_zone.cards.push(live);

    for _ in 0..5 {
        game.state
            .player1
            .waitroom
            .cards
            .push(game.id("PL!-sd1-010-SD"));
    }

    trigger_live_success(&mut game, honoka);
    let looked = pay_cost_and_get_look_count(&mut game);
    assert_eq!(looked, 3, "Even with refresh, should look at 3 cards");

    drain_after_look(&mut game);

    assert_eq!(game.state.player1.hand.cards.len(), 3);
    assert!(game.state.player1.waitroom.cards.len() >= 2);
}

// ---------------------------------------------------------------------------
// Test: each rarity variant works (R+, P, AR, SEC)
// ---------------------------------------------------------------------------

#[test]
fn honoka_bp5_rplus_variant() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (honoka, _) = setup_honoka(&mut game, "PL!-bp5-001-R\u{ff0b}", 3, 20);

    let live = game.id("PL!-sd1-019-SD");
    game.state.player1.live_card_zone.cards.push(live);

    trigger_live_success(&mut game, honoka);
    let looked = pay_cost_and_get_look_count(&mut game);
    assert_eq!(looked, 3, "R+ variant: score=1 → look at 3");
}

#[test]
fn honoka_bp5_p_variant() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (honoka, _) = setup_honoka(&mut game, "PL!-bp5-001-P", 3, 20);

    let live = game.id("PL!-sd1-019-SD");
    game.state.player1.live_card_zone.cards.push(live);

    trigger_live_success(&mut game, honoka);
    let looked = pay_cost_and_get_look_count(&mut game);
    assert_eq!(looked, 3, "P variant: score=1 → look at 3");
}

#[test]
fn honoka_bp5_ar_variant() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (honoka, _) = setup_honoka(&mut game, "PL!-bp5-001-AR", 3, 20);

    let live = game.id("PL!-sd1-019-SD");
    game.state.player1.live_card_zone.cards.push(live);

    trigger_live_success(&mut game, honoka);
    let looked = pay_cost_and_get_look_count(&mut game);
    assert_eq!(looked, 3, "AR variant: score=1 → look at 3");
}

#[test]
fn honoka_bp5_sec_variant() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (honoka, _) = setup_honoka(&mut game, "PL!-bp5-001-SEC", 3, 20);

    let live = game.id("PL!-sd1-019-SD");
    game.state.player1.live_card_zone.cards.push(live);

    trigger_live_success(&mut game, honoka);
    let looked = pay_cost_and_get_look_count(&mut game);
    assert_eq!(looked, 3, "SEC variant: score=1 → look at 3");
}
