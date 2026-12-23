use crate::helpers::*;
use rabuka_engine::game_state::Phase;

/// PL!S-bp6-019-L Step! ZERO to ONE ab#0 (ライブ開始時):
/// 自分のステージにいるメンバーがすべて『Aqours』の場合、このカードのスコアを＋１し、
/// カードを1枚引き、手札からカードを1枚デッキの一番上か一番下に置く。
///
/// Structural features: an all-stage-members group gate followed by a
/// three-step sequential effect that ends in a hand → deck-top-or-bottom move.
fn setup(all_aqours: bool) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id("PL!S-bp6-019-L");
    game.assert_card_identity(live, "PL!S-bp6-019-L");
    let aqours = game.id("PL!S-bp7-011-N");
    game.assert_card_in_group(aqours, "Aqours", "the all-Aqours branch needs a real Aqours member");
    let filler = game.id("PL!-sd1-010-SD"); // μ's
    let stage_member = if all_aqours { aqours } else { filler };
    game.state.player1.stage.stage = [-1, stage_member, -1];
    fill_decks(&mut game, filler);
    game.state.player1.hand.cards.push(live);
    game.give_energy(10);
    (game, live)
}

fn reveal_live_and_reach_live_start(game: &mut TestGame, live: i16) {
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
}

/// All stage members are 『Aqours』: score +1, draw 1, and the chosen hand card
/// really lands at the BOTTOM of the deck (not the top).
#[test]
fn all_aqours_stage_scores_draws_and_bottoms_a_hand_card() {
    let (mut game, live) = setup(true);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    let marker = game.new_id("PL!-sd1-013-SD");
    game.state.player1.hand.cards.push(marker);
    // The LiveCardSet → SecondAttacker transition draws one per live-zone card;
    // take the baseline after it so the ability's own draw/move is what is measured.
    game.advance_to_phase(Phase::LiveCardSetSecondAttacker);
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    // Hand pick for the deck move: the only card in hand before the draw is
    // the marker (the draw appends after it).
    game.assert_pending_choice_type("SelectCard", "hand pick for deck top/bottom");
    game.select_indices(&[0]);
    game.assert_pending_choice_type("SelectTarget", "deck top or bottom");
    game.select_option(1); // bottom

    let live_id = game.state.player1.live_card_zone.cards[0];
    assert_eq!(
        game.state.mods.get_score_modifier(live_id),
        1,
        "このカードのスコアを＋１"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.last(),
        Some(&marker),
        "the hand card went to the BOTTOM of the deck"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "one draw and one card placed back: the deck size is unchanged"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "one draw and one hand card moved out: the hand size is unchanged"
    );
}

/// One non-『Aqours』 member on stage gates the whole ability: no score, no
/// draw, no hand-move prompt.
#[test]
fn non_aqours_member_gates_the_whole_ability() {
    let (mut game, live) = setup(false);

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    // Baseline after the live-zone count draw so only the ability is measured.
    game.advance_to_phase(Phase::LiveCardSetSecondAttacker);
    let deck_before = game.state.player1.main_deck.cards.len();
    let hand_before = game.state.player1.hand.cards.len();
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    assert!(
        !game.has_pending_choice(),
        "no prompt when a stage member is not 『Aqours』"
    );
    let live_id = game.state.player1.live_card_zone.cards[0];
    assert_eq!(
        game.state.mods.get_score_modifier(live_id),
        0,
        "no score bonus outside the all-Aqours case"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "no draw"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "no hand card moved"
    );
}
