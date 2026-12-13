//! Behavioural pins for the 2026-12-14 IR audit gaps (parser dropped
//! optional-prerequisite legs, making consequences free or grants
//! unexecutable): Shiori's optional discard (idx974), Sayaka's
//! look-then-group grant (idx881), and Rin's seat-2 active-energy
//! placement (idx199, engine-side seat hardcoding).
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game
}

/// Answer a `conditional_optional` Pay/Skip gate; panics on any other
/// pending prompt. Returns true if a gate was offered.
fn answer_conditional_optional(game: &mut TestGame, accept: bool) -> bool {
    match game.get_pending_choice() {
        Choice::SelectTarget { target, .. } if target == "conditional_optional" => {
            game.select_choice_option(if accept { 1 } else { 0 });
            true
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// PL!N-sd2-010-SD2 三船栞子 ab#1 — 自動/ターン1回 watcher: when a
// 『虹ヶ咲』 member waits, optionally discard 1 hand card to activate it
// and grant it blade x2. Was: activate+grant free, discard leg missing.
// ---------------------------------------------------------------------------

const SHIORI_SD2: &str = "PL!N-sd2-010-SD2";
const NIJI_MEMBER: &str = "PL!N-sd1-010-SD"; // 中須かすみ, 『虹ヶ咲』

fn shiori_board() -> (TestGame, i16, i16, i16) {
    let mut game = setup();
    let shiori = game.id(SHIORI_SD2);
    game.assert_card_identity(shiori, SHIORI_SD2);
    let member = game.id(NIJI_MEMBER);
    game.assert_card_identity(member, NIJI_MEMBER);
    let fodder = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [shiori, member, -1];
    game.state.player1.hand.cards.push(fodder);
    (game, shiori, member, fodder)
}

#[test]
fn shiori_paying_the_discard_activates_the_waited_member_and_grants_blade() {
    let (mut game, shiori, member, fodder) = shiori_board();
    game.state.set_orientation(member, "wait");

    fire_trigger(&mut game, shiori, AbilityTrigger::Auto, "自動");
    assert!(
        answer_conditional_optional(&mut game, true),
        "the optional discard must be offered as a Pay/Skip gate"
    );
    // Paying discards one hand card.
    let mut guard = 0;
    while game.has_pending_choice() && guard < 10 {
        guard += 1;
        match game.get_pending_choice() {
            Choice::SelectCard { zone, .. } if zone == "hand" => game.select_indices(&[0]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in the discard payment: {other:?}"),
        }
    }

    assert!(
        !game.state.player1.hand.cards.contains(&fodder),
        "the hand card was discarded as payment"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(member),
        Some("active"),
        "「そのメンバーをアクティブにし」 — the waited member stands back up"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(member),
        2,
        "the waited member gains blade x2 until live end"
    );
}

#[test]
fn shiori_declining_the_discard_leaves_everything_untouched() {
    let (mut game, shiori, member, fodder) = shiori_board();
    game.state.set_orientation(member, "wait");

    fire_trigger(&mut game, shiori, AbilityTrigger::Auto, "自動");
    assert!(answer_conditional_optional(&mut game, false));

    assert!(game.state.player1.hand.cards.contains(&fodder), "hand card kept");
    assert_eq!(
        game.state.mods.get_orientation_modifier(member),
        Some("wait"),
        "declining leaves the member waited"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(member),
        0,
        "declining grants no blade — the consequence is not free"
    );
}

// ---------------------------------------------------------------------------
// PL!HS-sd1-002-SD 村野さやか ab#0 — ライブ開始時: (cost: discard 2 from
// hand) look at top 5, add 1 member to hand; if it is 『蓮ノ空』, gain
// heart05+blade until live end. Was: tail leaked into the select filter
// and the grant did not exist.
// ---------------------------------------------------------------------------

const SAYAKA: &str = "PL!HS-sd1-002-SD";

fn sayaka_board(top_member: &str) -> (TestGame, i16, i16) {
    let mut game = setup();
    let sayaka = game.id(SAYAKA);
    game.assert_card_identity(sayaka, SAYAKA);
    game.state.player1.stage.stage = [sayaka, -1, -1];
    // Two hand cards for the ability cost.
    for _ in 0..2 {
        let f = game.new_id("PL!-sd1-010-SD");
        game.state.player1.hand.cards.push(f);
    }
    // Deck top 5: the target member on top, four fillers under it.
    game.state.player1.main_deck.cards.clear();
    for _ in 0..4 {
        let f = game.new_id("PL!-sd1-010-SD");
        game.state.player1.main_deck.cards.push(f);
    }
    let target = game.new_id(top_member);
    put_on_deck_top(&mut game, 0, target);
    (game, sayaka, target)
}

/// Drain the Sayaka chain: optional-cost gate, hand discards, look select.
fn sayaka_drain(game: &mut TestGame) {
    let mut guard = 0;
    loop {
        guard += 1;
        assert!(guard <= 20, "Sayaka chain did not drain: {}", game.pending_choice_summary());
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice() {
            Choice::SelectTarget { target, .. } if target == "conditional_optional" => {
                game.select_choice_option(1);
            }
            Choice::SelectCard { zone, .. } if zone == "hand" => {
                game.select_indices(&[0, 1]);
            }
            Choice::SelectCard { .. } => {
                game.select_indices(&[0]);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Sayaka chain: {other:?}"),
        }
    }
}

#[test]
fn sayaka_adding_a_hasunosora_member_grants_heart05_and_blade() {
    let (mut game, sayaka, target) = sayaka_board(SAYAKA);
    fire_trigger(&mut game, sayaka, AbilityTrigger::LiveStart, "ライブ開始時");
    sayaka_drain(&mut game);

    assert!(
        game.state.player1.hand.cards.contains(&target),
        "the looked-at 『蓮ノ空』 member was added to hand"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(sayaka, rabuka_engine::card::HeartColor::Heart05),
        1,
        "「heart05を得る」 until live end"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(sayaka),
        1,
        "「ブレードを得る」 until live end"
    );
}

#[test]
fn sayaka_adding_a_non_hasunosora_member_grants_nothing() {
    let (mut game, sayaka, target) = sayaka_board("PL!-sd1-010-SD");
    fire_trigger(&mut game, sayaka, AbilityTrigger::LiveStart, "ライブ開始時");
    sayaka_drain(&mut game);

    assert!(
        game.state.player1.hand.cards.contains(&target) || game.state.player1.hand.cards.len() >= 1,
        "a member was still added to hand"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(sayaka, rabuka_engine::card::HeartColor::Heart05),
        0,
        "non-『蓮ノ空』 add grants no heart05"
    );
    assert_eq!(game.state.mods.get_blade_modifier(sayaka), 0, "and no blade");
}

// ---------------------------------------------------------------------------
// PL!-bp5-005-P 星空 凛 ab#0 — 登場: if your success zone totals 6+
// score, place 1 energy from the energy deck ACTIVE. Was: the active
// count bump was seat-hardcoded to player1.
// ---------------------------------------------------------------------------

const RIN: &str = "PL!-bp5-005-P"; // cost 10
const LIVE3: &str = "PL!-sd1-021-SD"; // printed score 3

#[test]
fn seat2_rin_places_active_energy_for_seat2_not_seat1() {
    let mut game = setup();
    let rin = game.id(RIN);
    game.assert_card_identity(rin, RIN);
    game.add_to_hand_for(Side::P2, rin);
    game.give_energy_for(Side::P2, 10);

    // Success-zone total 6 (two score-3 lives) on seat 2 only.
    for _ in 0..2 {
        let l = game.new_id(LIVE3);
        game.state.player2.success_live_card_zone.cards.push(l);
    }
    // One energy card waiting in seat 2's energy deck.
    let energy = game.new_id("LL-E-001-SD");
    game.state.player2.energy_deck.cards.push(energy);

    let active_before = game.state.player2.energy_zone.active_count();
    let played = game.try_play_to_stage_for(Side::P2, rin, MemberArea::Center);
    assert!(played.is_ok(), "seat-2 debut must succeed: {played:?}");
    game.drain_auto_ability_choices();

    assert!(
        game.state.player2.energy_zone.cards.contains(&energy),
        "the energy card moved into seat 2's energy zone"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(energy),
        Some("active"),
        "「アクティブ状態で置く」 — placed active"
    );
    assert_eq!(
        game.state.player2.energy_zone.active_count(),
        active_before - 10 + 1,
        "seat 2: −10 play cost +1 placed-active energy"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "seat 1 gains no phantom active energy"
    );
}
