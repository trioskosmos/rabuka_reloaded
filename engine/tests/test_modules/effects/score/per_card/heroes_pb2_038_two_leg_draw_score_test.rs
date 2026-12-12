//! Aqours☆HEROES `PL!S-pb2-038-L` ab#0 (ライブ成功時, idx 1049 —
//! PBLS02 QA): if an 『Aqours』 live card is among your yell reveals,
//! draw 1 card. If 2+ revealed 『Aqours』 members have NO blade
//! heart, this card scores +1. The legs are independent.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!S-pb2-038-L";
const AQ_LIVE: &str = "PL!S-sd1-020-SD";
const MUS_LIVE: &str = "PL!-sd1-020-SD";
const AQ_BH: &str = "PL!S-PR-014-PR"; // Aqours member WITH blade heart
const AQ_NOBH: &str = "PL!S-PR-013-PR"; // Aqours member, no blade heart
const AQ_NOBH2: &str = "PL!S-PR-016-PR";

struct Outcome {
    drew_top: bool,
    score_mod: i16,
}

fn setup_fire(game: &mut TestGame, revealed_nos: &[&str]) -> Outcome {
    fill_decks_default(game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    for no in revealed_nos {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        match *no {
            AQ_BH => assert!(
                game.db.get_card(id).is_some_and(|c| c.has_blade_heart()),
                "precondition: {no} HAS a blade heart"
            ),
            AQ_NOBH | AQ_NOBH2 => {
                assert!(
                    !game.db.get_card(id).is_some_and(|c| c.has_blade_heart()),
                    "precondition: {no} has NO blade heart"
                );
                game.assert_card_in_group(id, "Aqours", "seeded member is Aqours");
            }
            AQ_LIVE => {
                assert!(
                    game.db.get_card(id).is_some_and(|c| c.is_live()),
                    "precondition: {no} is a live card"
                );
                game.assert_card_in_group(id, "Aqours", "seeded live is Aqours");
            }
            MUS_LIVE => assert!(
                game.db.get_card(id).is_some_and(|c| c.is_live()),
                "precondition: {no} is a live card"
            ),
            _ => {}
        }
        game.state.push_revealed_card(id, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    }
    let top = game.state.player1.main_deck.cards[0];

    fire_trigger(game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    game.drain_choices_strict(&[], &[]);

    Outcome {
        drew_top: game.state.player1.hand.cards.contains(&top),
        score_mod: game.state.mods.get_score_modifier(live),
    }
}

#[test]
fn heroes_pb2_038_both_legs_draw_and_score() {
    let mut game = TestGame::new(load_real_database());
    let o = setup_fire(&mut game, &[AQ_LIVE, AQ_NOBH, AQ_NOBH2]);
    assert!(o.drew_top, "Aqours live among reveals -> draw 1");
    assert_eq!(o.score_mod, 1, "2+ bladeless Aqours members -> +1 score");
}

#[test]
fn heroes_pb2_038_live_leg_only() {
    let mut game = TestGame::new(load_real_database());
    // Aqours live present, but only ONE bladeless Aqours member.
    let o = setup_fire(&mut game, &[AQ_LIVE, AQ_BH, AQ_NOBH]);
    assert!(o.drew_top, "draw leg fires");
    assert_eq!(o.score_mod, 0, "score leg needs 2+ bladeless Aqours members");
}

#[test]
fn heroes_pb2_038_score_leg_only() {
    let mut game = TestGame::new(load_real_database());
    // No Aqours live, but 2 bladeless Aqours members.
    let o = setup_fire(&mut game, &[AQ_NOBH, AQ_NOBH2]);
    assert!(!o.drew_top, "no Aqours live among reveals — no draw");
    assert_eq!(o.score_mod, 1, "score leg fires independently");
}

#[test]
fn heroes_pb2_038_neither_leg() {
    let mut game = TestGame::new(load_real_database());
    // μ's live (wrong group for leg 1) + only 1 bladeless Aqours member.
    let o = setup_fire(&mut game, &[MUS_LIVE, AQ_NOBH]);
    assert!(!o.drew_top, "μ's live does not satisfy the Aqours-live leg");
    assert_eq!(o.score_mod, 0, "1 bladeless Aqours member is below the 2+ gate");
}
