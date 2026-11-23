//! The live area takes LIVE cards only, and the success-zone picker may not
//! offer a live card that says it cannot be placed there.
//!
//! Two defects, one shape: a card-type / restriction rule that the action layer
//! simply did not consult.
//!
//! 1. **Live card set** — `generate_live_card_set_actions` emitted a
//!    `select_live_card` toggle row for EVERY hand card, so members (and
//!    energy) were selectable for the live set. `handle_live_card_confirmation`
//!    then moved them into `live_card_zone` unchecked. The success-zone picker
//!    enumerates that zone, which is how member cards showed up in it.
//! 2. **Success zone** — `build_success_zone_choice` listed every card in the
//!    live zone and `handle_live_success_choice` pushed the pick into
//!    `success_live_card_zone` without consulting `can_place_card_in_zone`.
//!    The printed 常時 restriction on 君のこころは輝いてるかい？
//!    (PL!S-bp2-024-L, Q125: 「このカードは成功ライブカード置き場に置くことが
//!    できない。」) was therefore overridden by the choice path, even though the
//!    single-card auto path (`process_player_live_result`) honoured it.
//!
//! The existing `kagayaiteru_q125_cannot_place_in_success_zone` test only
//! covered the single-card path, where no choice is raised — which is exactly
//! why the bug survived it.

use crate::helpers::*;
use rabuka_engine::game_setup::{generate_possible_actions, ActionType};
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

/// The live-set menu must not offer a member card. Before the fix every hand
/// card got a toggle row, which is how members reached the live area.
#[test]
fn live_set_menu_offers_only_live_cards() {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let member = game.id("PL!S-sd1-003-SD");
    let live = game.id(DREAM_BELIEVERS);
    game.add_to_hand(member);
    game.add_to_hand(live);

    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);

    let actions = generate_possible_actions(&game.state);
    let offered: Vec<i16> = actions
        .iter()
        .filter(|a| a.action_type == ActionType::SelectLiveCard)
        .filter_map(|a| a.parameters.as_ref().and_then(|p| p.card_id))
        .collect();

    assert!(
        !offered.contains(&member),
        "a member card must not be selectable for the live set (offered: {offered:?})"
    );
    assert_eq!(
        offered,
        vec![live],
        "the only live card in hand must be the only toggle row"
    );
}

/// Posting the confirm with a member's hand index must be refused and must not
/// move anything — the web endpoint does not re-check the action list.
#[test]
fn confirm_live_set_rejects_a_member_index() {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    let member = game.id("PL!S-sd1-003-SD");
    game.add_to_hand(member);
    game.advance_to_phase(rabuka_engine::game_state::Phase::LiveCardSetFirstAttacker);

    let hand_before = game.state.player1.hand.cards.clone();
    let member_idx = hand_before
        .iter()
        .position(|&c| c == member)
        .expect("member must be in hand");

    let result = TurnEngine::execute_main_phase_action(
        &mut game.state,
        &ActionType::ConfirmLiveCardSet,
        None,
        Some(smallvec::smallvec![member_idx]),
        None,
        None,
    );

    assert!(
        result.is_err(),
        "confirming a member as a live card must be an error, got {result:?}"
    );
    assert!(
        game.state.player1.live_card_zone.cards.is_empty(),
        "a refused confirm must leave the live zone empty"
    );
    assert_eq!(
        game.state.player1.hand.cards, hand_before,
        "a refused confirm must not move the card out of hand"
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
