//! D5 — 黒澤ダイヤ `PL!S-pb1-013-N`.
//!
//! Printed: 「手札を1枚控え室に置いてもよい。自分のデッキの上からカードを4枚見る。
//! その中からハートにheart04を2個以上持つ**メンバーカード**か、必要ハートに
//! heart04を2以上含む**ライブカード**を1枚公開して手札に加えてもよい。
//! 残りを控え室に置く。」
//!
//! The parse collapses the two branches into one `select_cards` node
//! (`heart_colors: [heart04]`, `heart_color_count: 2`, `or_card_types`).
//! That is *behaviourally* two branches: the engine reads `base_heart` for
//! members and falls back to `need_heart` for lives, and the count threshold
//! uses `max(base, need)` (`ability/util.rs::card_matches_heart_colors`,
//! `heart_count_for_threshold`). Live cards carry no `base_heart`, so an owned
//! heart can never satisfy the live branch, and a required heart can never
//! satisfy the member branch.
//!
//! These tests pin that equivalence through the engine — one test per branch
//! plus one below-threshold rejection per branch, so a future parser change
//! that really did merge the sources would fail here.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

fn setup(game: &mut TestGame, top_cards: Vec<i16>) -> i16 {
    let card = game.id("PL!S-pb1-013-N");
    game.assert_card_identity(card, "PL!S-pb1-013-N");
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(card);
    game.state.player1.main_deck.cards.clear();
    for cid in top_cards {
        game.state.player1.main_deck.cards.push(cid);
    }
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    card
}

fn pay_optional_cost(game: &mut TestGame) {
    assert!(
        game.has_pending_choice(),
        "optional discard-from-hand cost prompt expected"
    );
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "expected SelectCard cost prompt (zone=hand, allow_skip)"
    );
    game.select_indices(&[0]);
}

/// Member branch: owned (base) heart04 = 2 → selectable.
#[test]
fn diamond_takes_member_with_two_owned_heart04() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member = game.id("PL!HS-PR-001-PR");
    game.assert_card_identity(member, "PL!HS-PR-001-PR");
    assert_eq!(
        game.db
            .get_card(member)
            .and_then(|c| c.base_heart.as_ref())
            .map_or(0, |h| {
                *h.hearts
                    .get(&rabuka_engine::card::parse_heart_color("heart04"))
                    .unwrap_or(&0)
            }),
        2,
        "precondition: the member must print base heart04 = 2"
    );

    game.give_energy(10);
    game.state.player1.stage.stage = [-1, -1, -1];
    let card = setup(&mut game, vec![member]);
    let fodder = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(fodder);
    game.play_to_stage(card, MemberArea::Center);
    pay_optional_cost(&mut game);

    // or_card_types order: [live_card, member_card] → index 1 is the member branch.
    game.select_option(1);
    assert!(
        game.has_pending_choice(),
        "an eligible member must be offered for selection"
    );
    game.select_indices(&[0]);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(
        game.state.player1.hand.cards.contains(&member),
        "member with base heart04 = 2 must reach hand (hand={:?})",
        game.state.player1.hand.cards
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&member),
        "the selected member must not be discarded as a remainder"
    );
}

/// Live branch: required (need) heart04 = 2 → selectable.
#[test]
fn diamond_takes_live_with_two_required_heart04() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let live = game.id("PL!HS-PR-028-PR");
    game.assert_card_identity(live, "PL!HS-PR-028-PR");
    assert_eq!(
        game.db
            .get_card(live)
            .and_then(|c| c.need_heart.as_ref())
            .map_or(0, |h| {
                *h.hearts
                    .get(&rabuka_engine::card::parse_heart_color("heart04"))
                    .unwrap_or(&0)
            }),
        2,
        "precondition: the live must print need heart04 = 2"
    );

    game.give_energy(10);
    game.state.player1.stage.stage = [-1, -1, -1];
    let card = setup(&mut game, vec![live]);
    let fodder = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(fodder);
    game.play_to_stage(card, MemberArea::Center);
    pay_optional_cost(&mut game);

    // or_card_types order: [live_card, member_card] → index 0 is the live branch.
    game.select_option(0);
    assert!(
        game.has_pending_choice(),
        "an eligible live must be offered for selection"
    );
    game.select_indices(&[0]);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(
        game.state.player1.hand.cards.contains(&live),
        "live with need heart04 = 2 must reach hand (hand={:?})",
        game.state.player1.hand.cards
    );
}

/// Member branch: owned (base) heart04 = 1 → below the printed 2, rejected.
#[test]
fn diamond_rejects_member_with_one_owned_heart04() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let member = game.id("PL!HS-PR-002-PR");
    game.assert_card_identity(member, "PL!HS-PR-002-PR");
    assert_eq!(
        game.db
            .get_card(member)
            .and_then(|c| c.base_heart.as_ref())
            .map_or(0, |h| {
                *h.hearts
                    .get(&rabuka_engine::card::parse_heart_color("heart04"))
                    .unwrap_or(&0)
            }),
        1,
        "precondition: the member must print base heart04 = 1"
    );

    game.give_energy(10);
    game.state.player1.stage.stage = [-1, -1, -1];
    let card = setup(&mut game, vec![member]);
    let fodder = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(fodder);
    game.play_to_stage(card, MemberArea::Center);
    pay_optional_cost(&mut game);

    game.select_option(1);
    assert!(
        !game.has_pending_choice(),
        "base heart04 = 1 is below 「2個以上」, so the member branch has no candidate"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&member),
        "the sub-threshold member must not reach hand"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&member),
        "残りを控え室に置く — the looked-at card must be accounted for (waitroom={:?})",
        game.state.player1.waitroom.cards
    );
}

/// Live branch: required (need) heart04 = 1 → below the printed 2, rejected.
#[test]
fn diamond_rejects_live_with_one_required_heart04() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let live = game.id("PL!HS-bp2-019-L");
    game.assert_card_identity(live, "PL!HS-bp2-019-L");
    assert_eq!(
        game.db
            .get_card(live)
            .and_then(|c| c.need_heart.as_ref())
            .map_or(0, |h| {
                *h.hearts
                    .get(&rabuka_engine::card::parse_heart_color("heart04"))
                    .unwrap_or(&0)
            }),
        1,
        "precondition: the live must print need heart04 = 1"
    );

    game.give_energy(10);
    game.state.player1.stage.stage = [-1, -1, -1];
    let card = setup(&mut game, vec![live]);
    let fodder = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(fodder);
    game.play_to_stage(card, MemberArea::Center);
    pay_optional_cost(&mut game);

    game.select_option(0);
    assert!(
        !game.has_pending_choice(),
        "need heart04 = 1 is below 「2以上含む」, so the live branch has no candidate"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&live),
        "the sub-threshold live must not reach hand"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&live),
        "残りを控え室に置く — the looked-at live must be accounted for (waitroom={:?})",
        game.state.player1.waitroom.cards
    );
}
