/// E2E gameplay tests for parser issues Part 2 (Issues 2, 3, 5, 8).
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

// ====================================================================
// Issue 2: PL!S-bp5-003-R (松浦果南) — dynamic count from cost
// Text: 手札のブレードハートを持たないメンバーカードを2枚まで控え室に
// 置いてもよい：自分の控え室から、これにより控え室に置いたカードと
// 同じ枚数の『Aqours』のライブカードを手札に加える。
// Trigger: 登場 (debut)
// Nuance: effect count must LINK to cost count (not hardcoded to 1).
// ====================================================================

#[test]
fn issue2_kanan_discard_1_gain_1() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanan = game.id("PL!S-bp5-003-R");
    let no_blade = game.id("PL!-sd1-011-SD"); // no blade heart, cost 4

    // Kanan in hand, no-blade card in hand, Aqours lives in discard.
    // Two SEPARATE instances: the effect recovers one live per discarded card,
    // so a single id present twice would let a "recover 2" bug pass by handing
    // the same physical card out twice.
    let aqours_live_1 = game.id("PL!S-bp3-019-L");
    let aqours_live_2 = game.new_id("PL!S-bp3-019-L");
    game.assert_same_card_name(aqours_live_1, aqours_live_2, "two copies of one live print");
    assert_ne!(aqours_live_1, aqours_live_2, "two separate card instances");
    game.add_to_hand(kanan);
    game.add_to_hand(no_blade);
    game.add_to_discard(aqours_live_1);
    game.add_to_discard(aqours_live_2);
    game.give_energy(13);

    // Play Kanan to stage → debut triggers → cost choice → effect resolves
    game.play_to_stage(kanan, MemberArea::Center);

    let mut iter = 0;
    while game.has_pending_choice() {
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_indices(&[]);
        } else {
            // Take the first OFFERED action: an any-number cost re-prompts with
            // the remaining matching cards and finally a finish action, so a
            // blind [0] is not always legal.
            game.select_generated(0);
        }
        iter += 1;
        if iter > 20 {
            panic!("infinite loop");
        }
    }

    // 1 discarded → その枚数の『Aqours』のライブカード = exactly 1 gained, and
    // it must be a real card, not the same id twice.
    let lives_in_hand: Vec<i16> = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .copied()
        .filter(|&cid| game.db.get_card(cid).is_some_and(|c| c.is_live()))
        .collect();
    assert_eq!(
        lives_in_hand.len(),
        1,
        "2枚まで控え室に置いた枚数に等しい数のライブカードを得る — discarding 1 \
         must gain exactly 1 live card, got {lives_in_hand:?}"
    );
    assert!(
        game.state.player1.hand.cards.contains(&aqours_live_1)
            || game.state.player1.hand.cards.contains(&aqours_live_2),
        "the gained live must be one of the waitroom's, not a fresh card"
    );
}

#[test]
fn issue2_kanan_discard_2_gain_2_exact_aqours_lives() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanan = game.id("PL!S-bp5-003-R");
    let no_blade_1 = game.id("PL!S-bp2-002-R");
    let no_blade_2 = game.id("PL!-sd1-011-SD");
    let aqours_live_1 = game.id("PL!S-bp3-019-L");
    let aqours_live_2 = game.id("PL!S-PR-022-PR");

    game.add_to_hand(kanan);
    game.add_to_hand(no_blade_1);
    game.add_to_hand(no_blade_2);
    game.add_to_discard(aqours_live_1);
    game.add_to_discard(aqours_live_2);
    game.give_energy(13);

    game.play_to_stage(kanan, MemberArea::Center);

    let mut card_choice = 0;
    while game.has_pending_choice() {
        match game.pending_choice_type().as_deref() {
            Some("SelectAutoAbility") => game.select_indices(&[]),
            Some("SelectCard") => {
                if card_choice == 0 {
                    game.select_indices(&[0, 1]);
                } else {
                    game.select_indices(&[0]);
                }
                card_choice += 1;
            }
            other => panic!("unexpected Kanan choice: {other:?}"),
        }
    }

    let hand = &game.state.player1.hand.cards;
    let live_cards: Vec<_> = hand
        .iter()
        .filter_map(|&card_id| {
            let card = game.db.get_card(card_id)?;
            card.is_live().then_some(card_id)
        })
        .collect();
    let waitroom = &game.state.player1.waitroom.cards;
    assert!(!hand.contains(&no_blade_1));
    assert!(!hand.contains(&no_blade_2));
    assert!(waitroom.contains(&no_blade_1));
    assert!(waitroom.contains(&no_blade_2));
    assert_eq!(live_cards.len(), 2, "Kanan must recover exactly two live cards");
    assert!(live_cards.contains(&aqours_live_1));
    assert!(live_cards.contains(&aqours_live_2));
}

#[test]
fn issue2_kanan_skip_cost_empty_live_gain() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanan = game.id("PL!S-bp5-003-R");

    // Kanan in hand, NO no-blade-heart cards in hand → cost can't be paid
    game.add_to_hand(kanan);
    game.give_energy(13);

    game.play_to_stage(kanan, MemberArea::Center);

    while game.has_pending_choice() {
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_indices(&[]);
        } else {
            game.select_indices(&[0]);
        }
    }

    // No eligible cards to discard → cost skipped → no effect
    let lives = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .filter(|&&cid| game.db.get_card(cid).is_some_and(|c| c.is_live()))
        .count();
    assert_eq!(lives, 0, "2b: no live cards gained when cost skipped");
}

// ====================================================================
// Issue 3: PL!N-PR-003-PR (上原歩夢) — compound AND condition
// Text: 手札をすべて公開する：自分のステージにほかのメンバーがおり、
// かつこれにより公開した手札の中にライブカードがない場合、自分の
// デッキの上からカードを5枚見る。
// Trigger: 起動 (activation), turn 1 use
// Nuance: two conditions joined by AND (compound), NOT a complex
// cause-effect. Both must hold independently.
// ====================================================================

#[test]
fn issue3_ayumu_compound_both_conditions_met() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let ayumu = game.id("PL!N-PR-003-PR");
    let other_member = game.id("PL!N-bp4-001-R");
    // The 5 cards 「自分のデッキの上からカードを5枚見る」 will reveal: one live
    // card on top (the only legal pick) and four members. Distinct ids so the
    // assertions can say WHICH cards moved where.
    let look_live = game.id("PL!-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    // Stage: Ayumu in center, another Niji member beside her → condition (1)
    // 「自分のステージにほかのメンバーがおり」 holds.
    game.state.player1.stage.stage = [ayumu, other_member, -1];
    // Hand: no live card → condition (2) 「公開した手札の中にライブカードがない」 holds.
    game.add_to_hand(game.new_id("PL!-sd1-010-SD"));
    game.give_energy(9); // Ayumu costs 9

    fill_decks(&mut game, filler);
    put_on_deck_top(&mut game, 0, filler);
    put_on_deck_top(&mut game, 0, filler);
    put_on_deck_top(&mut game, 0, filler);
    put_on_deck_top(&mut game, 0, filler);
    put_on_deck_top(&mut game, 0, look_live);
    let deck_before = game.state.player1.main_deck.cards.len();
    let waitroom_before = game.state.player1.waitroom.cards.len();

    // Activate 起動 ability (activation)
    game.activate_ability(ayumu);

    while game.has_pending_choice() {
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_indices(&[]);
        } else {
            game.select_indices(&[0]);
        }
    }

    // Exactly five cards left the deck — the printed 「5枚」, not "some".
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 5,
        "3a: 「自分のデッキの上からカードを5枚見る」 takes exactly 5"
    );
    // The one live card among the five is the only legal pick, and the drain
    // takes option 0 — so it must be the card that reaches hand.
    assert!(
        game.state.player1.hand.cards.contains(&look_live),
        "3a: the revealed live card went to hand"
    );
    // 「残りを控え室に置く」 — the other four.
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        waitroom_before + 4,
        "3a: the 4 non-picked cards went to the waitroom"
    );
}

#[test]
fn issue3_ayumu_live_card_in_hand_blocks_effect() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let ayumu = game.id("PL!N-PR-003-PR");
    let other_member = game.id("PL!N-bp4-001-R");
    let live_card = game.id("PL!-sd1-019-SD");

    // Stage: Ayumu + other member
    game.state.player1.stage.stage = [ayumu, other_member, -1];
    // Hand: HAS a live card → condition (2) FAILS
    game.state.player1.hand.cards.push(live_card);
    game.give_energy(9);

    let deck_before = game.state.player1.main_deck.cards.len();

    game.activate_ability(ayumu);

    while game.has_pending_choice() {
        if game.pending_choice_type().as_deref() == Some("SelectAutoAbility") {
            game.select_indices(&[]);
        } else {
            game.select_indices(&[0]);
        }
    }

    // Condition fails → no look_at → deck unchanged
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "3b: live card in hand blocks ability, deck unchanged"
    );
}

// ====================================================================
// Issue 5: PL!SP-bp2-001-R+ (澁谷かのん) — select ANY Liella! member
// Text: 自分のステージにいる『Liella!』のメンバー1人のすべての
// [ライブ開始時]能力を、ライブ終了時まで、無効にしてもよい。
// Trigger: 登場 (Debut)
// ====================================================================

#[test]
fn issue5_kanon_invalidate_other_liella() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanon = game.id("PL!SP-bp2-001-R\u{ff0b}");
    let target = game.id("PL!SP-sd1-003-SD");
    let recovery = game.id("PL!SP-sd1-001-SD");

    game.state.player1.stage.stage = [target, -1, -1];
    game.state.player1.hand.cards.push(kanon);
    game.state.player1.waitroom.cards.push(recovery);
    game.give_energy(13);

    game.play_to_stage(kanon, MemberArea::Center);
    game.drain_choices_strict(&["SelectCard"], &[0]);

    assert!(game.state.is_ability_invalidated(
        target,
        &rabuka_engine::game_state::AbilityTrigger::LiveStart
    ));
    assert!(game.state.player1.stage.stage.contains(&kanon));
    assert!(game.state.player1.stage.stage.contains(&target));
    assert!(game.state.player1.hand.cards.contains(&recovery));
}

// ====================================================================
// Issue 8: PL!-bp5-001-R+ (高坂穂乃果) — total_live_score + 2
// Text: 自分のデッキの上から、自分のライブの合計スコアに2を足した
// 数に等しい枚数見る。その中から1枚を手札に加える。
// Trigger: ライブ成功時 (LiveSuccess)
// Nuance: dynamic_count references "total_live_score" (not raw Japanese).
//   BUG (fixed): engine checked for "合計スコア" but JSON had "total_live_score",
//   causing dynamic count to always resolve to 2 regardless of actual live score.
// ====================================================================

fn trigger_honoka_live_success(game: &mut TestGame, card_id: i16) {
    let card = game.db.get_card(card_id).unwrap();
    let live_success_ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("ライブ成功時"))
        .expect("Card must have LiveSuccess ability");

    let ability_id = format!("{}_{}", card.card_no, live_success_ab.full_text);
    game.state.trigger_auto_ability(
        ability_id,
        rabuka_engine::core::types::AbilityTrigger::LiveSuccess,
        game.state.player1.id.clone(),
        Some(card.card_no.to_string()),
        Some(card_id),
        None,
        None,
    );
    game.state.activating_card = Some(card_id);
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
}

#[test]
fn issue8_honoka_live_score_dynamic() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let honoka = game.id("PL!-bp5-001-R\u{ff0b}");
    let live = game.id("PL!-sd1-019-SD"); // score=1
    let filler = game.id_ref("PL!-sd1-010-SD");

    // Honoka on stage
    game.state.player1.stage.stage[0] = honoka;
    // Place live card in live_card_zone (the zone total_live_score reads from)
    game.state.player1.live_card_zone.cards.push(live);
    // Add a card to hand so the optional cost can be paid
    let cost_fodder = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(cost_fodder);
    // Fill deck with 20 known filler cards
    game.state.player1.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }
    let deck_before = game.state.player1.main_deck.cards.len();

    // Directly trigger Honoka's LiveSuccess ability
    trigger_honoka_live_success(&mut game, honoka);

    // Process choices: cost (select 1 card from hand), then look_and_select (select 1 from looked_at)
    game.drain_choices_taking(&["SelectAutoAbility", "SelectCard"]);

    // live_score=1 + 2 = 3 cards looked at → 1 to hand, 2 to waitroom
    // Plus the cost fodder (1) was discarded to pay the cost
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "8a: 1 card added to hand from looked_at (cost fodder was discarded)"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        3,
        "8b: 2 remaining looked_at + 1 cost fodder = 3 in waitroom"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 3,
        "8c: deck reduces by 3 looked-at cards"
    );
    assert!(
        game.state.player1.stage.stage.contains(&honoka),
        "8d: honoka stays on stage"
    );
}

#[test]
fn issue8_honoka_live_score_2() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let honoka = game.id("PL!-bp5-001-R\u{ff0b}");
    let live2 = game.id("PL!-sd1-020-SD"); // score=2
    let filler = game.id_ref("PL!-sd1-010-SD");

    game.state.player1.stage.stage[0] = honoka;
    game.state.player1.live_card_zone.cards.push(live2);
    let cost_fodder = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(cost_fodder);
    game.state.player1.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }
    let deck_before = game.state.player1.main_deck.cards.len();

    trigger_honoka_live_success(&mut game, honoka);

    game.drain_choices_taking(&["SelectAutoAbility", "SelectCard"]);

    // score=2 + 2 = 4 cards looked at → 1 to hand, 3 to waitroom
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "8e: 1 card added to hand from looked_at"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        4,
        "8f: 3 remaining looked_at + 1 cost fodder = 4 in waitroom"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 4,
        "8g: deck reduces by 4 looked-at cards"
    );
    assert!(
        game.state.player1.stage.stage.contains(&honoka),
        "8h: honoka stays on stage"
    );
}

#[test]
fn issue8_honoka_live_score_1_plus_2() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let honoka = game.id("PL!-bp5-001-R\u{ff0b}");
    let live1 = game.id("PL!-sd1-019-SD"); // score=1
    let live2 = game.id("PL!-sd1-020-SD"); // score=2
    let filler = game.id_ref("PL!-sd1-010-SD");

    game.state.player1.stage.stage[0] = honoka;
    game.state.player1.live_card_zone.cards.push(live1);
    game.state.player1.live_card_zone.cards.push(live2);
    let cost_fodder = game.id("PL!-sd1-010-SD");
    game.state.player1.hand.cards.push(cost_fodder);
    game.state.player1.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }
    let deck_before = game.state.player1.main_deck.cards.len();

    trigger_honoka_live_success(&mut game, honoka);

    game.drain_choices_taking(&["SelectAutoAbility", "SelectCard"]);

    // (1+2)+2 = 5 cards looked at → 1 to hand, 4 to waitroom
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "8i: 1 card added to hand from looked_at"
    );
    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        5,
        "8j: 4 remaining looked_at + 1 cost fodder = 5 in waitroom"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 5,
        "8k: deck reduces by 5 looked-at cards"
    );
    assert!(
        game.state.player1.stage.stage.contains(&honoka),
        "8l: honoka stays on stage"
    );
}

// ====================================================================
// Issue 8 extension: PL!SP-bp5-015-N (平安名すみれ) — center debut gate
// Text: {{toujyou.png|登場}}{{center.png|センター}}ライブ終了時まで、
//        {{icon_blade.png|ブレード}}{{icon_blade.png|ブレード}}を得る。
// Activation: only at Center. Target: center member (self when at center).
// BUG (fixed): activation_position was not checked by debut trigger path,
// so playing to left/right granted blades to whatever member was at center.
// ====================================================================

fn assert_blade(game: &TestGame, card_id: i16, expected: i16) -> i16 {
    let actual = game.state.mods.get_blade_modifier(card_id);
    assert_eq!(actual, expected, "blade modifier for card {}", card_id);
    actual
}

#[test]
fn sumire_center_debut_gains_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let sumire = game.id("PL!SP-bp5-015-N");

    game.add_to_hand(sumire);
    game.give_energy(4);

    game.play_to_stage(sumire, rabuka_engine::zones::MemberArea::Center);
    game.drain_auto_ability_choices();

    assert_blade(&game, sumire, 2);
}

#[test]
fn sumire_left_debut_no_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let sumire = game.id("PL!SP-bp5-015-N");

    game.add_to_hand(sumire);
    game.give_energy(4);

    game.play_to_stage(sumire, rabuka_engine::zones::MemberArea::LeftSide);
    game.drain_auto_ability_choices();

    assert_blade(&game, sumire, 0);
}

#[test]
fn sumire_right_debut_no_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let sumire = game.id("PL!SP-bp5-015-N");

    game.add_to_hand(sumire);
    game.give_energy(4);

    game.play_to_stage(sumire, rabuka_engine::zones::MemberArea::RightSide);
    game.drain_auto_ability_choices();

    assert_blade(&game, sumire, 0);
}
