//! PL!S-sd1-019-SD 未来の僕らは知ってるよ ab#0 (ライブ成功時): from your own
//! yell-revealed cards, add one 『Aqours』 LIVE card to hand.
//!
//! The card appears across the suite only as a fixture; this drives its own
//! LiveSuccess and pins both filters (group AND card type).
use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::RevealType;

const ACTOR: &str = "PL!S-sd1-019-SD";
const FILLER: &str = "PL!-sd1-010-SD";
const AQOURS_LIVE: &str = "PL!S-bp2-021-L";
const OTHER_LIVE: &str = "PL!-sd1-020-SD"; // μ's live

fn setup() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id(ACTOR);
    game.assert_card_identity(me, ACTOR);
    game.state.player1.hand.cards.push(me);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    game.state.clear_revealed_cards();
    (game, me)
}

fn reveal_yell(game: &mut TestGame, no: &str) -> i16 {
    let id = game.new_id(no);
    game.state.resolution_zone.cards.push(id);
    game.state
        .push_revealed_card(id, None, false, Some(0), RevealType::Yell);
    id
}

#[test]
fn takes_the_aqours_live_and_leaves_another_group_live() {
    let (mut game, me) = setup();
    let aqours = reveal_yell(&mut game, AQOURS_LIVE);
    let other = reveal_yell(&mut game, OTHER_LIVE);
    game.assert_card_in_group(aqours, "Aqours", "the legal pick");
    game.assert_card_in_group(other, "μ's", "the distractor live is another group");
    game.state.yell_occurred = true;

    fire_trigger(&mut game, me, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&["SelectCard"], &[0]);

    assert!(
        game.state.player1.hand.cards.contains(&aqours),
        "『Aqours』のライブカードを1枚手札に加える"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&other),
        "a μ's live is not an 『Aqours』 live"
    );
}
