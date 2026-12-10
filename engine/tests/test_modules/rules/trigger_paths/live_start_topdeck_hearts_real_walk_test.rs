//! 黒澤ダイヤ `PL!S-bp6-004-P` ライブ開始時 (idx 142):
//! 「自分のライブカード置き場にカードが2枚以上ある場合、その中からライブ開始時能力を
//! 持たない『Aqours』のライブカードを1枚選び、デッキの一番上に置いてもよい。
//! そうした場合、ライブ終了時まで、heart02とheart04を得る。」
//!
//! Driven through a real live (cycle 67): Dia staged, two lives set, walk
//! stops at `FirstAttackerPerformance` where the ライブ開始時 scan raises
//! the optional topdeck prompt. Branches: select (topdeck + BOTH heart
//! grants — the assertion the synthetic tests never made), skip, <2-lives
//! condition fail (no prompt), and the Aqours group filter (a μ's live set
//! first must not be topdecked).

use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;

const DIA: &str = "PL!S-bp6-004-P";
const AQOURS_LIVE: &str = "PL!S-PR-022-PR"; // HAPPY PARTY TRAIN, no ability
const MUS_LIVE: &str = "PL!-bp4-025-L"; // 微熱からMystery, no ability, not Aqours

fn setup(game: &mut TestGame) -> i16 {
    fill_decks_default(game);
    let dia = game.id(DIA);
    game.assert_card_identity(dia, DIA);
    game.state.player1.stage.stage = [-1, dia, -1];
    let opp_filler = game.new_id("PL!-sd1-010-SD");
    game.state.player2.stage.stage = [-1, opp_filler, -1];
    dia
}

fn hand_live(game: &mut TestGame, card_no: &str) -> i16 {
    let id = game.new_id(card_no);
    game.state.player1.hand.cards.push(id);
    id
}

#[test]
fn live_start_select_topdecks_aqours_live_and_grants_both_hearts() {
    let mut game = TestGame::new(load_real_database());
    let dia = setup(&mut game);
    let live_a = hand_live(&mut game, AQOURS_LIVE);
    let live_b = hand_live(&mut game, AQOURS_LIVE);
    let deck_top_before = game.state.player1.main_deck.cards.first().copied();

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live_a);
    game.set_live_card(live_b);
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "Dia's optional topdeck prompt must be pending on arrival"
    );
    game.select_indices(&[0]);

    assert_eq!(
        game.state.player1.main_deck.cards.first(),
        Some(&live_a),
        "chosen Aqours live is on deck top"
    );
    assert_eq!(
        game.state.player1.live_card_zone.cards.len(),
        1,
        "one live remains set"
    );
    assert!(
        game.state.player1.live_card_zone.cards.contains(&live_b),
        "the unchosen live stays set"
    );
    let _ = deck_top_before;
    assert_eq!(
        game.state.mods.get_heart_modifier(dia, HeartColor::Heart02),
        1,
        "heart02 granted (the assertion synthetic coverage never made)"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(dia, HeartColor::Heart04),
        1,
        "heart04 granted"
    );
}

#[test]
fn live_start_skip_topdeck_grants_no_hearts() {
    let mut game = TestGame::new(load_real_database());
    let dia = setup(&mut game);
    let live_a = hand_live(&mut game, AQOURS_LIVE);
    let live_b = hand_live(&mut game, AQOURS_LIVE);
    let deck_top_before = game.state.player1.main_deck.cards.first().copied();

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live_a);
    game.set_live_card(live_b);
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));
    game.select_indices(&[]); // skip 「置いてもよい」

    assert_eq!(game.state.player1.main_deck.cards.first(), deck_top_before.as_ref(), "nothing topdecked");
    assert_eq!(game.state.player1.live_card_zone.cards.len(), 2, "both lives remain set");
    assert_eq!(game.state.mods.get_heart_modifier(dia, HeartColor::Heart02), 0);
    assert_eq!(game.state.mods.get_heart_modifier(dia, HeartColor::Heart04), 0);
}

#[test]
fn live_start_single_live_set_never_prompts() {
    let mut game = TestGame::new(load_real_database());
    let dia = setup(&mut game);
    let live_a = hand_live(&mut game, AQOURS_LIVE);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live_a);
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    // Condition needs >= 2 set lives: no prompt at all.
    game.drain_choices_strict(&[], &[]);
    assert_eq!(game.state.player1.live_card_zone.cards.len(), 1);
    assert_eq!(game.state.mods.get_heart_modifier(dia, HeartColor::Heart02), 0);
    assert_eq!(game.state.mods.get_heart_modifier(dia, HeartColor::Heart04), 0);
}

#[test]
fn live_start_group_filter_topdecks_only_the_aqours_live() {
    let mut game = TestGame::new(load_real_database());
    let dia = setup(&mut game);
    let mus = hand_live(&mut game, MUS_LIVE);
    let aqours = hand_live(&mut game, AQOURS_LIVE);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(mus);
    game.set_live_card(aqours);
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));
    game.select_indices(&[0]);

    assert_eq!(
        game.state.player1.main_deck.cards.first(),
        Some(&aqours),
        "group filter: the Aqours live is topdecked, not the μ's live set first"
    );
    assert!(
        game.state.player1.live_card_zone.cards.contains(&mus),
        "μ's live remains set"
    );
    assert_eq!(game.state.mods.get_heart_modifier(dia, HeartColor::Heart02), 1);
    assert_eq!(game.state.mods.get_heart_modifier(dia, HeartColor::Heart04), 1);
}
