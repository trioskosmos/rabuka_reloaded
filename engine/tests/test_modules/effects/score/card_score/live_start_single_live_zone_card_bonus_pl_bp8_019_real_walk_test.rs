/// PL!-bp8-019-L (友情ノーチェンジ) — ライブ開始時:
///   if this turn's live-card zone has at most one card, this live gains +2.
///
/// The card is referenced widely as fodder but its own LiveStart score branch
/// has no scanner-visible driver. These tests walk a real live and name the
/// `FirstAttackerPerformance` window where the trigger is dispatched.
use crate::helpers::*;
use rabuka_engine::game_state::Phase;

fn walk_live_start(extra_live: bool) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);

    // にこ supplies heart01/03/06 and enough colourless heart0 without any
    // waitroom setup, so her own 25-card LiveStart gate stays closed.
    let member = game.id("PL!-sd1-009-SD");
    game.state.player1.stage.stage = [member, -1, -1];

    let live = game.id("PL!-bp8-019-L");
    game.assert_card_identity(live, "PL!-bp8-019-L");

    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.state.player1.hand.cards.push(live);
    game.set_live_card(live);
    if extra_live {
        let other = game.id("PL!-sd1-020-SD");
        game.state.player1.hand.cards.push(other);
        game.set_live_card(other);
    }
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    // The +2 is offered as an auto ability on entering the live; accept it.
    game.drain_choices_strict(&["SelectAutoAbility"], &[0]);
    (game, live)
}

#[test]
fn real_live_start_single_live_zone_card_grants_plus_two() {
    let (game, live) = walk_live_start(false);
    assert_eq!(
        game.state.player1.live_card_zone.cards.len(),
        1,
        "precondition: only this live card was placed in the zone"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        2,
        "このターン、ライブカード置き場に置かれたカードが1枚以下 → +2"
    );
}

#[test]
fn real_live_start_two_live_zone_cards_grant_nothing() {
    let (game, live) = walk_live_start(true);
    assert_eq!(
        game.state.player1.live_card_zone.cards.len(),
        2,
        "precondition: two cards were placed in the live-card zone"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "2 placed live cards exceed the 1-card bound → no bonus"
    );
}
