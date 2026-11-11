use crate::helpers::*;
use rabuka_engine::ability::types::Choice;

fn drain_skippable_choices(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 30 {
        guard += 1;
        match game.get_pending_choice() {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            Choice::SelectCard { allow_skip: true, .. } => game.select_indices(&[]),
            _ => break,
        }
    }
}

/// SENTIMENTAL StepS ライブ (PL!-pb1-032-L) ab#0:
///   ライブ成功時 自分の成功ライブカード置き場に『μ's』のカードがある場合、
///   カードを1枚引く。
///
/// The parsed condition carries THREE fields, and each one is a separate reason
/// the ability can fail:
///   * `location: "success_live_card_zone"` — the 成功ライブカード置き場
///   * `card_type: "live_card"` — a ライブ card, not a member
///   * `group_names: ["μ's"]` — a μ's card
///
/// These tests are a DIFFERENTIAL over those three fields: one fixture, one
/// live, and the only difference between the runs is the card sitting in the
/// success zone. The outcome is the deck size across the ライブ成功時 window.
///
/// ## What this file used to assert, and why it was wrong twice over
///
/// It staged `PL!-sd1-001-SD` — a **メンバー** — in the success zone and called
/// the resulting no-draw a bug in the group matcher. Two independent
/// mistakes:
///
/// 1. The card was the wrong TYPE. The condition asks for a `live_card`, and
///    `count_group_cards_in_cards` applies the `card_type` filter before the
///    group filter, so a member can never satisfy it. The engine was right.
/// 2. The みらくらぱーく！ twin claimed μ's cards in the 蓮ノ空 series are
///    "invisible to the μ's filter". みらくらぱーく！ is a 蓮ノ空 **ユニット名称**
///    (`engine/rules/rules.txt`), not a μ's unit — the μ's units are Printemps,
///    BiBi and lily white. A 『μ's』 filter that rejected a みらくらぱーく！ card
///    is doing exactly what it should.
///
/// So both "gaps" were fixtures that asked the wrong question. The real
/// behaviour is pinned below, with the type filter and the group filter tested
/// separately.
fn setup() -> (TestGame, i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!-pb1-032-L");
    let filler = game.id_ref("PL!-sd1-010-SD");
    // Three DISTINCT members that print heart01/heart03/heart06 so the live's
    // requirement (h01 + h03 + h06 + h0×2) is MET and the live succeeds.
    let m = game.new_id("PL!-sd1-001-SD");
    let m2 = game.new_id("PL!-sd1-001-SD");
    let m3 = game.new_id("PL!-sd1-001-SD");
    game.state.player1.stage.stage = [m, m2, m3];
    fill_decks(&mut game, filler);
    game.state.player1.hand.cards.push(live);
    (game, live, filler)
}

/// Cards the deck loses across the ライブ成功時 window, counted from AFTER the
/// yell.
///
/// The baseline is taken at LiveVictoryDetermination, not before the live runs:
/// the yell discards the cards it did not reveal, so a count that starts at the
/// live card set carries 9-10 cards of noise (measured) against the 1 card the
/// ability moves. ライブ成功時 then resolves on the steps inside
/// LiveVictoryDetermination, and the live closes on the → Active transition.
fn deck_delta_across_live_success(game: &mut TestGame) -> i32 {
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveVictoryDetermination);
    drain_skippable_choices(game);
    let before = game.state.player1.main_deck.cards.len() as i32;
    game.advance_to_phase(rabuka_engine::game_state::Phase::Active);
    drain_skippable_choices(game);
    game.state.player1.main_deck.cards.len() as i32 - before
}

/// A μ's LIVE card: Love marginal, unit Printemps, series ラブライブ！.
/// Printemps is a μ's unit and the bare ラブライブ！ series is the μ's series,
/// so this card matches 『μ's』 on two independent arms of the matcher.
const MU_LIVE: &str = "PL!-pb2-040-L";
/// A μ's MEMBER card — same group, wrong type. Isolates the `card_type` filter
/// from the `group_names` filter.
const MU_MEMBER: &str = "PL!-sd1-001-SD";
/// A 蓮ノ空 LIVE card: ド！ド！ド！, unit みらくらぱーく！. Right type, wrong
/// group — isolates the group filter from the type filter.
const HASUNOSORA_LIVE: &str = "PL!HS-bp1-023-L";

fn run_with_card_in_success_zone(card_no: &str) -> (TestGame, i32) {
    let (mut game, live, _filler) = setup();
    let card = game.id(card_no);
    game.state
        .player1
        .success_live_card_zone
        .cards
        .push(card);

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    let delta = deck_delta_across_live_success(&mut game);

    assert!(
        game.state.player1.success_live_card_zone.cards.contains(&live),
        "precondition: this live SUCCEEDED, so ライブ成功時 resolved at all"
    );
    assert!(
        game.state
            .player1
            .success_live_card_zone
            .cards
            .contains(&card),
        "precondition: {} is still in the success zone at resolution time",
        card_no
    );
    (game, delta)
}

#[test]
fn success_zone_group_draw_live_draws_one_for_a_mu_live_card() {
    let (_game, delta) = run_with_card_in_success_zone(MU_LIVE);
    assert_eq!(
        delta, -1,
        "a μ's LIVE card in the 成功ライブカード置き場 must satisfy \
         「『μ's』のカードがある場合」 and draw exactly one card"
    );
}

#[test]
fn success_zone_group_draw_live_ignores_a_mu_member_card() {
    // Same group, same zone, wrong TYPE. This is the case the old fixture
    // accidentally tested while calling it a group-matching bug.
    let (game, delta) = run_with_card_in_success_zone(MU_MEMBER);
    assert_eq!(
        delta, 0,
        "the condition asks for a live_card; a μ's MEMBER in the success zone \
         must not draw"
    );
    assert!(
        !game.has_pending_choice(),
        "a failing condition resolves silently — no prompt"
    );
}

#[test]
fn success_zone_group_draw_live_ignores_a_hasunosora_live_card() {
    // Right TYPE, wrong GROUP. みらくらぱーく！ is a 蓮ノ空 unit, so a 『μ's』
    // filter must not see it.
    let (game, delta) = run_with_card_in_success_zone(HASUNOSORA_LIVE);
    assert_eq!(
        delta, 0,
        "a 蓮ノ空 ライブ card is not a μ's card; the filter must reject it"
    );
    assert!(!game.has_pending_choice());
}

#[test]
fn success_zone_group_draw_live_ignores_an_empty_success_zone() {
    let (mut game, live, _filler) = setup();
    game.state
        .player1
        .success_live_card_zone
        .cards
        .clear();

    advance_to_live_card_set_p1(&mut game);
    game.set_live_card(live);
    let delta = deck_delta_across_live_success(&mut game);

    assert_eq!(delta, 0, "『μ's』のカードがない: nothing is drawn");
    assert!(!game.has_pending_choice());
}

fn advance_to_live_card_set_p1(game: &mut TestGame) {
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
}

fn fill_decks(game: &mut TestGame, filler: i16) {
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
}
