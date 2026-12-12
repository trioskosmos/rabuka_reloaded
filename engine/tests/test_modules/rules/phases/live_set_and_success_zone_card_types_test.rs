//! Card-type rules around the live card area and the success live card area.
//!
//! **Rule 8.2.2 / 8.2.4** — 「先攻プレイヤーは、自身の**手札のカード**を3枚まで
//! 選んで裏向きに自身のライブカード置き場に置き、置いた枚数と同じ枚数カードを
//! 引きます。」 Any hand card may be set: member, energy, live. The area is not
//! restricted to live cards during the set phase. **Rule 8.3.4** then cleans up:
//! 「手番プレイヤーは自身のライブカード置き場のカードをすべて表向きにし、その
//! 中のライブカードでないすべてのカードを自身の控え室に置きます。」 (Q213 — a
//! non-live card moves out BEFORE ライブ開始時 abilities fire.)
//!
//! **Rule 8.4.7 / Q125** — a live card that prints 「このカードは成功ライブカード
//! 置き場に置くことができない。」 may never reach the success live card area, by
//! any route. That restriction was being overridden by the multi-card picker:
//! `build_success_zone_choice` listed every card in the live zone, and
//! `handle_live_success_choice` pushed the pick without consulting
//! `can_place_card_in_zone`. The single-card auto path
//! (`process_player_live_result`) did honour it — which is exactly why the
//! pre-existing `kagayaiteru_q125_cannot_place_in_success_zone` test never saw
//! the bug: with one live card no choice is raised at all.
//!
//! So this file pins BOTH halves: the live set accepts any hand card (and the
//! eviction cleans it up), and the success-zone picker refuses the restricted
//! card.

use crate::helpers::*;
use rabuka_engine::game_setup::{generate_possible_actions, ActionType};
use rabuka_engine::game_state::Phase;
use rabuka_engine::turn::TurnEngine;

/// Live card with the 常時 cannot_place restriction (Q125).
const KAGAYAITERU: &str = "PL!S-bp2-024-L";
/// Plain live card: needs heart0 x4 (leftover hearts), score 1.
const DREAM_BELIEVERS: &str = "PL!HS-bp1-019-L";
/// Members whose hearts satisfy both live cards above: heart01 x2/03/06 and
/// heart01/03 x2/06, plus heart05 x1 from 善子 for KAGAYAITERU.
const RIN: &str = "PL!-sd1-014-SD";
const HANAYO: &str = "PL!-sd1-017-SD";
const YOSHIKO: &str = "PL!S-bp2-015-PR";

/// Stage the three heart providers and fill both decks.
fn board_with_hearts(game: &mut TestGame) {
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(game, filler);
    game.give_energy(25);
    let rin = game.id(RIN);
    let hanayo = game.id(HANAYO);
    let yoshiko = game.id(YOSHIKO);
    for c in [rin, hanayo, yoshiko] {
        game.add_to_hand(c);
    }
    game.play_to_stage(rin, rabuka_engine::zones::MemberArea::Center);
    game.play_to_stage(hanayo, rabuka_engine::zones::MemberArea::LeftSide);
    game.play_to_stage(yoshiko, rabuka_engine::zones::MemberArea::RightSide);
}

/// Put `cards` into the live zone for P1 and walk to the victory window.
fn stage_live_zone(game: &mut TestGame, cards: &[i16]) {
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);
    for &c in cards {
        game.set_live_card(c);
    }
    assert_eq!(
        game.state.player1.live_card_zone.cards.as_slice(),
        cards,
        "fixture: every staged card must be a legal live card"
    );
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveVictoryDetermination);
}

/// Resolve the victory window: ライブ成功時 abilities fire first (君のこころは
/// 輝いてるかい？ draws 2 then discards 1 — that `SelectCard` is answered here),
/// and only then does the winner's card move to the success zone.
fn resolve_live_round(game: &mut TestGame) {
    game.pass();
    game.drain_choices_strict(&["SelectCard"], &[0]);
    game.pass();
}

/// Rule 8.2.2: the live set picks from 「手札のカード」 — every hand card, not
/// only live cards. Member, energy and live must all get a toggle row.
#[test]
fn live_set_menu_offers_every_hand_card() {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let member = game.id("PL!S-sd1-003-SD");
    let live = game.id(DREAM_BELIEVERS);
    let energy = game.id("LL-E-001-SD");
    game.add_to_hand(member);
    game.add_to_hand(live);
    game.add_to_hand(energy);
    let hand_len = game.state.player1.hand.cards.len();

    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);

    let actions = generate_possible_actions(&game.state);
    let offered: Vec<i16> = actions
        .iter()
        .filter(|a| a.action_type == ActionType::SelectLiveCard)
        .filter_map(|a| a.parameters.as_ref().and_then(|p| p.card_id))
        .collect();

    assert!(
        offered.contains(&member) && offered.contains(&energy) && offered.contains(&live),
        "8.2.2 allows any hand card to be set face-down, so member/energy/live must \
         all be selectable (offered: {offered:?})"
    );
    assert_eq!(
        offered.len(),
        hand_len,
        "one toggle row per hand card — a card-type filter here would be a rules \
         violation (offered: {offered:?}, hand: {:?})",
        game.state.player1.hand.cards
    );
}

/// Rule 8.2.2 + 8.3.4: confirming a member as a live set card is legal — it
/// goes into the live card area — and rule 8.3.4 evicts ONLY the non-live
/// cards when the performance phase turns the zone face-up.
///
/// The fixture deliberately sets a member AND a live card together. If the
/// eviction were "dump the whole zone", the live card would disappear too and
/// this test would catch it — asserting only the member is not enough, because
/// a player who cannot perform a live also ends up with an empty live area.
#[test]
fn confirm_live_set_accepts_a_member_and_the_eviction_cleans_it_up() {
    let mut game = TestGame::new(load_real_database());
    board_with_hearts(&mut game);
    let member = game.id("PL!S-sd1-003-SD");
    let live = game.id(DREAM_BELIEVERS);
    game.add_to_hand(member);
    game.add_to_hand(live);
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);

    let member_idx = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .position(|&c| c == member)
        .expect("member must be in hand");
    let live_idx = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .position(|&c| c == live)
        .expect("live must be in hand");

    let result = TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::ConfirmLiveCardSet,
        None,
        Some(smallvec::smallvec![member_idx, live_idx]),
        None,
        None,
    );
    assert!(
        result.is_ok(),
        "8.2.2: setting a member face-down is legal, got {result:?}"
    );
    let zone_after_set = game.state.player1.live_card_zone.cards.clone();
    assert!(
        zone_after_set.contains(&member) && zone_after_set.contains(&live),
        "both confirmed cards are set face-down in the live card area, got {zone_after_set:?}"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&member),
        "the member left the hand (and one card was drawn in its place)"
    );

    // Rule 8.3.4 / Q213: face-up + non-live cards to the 控え室.
    game.advance_to_phase(rabuka_engine::game_state::Phase::FirstAttackerPerformance);
    assert!(
        game.state.player1.waitroom.cards.contains(&member),
        "8.3.4: the non-live card must be moved to the waitroom"
    );
    assert!(
        !game.state.player1.live_card_zone.cards.contains(&member),
        "8.3.4: no non-live card may remain in the live card area"
    );
    assert!(
        game.state.player1.live_card_zone.cards.contains(&live),
        "8.3.4 evicts non-live cards ONLY — the live card must still be in the \
         live card area at the start of the performance phase (zone: {:?})",
        game.state.player1.live_card_zone.cards
    );
}

/// Rule 8.3.4 / Q213 eviction must cover BOTH performers. The Q213 call site
/// used `.any()` over the two seats, which short-circuits when the FIRST
/// attacker had junk to evict — leaving the SECOND attacker's member in the
/// live zone. Rule 8.4.3.2 then saw a non-empty zone and awarded a free win,
/// and rule 8.4.7 moved a MEMBER card into the success zone (both illegal).
#[test]
fn both_seats_junk_members_are_evicted_and_never_reach_success_zone() {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(25);
    let p1_junk = game.id("PL!S-sd1-003-SD");
    let p2_junk = game.id("PL!S-sd1-003-SD");
    game.add_to_hand(p1_junk);
    game.state.player2.hand.cards.push(p2_junk);

    // First attacker sets a member as junk (with something to evict, so the
    // old `.any()` would stop before the second seat).
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(p1_junk);
    game.pass();
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    assert_eq!(
        game.state.current_phase,
        Phase::LiveCardSetSecondAttacker,
        "fixture: second attacker's live set window"
    );
    // Second attacker ALSO sets a member as junk — the old short-circuit left
    // this one in the zone.
    game.set_live_card(p2_junk);
    assert!(
        game.state.player2.live_card_zone.cards.contains(&p2_junk),
        "fixture: P2's junk must be in the live zone before eviction"
    );

    // The Q213 eviction window: closing the live set must evict BOTH seats.
    // The old `.any()` stopped after the first attacker returned `true`.
    game.pass();
    assert_eq!(
        game.state.current_phase,
        Phase::FirstAttackerPerformance,
        "fixture: live set closed"
    );
    assert!(
        !game.state.player1.live_card_zone.cards.contains(&p1_junk),
        "8.3.4: first attacker's junk member must leave the live zone"
    );
    assert!(
        !game.state.player2.live_card_zone.cards.contains(&p2_junk),
        "8.3.4: second attacker's junk member must ALSO leave — the two-seat \
         eviction must not short-circuit (zone: {:?})",
        game.state.player2.live_card_zone.cards
    );

    for _ in 0..10 {
        let drained = game.drain_choices();
        assert!(
            drained.is_empty(),
            "expected no pending prompts, got {drained:?}"
        );
        if game.state.current_phase == Phase::LiveVictoryDetermination {
            break;
        }
        game.pass();
    }
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    for (label, success) in [
        ("P1", &game.state.player1.success_live_card_zone.cards),
        ("P2", &game.state.player2.success_live_card_zone.cards),
    ] {
        assert!(
            success.is_empty(),
            "{label}: 8.4.7 — a member card can NEVER enter the success zone, got {success:?}"
        );
    }
    assert_eq!(
        game.state.player1.success_live_card_zone.cards.len()
            + game.state.player2.success_live_card_zone.cards.len(),
        0,
        "8.4.6.1: neither zone holds a live card, so neither player places a success"
    );
}

/// The regression for the reported bug: two live cards, the PROHIBITED one
/// first. No choice is raised (only one card is placeable), and the placement
/// used to take `cards[0]` — the prohibited card — because the old code checked
/// `can_place` against `cards.last()` and then removed index 0.
#[test]
fn prohibited_live_card_is_never_placed_when_it_is_not_the_last_one() {
    let mut game = TestGame::new(load_real_database());
    board_with_hearts(&mut game);
    let kagaya = game.id(KAGAYAITERU);
    let dream = game.id(DREAM_BELIEVERS);
    game.add_to_hand(kagaya);
    game.add_to_hand(dream);

    stage_live_zone(&mut game, &[kagaya, dream]);
    resolve_live_round(&mut game);

    assert!(
        !game.has_pending_choice(),
        "only one card is placeable, so no success-zone choice should be raised"
    );
    assert_eq!(
        game.state.player1.success_live_card_zone.cards.as_slice(),
        &[dream],
        "the legal live card must go to the success zone"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&kagaya),
        "Q125: the cannot_place live card must go to the waitroom"
    );
    assert!(
        !game.state.player1.success_live_card_zone.cards.contains(&kagaya),
        "Q125: the cannot_place live card must never reach the success zone"
    );
}

/// With three live cards (two legal, one prohibited) a real choice is raised —
/// and it may only offer the two legal ones.
#[test]
fn success_zone_choice_omits_cannot_place_live_cards() {
    let mut game = TestGame::new(load_real_database());
    board_with_hearts(&mut game);
    let kagaya = game.id(KAGAYAITERU);
    let dream_a = game.id(DREAM_BELIEVERS);
    let dream_b = game.id(DREAM_BELIEVERS);
    for c in [kagaya, dream_a, dream_b] {
        game.add_to_hand(c);
    }

    stage_live_zone(&mut game, &[dream_a, kagaya, dream_b]);
    resolve_live_round(&mut game);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectLiveSuccess"),
        "three live cards, two placeable — the winner picks one"
    );
    let kagaya_name = game
        .state
        .card_database
        .get_card(kagaya)
        .map(|c| c.name.to_string())
        .expect("card exists");
    let options: Vec<String> = match game.state.get_pending_choice() {
        Some(rabuka_engine::ability::types::Choice::SelectLiveSuccess { options, .. }) => options
            .iter()
            .map(|o| o.card_name.clone())
            .collect(),
        other => panic!("expected SelectLiveSuccess, got {other:?}"),
    };
    assert_eq!(
        options.len(),
        2,
        "the prohibited card must be filtered out of the menu: {options:?}"
    );
    assert!(
        !options.iter().any(|n| n == &kagaya_name),
        "Q125: 「{kagaya_name}」 cannot be placed in the success zone and must not be offered"
    );

    game.select_indices(&[0]);
    assert!(
        !game.has_pending_choice(),
        "answering the choice must clear the prompt"
    );
    assert_eq!(
        game.state.player1.success_live_card_zone.cards.len(),
        1,
        "exactly one card goes to the success zone"
    );
    assert!(
        !game.state.player1.success_live_card_zone.cards.contains(&kagaya),
        "Q125: the prohibited card must not be placed even when chosen by index"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&kagaya),
        "Q125: the prohibited card goes to the waitroom"
    );
}

/// Edge case the picker's `options.len() <= 1` shortcut hides: when EVERY live
/// card in the zone is prohibited, no choice is raised and nothing may reach
/// the success zone — the winner simply places nothing (Q125), and the zone is
/// swept to the waitroom as usual.
#[test]
fn all_prohibited_live_cards_leave_the_success_zone_empty() {
    let mut game = TestGame::new(load_real_database());
    board_with_hearts(&mut game);
    // Two copies of the same card: Q31 explicitly allows duplicates in the
    // live card area.
    let kagaya_a = game.id(KAGAYAITERU);
    let kagaya_b = game.id(KAGAYAITERU);
    game.add_to_hand(kagaya_a);
    game.add_to_hand(kagaya_b);

    stage_live_zone(&mut game, &[kagaya_a, kagaya_b]);
    resolve_live_round(&mut game);

    assert!(
        !game.has_pending_choice(),
        "no card is placeable, so there is no decision to offer"
    );
    assert!(
        game.state.player1.success_live_card_zone.cards.is_empty(),
        "Q125: a zone of prohibited live cards must leave the success zone empty, got {:?}",
        game.state.player1.success_live_card_zone.cards
    );
    for cid in [kagaya_a, kagaya_b] {
        assert!(
            game.state.player1.waitroom.cards.contains(&cid),
            "every unplaceable live card goes to the waitroom"
        );
    }
}

/// The choice's `card_index` is an index into `live_card_zone.cards`, NOT into
/// the filtered option list. Filtering a prohibited card out of the middle must
/// not shift the remaining options: answering option 1 of
/// `[dream_a, kagaya, dream_b]` has to place `dream_b` (zone index 2), not
/// `kagaya` (zone index 1).
#[test]
fn success_zone_choice_option_index_maps_to_the_zone_card() {
    let mut game = TestGame::new(load_real_database());
    board_with_hearts(&mut game);
    let kagaya = game.id(KAGAYAITERU);
    let dream_a = game.id(DREAM_BELIEVERS);
    let dream_b = game.id(DREAM_BELIEVERS);
    for c in [kagaya, dream_a, dream_b] {
        game.add_to_hand(c);
    }

    stage_live_zone(&mut game, &[dream_a, kagaya, dream_b]);
    resolve_live_round(&mut game);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectLiveSuccess"),
        "fixture: a real choice must be raised"
    );

    // Option 1 of two is the SECOND legal card, i.e. zone index 2.
    game.select_indices(&[1]);

    assert_eq!(
        game.state.player1.success_live_card_zone.cards.as_slice(),
        &[dream_b],
        "answering option 1 must place the card at zone index 2, not zone index 1"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&dream_a),
        "the un-chosen legal live card goes to the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&kagaya),
        "Q125: the prohibited card goes to the waitroom"
    );
}

/// The restriction on the EFFECT route. 西木野真姫 `PL!-sd1-006-SD` (登場)
/// reveals ANY live card from hand and then places it in the success zone —
/// no group filter anywhere in that effect, so a cannot_place live card is a
/// legal reveal target. The placement must still be refused.
///
/// The check lives at `ability/effects/move/placement.rs::place_card_with_stage_choice`
/// (the move pipeline's choke point); `util::place_card_in_zone` has no database
/// access and could not enforce it.
#[test]
fn effect_placement_into_success_zone_refuses_cannot_place() {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(9);
    let maki = game.id("PL!-sd1-006-SD");
    let kagaya = game.id(KAGAYAITERU);
    let seeded = game.id(DREAM_BELIEVERS);

    game.add_to_hand(kagaya);
    game.add_to_hand(maki);
    game.state.player1.success_live_card_zone.cards.push(seeded);

    game.play_to_stage(maki, rabuka_engine::zones::MemberArea::Center);
    // Optional reveal cost → take it (the only live card in hand is 君のこころ).
    game.drain_choices_taking(&["SelectCard", "SelectTarget"]);

    assert!(
        !game.state.player1.success_live_card_zone.cards.contains(&kagaya),
        "Q125: 成功ライブカード置き場に置く effect must not place the restricted card"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&kagaya),
        "the refused card goes to the waitroom (same convention as a full stage)"
    );
    assert!(
        game.state.player1.hand.cards.contains(&seeded),
        "the first leg still took the seeded card from the success zone to hand"
    );
}
