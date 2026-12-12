//! Payment-level pins for the conditional 常時 self-reductions —
//! 「…かぎり、手札にあるこのメンバーカードのコストは２減る」.
//!
//! Cards covered:
//! - 桜坂しずく PL!N-sd2-003-SD2 — 虹ヶ咲 card in success zone
//! - 星空 凛   PL!-pb1-014-R    — lilywhite card in success zone
//! - エマ       PL!N-pb1-008-R    — wait-state 虹ヶ咲 member on stage (group-filtered)
//! - 桜小路きな子 PL!SP-bp5-017-N  — a 『Liella!』 member moved areas this turn
//!
//! The old tests for these abilities asserted only `mods.get_cost_modifier`
//! (the display map `recalculate_constants` maintains), while the payment
//! path (`calculate_play_cost_reduction` §1: the played card's own abilities)
//! never evaluated `effect.condition` — so the engine charged 2 less even
//! when the condition was false, and no existing test could see it. Every
//! test here drives a REAL play and pins the exact energy drained.
/// @covers PL!N-pb1-008 trigger = 常時
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const DECK_FILLER: &str = "PL!-sd1-010-SD";

// ====================================================================
// 桜坂しずく PL!N-sd2-003-SD2 (cost 9)
// 「自分の成功ライブカード置き場に『虹ヶ咲』のカードがあるかぎり、
//   手札にあるこのメンバーカードのコストは２減る。」
// ====================================================================

#[test]
fn shizuku_play_pays_full_cost_without_success_zone_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(DECK_FILLER);
    fill_decks_n(&mut game, filler, 30);

    let shizuku = game.id("PL!N-sd2-003-SD2");
    game.add_to_hand(shizuku);
    game.give_energy(20);

    game.play_to_stage(shizuku, MemberArea::Center);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        11,
        "empty success zone -> no discount: exactly 9 of 20 energy paid"
    );
}

#[test]
fn shizuku_play_pays_minus_two_with_nijigasaki_live_in_success_zone() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(DECK_FILLER);
    fill_decks_n(&mut game, filler, 30);

    let shizuku = game.id("PL!N-sd2-003-SD2");
    let niji_live = game.id("PL!N-sd1-025-SD");
    game.add_to_hand(shizuku);
    game.state
        .player1
        .success_live_card_zone
        .cards
        .push(niji_live);
    game.give_energy(20);

    game.play_to_stage(shizuku, MemberArea::Center);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        13,
        "虹ヶ咲 live in success zone -> exactly 7 of 20 energy paid (9 − 2)"
    );
}

#[test]
fn shizuku_play_pays_full_cost_with_non_nijigasaki_live_in_success_zone() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(DECK_FILLER);
    fill_decks_n(&mut game, filler, 30);

    let shizuku = game.id("PL!N-sd2-003-SD2");
    let aqours_live = game.id("PL!-sd1-020-SD");
    game.add_to_hand(shizuku);
    game.state
        .player1
        .success_live_card_zone
        .cards
        .push(aqours_live);
    game.give_energy(20);

    game.play_to_stage(shizuku, MemberArea::Center);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        11,
        "a NON-虹ヶ咲 live in success zone -> group filter blocks the −2: \
         exactly 9 of 20 energy paid"
    );
}

// ====================================================================
// 星空 凛 PL!-pb1-014-R (cost 15)
// 「自分の成功ライブカード置き場に『lilywhite』のカードがある場合、
//   手札にあるこのメンバーカードのコストは2減る。」
// ====================================================================

#[test]
fn rin_play_pays_full_cost_without_lilywhite_in_success_zone() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(DECK_FILLER);
    fill_decks_n(&mut game, filler, 30);

    let rin = game.id("PL!-pb1-014-R");
    let aqours_live = game.id("PL!-sd1-020-SD");
    game.add_to_hand(rin);
    game.state
        .player1
        .success_live_card_zone
        .cards
        .push(aqours_live);
    game.give_energy(30);

    game.play_to_stage(rin, MemberArea::Center);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        15,
        "no lilywhite in success zone -> no discount: exactly 15 of 30 paid"
    );
}

#[test]
fn rin_play_pays_minus_two_with_lilywhite_live_in_success_zone() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(DECK_FILLER);
    fill_decks_n(&mut game, filler, 30);

    let rin = game.id("PL!-pb1-014-R");
    let lilywhite_live = game.id("PL!-bp4-025-L");
    game.add_to_hand(rin);
    game.state
        .player1
        .success_live_card_zone
        .cards
        .push(lilywhite_live);
    game.give_energy(30);

    game.play_to_stage(rin, MemberArea::Center);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        17,
        "lilywhite live in success zone -> exactly 13 of 30 paid (15 − 2)"
    );
}

/// Two-copy interaction: a 星空凛 ON STAGE carries the same self-reduction
/// text (「手札にあるこのメンバーカード…」), which is inactive for her — she
/// is not in hand. It must not be read as an aura onto the copy being played,
/// so the hand copy's −2 comes from exactly ONE source: her own condition,
/// which the lilywhite in the success zone satisfies.
#[test]
fn rin_staged_copy_does_not_stack_with_hand_copy_reduction() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(DECK_FILLER);
    fill_decks_n(&mut game, filler, 30);

    let rin_hand = game.id("PL!-pb1-014-R");
    let rin_staged = game.new_id("PL!-pb1-014-R");
    let lilywhite_live = game.id("PL!-bp4-025-L");
    game.add_to_stage(MemberArea::Center, rin_staged);
    game.add_to_hand(rin_hand);
    game.state
        .player1
        .success_live_card_zone
        .cards
        .push(lilywhite_live);
    game.give_energy(30);

    game.play_to_stage(rin_hand, MemberArea::LeftSide);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        17,
        "staged copy must not stack: exactly 13 of 30 paid (15 − 2), not 11"
    );
}

// ====================================================================
// エマ・ヴェルデ PL!N-pb1-008-R (cost 17)
// 「自分のステージにウェイト状態の『虹ヶ咲』のメンバーがいるかぎり、
//   手札にあるこのメンバーカードのコストは2減る。」
// ====================================================================

#[test]
fn emma_play_pays_full_cost_with_wait_non_nijigasaki_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(DECK_FILLER);
    fill_decks_n(&mut game, filler, 30);

    let emma = game.id("PL!N-pb1-008-R");
    // A WAIT-state member that is NOT 『虹ヶ咲』 (嵐千砂都, Liella!, cost 2):
    // the wait state alone must not satisfy the group-conditioned reduction.
    let wait_liella = game.new_id("PL!SP-pb1-014-N");
    game.add_to_stage(MemberArea::Center, wait_liella);
    game.state
        .mods
        .add_orientation_modifier(wait_liella, "wait");
    game.add_to_hand(emma);
    game.give_energy(30);

    game.play_to_stage(emma, MemberArea::LeftSide);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        13,
        "wait member of the WRONG group -> no discount: exactly 17 of 30 paid"
    );
}

#[test]
fn emma_play_pays_minus_two_with_wait_nijigasaki_member() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(DECK_FILLER);
    fill_decks_n(&mut game, filler, 30);

    let emma = game.id("PL!N-pb1-008-R");
    // 桜坂しずく (虹ヶ咲) in wait state satisfies the condition.
    let wait_niji = game.new_id("PL!N-sd2-003-SD2");
    game.add_to_stage(MemberArea::Center, wait_niji);
    game.state.mods.add_orientation_modifier(wait_niji, "wait");
    game.add_to_hand(emma);
    game.give_energy(30);

    game.play_to_stage(emma, MemberArea::LeftSide);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        15,
        "wait 『虹ヶ咲』 member on stage -> exactly 15 of 30 paid (17 − 2)"
    );
}

// ====================================================================
// 桜小路きな子 PL!SP-bp5-017-N (cost 9)
// 「自分のステージにいる『Liella!』のメンバーがこのターンにエリアを移動
//   しているかぎり、手札にあるこのメンバーカードのコストは2減る。」
// ====================================================================

#[test]
fn kinako_play_pays_full_cost_without_moved_liella() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(DECK_FILLER);
    fill_decks_n(&mut game, filler, 30);

    let kinako = game.id("PL!SP-bp5-017-N");
    let liella = game.new_id("PL!SP-sd1-002-SD");
    game.add_to_stage(MemberArea::Center, liella); // staged, never moved
    game.add_to_hand(kinako);
    game.give_energy(20);

    game.play_to_stage(kinako, MemberArea::LeftSide);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        11,
        "no area move this turn -> no discount: exactly 9 of 20 paid"
    );
}

#[test]
fn kinako_play_pays_minus_two_with_moved_liella() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(DECK_FILLER);
    fill_decks_n(&mut game, filler, 30);

    let kinako = game.id("PL!SP-bp5-017-N");
    let liella = game.new_id("PL!SP-sd1-002-SD");
    game.add_to_stage(MemberArea::Center, liella);
    game.state.cards_moved_this_turn.push(liella);
    game.state.position_change_occurred_this_turn = true;
    game.add_to_hand(kinako);
    game.give_energy(20);

    game.play_to_stage(kinako, MemberArea::LeftSide);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        13,
        "a 『Liella!』 member moved this turn -> exactly 7 of 20 paid (9 − 2)"
    );
}

#[test]
fn kinako_play_pays_full_cost_with_only_non_liella_moved() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(DECK_FILLER);
    fill_decks_n(&mut game, filler, 30);

    let kinako = game.id("PL!SP-bp5-017-N");
    let outsider = game.new_id("PL!N-bp1-002-P"); // Nijigasaki member, not Liella!
    game.add_to_stage(MemberArea::Center, outsider);
    game.state.cards_moved_this_turn.push(outsider);
    game.state.position_change_occurred_this_turn = true;
    game.add_to_hand(kinako);
    game.give_energy(20);

    game.play_to_stage(kinako, MemberArea::LeftSide);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        11,
        "moved member must be 『Liella!』 -> group filter blocks the −2: \
         exactly 9 of 20 paid"
    );
}
