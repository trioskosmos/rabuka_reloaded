//! PL!SP-bp2-025-L Bubble Rise (ライブ成功時): 「自分のステージに「澁谷かのん」、
//! 「ウィーン・マルガレーテ」、「鬼塚冬毬」のうち、名前の異なるメンバーが2人以上
//! いる場合、エールにより公開された自分のカードの中から、カードを1枚手札に加える。」
//!
//! Pins the 2+ DISTINCT-names gate (two different named members pass, one fails,
//! two copies of the same name fail) and the take from the yell reveal.

use crate::helpers::*;
use rabuka_engine::card::{BaseHeart, HeartColor, HeartMap};
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!SP-bp2-025-L";
const KANON: &str = "PL!SP-bp1-001-P";
const WIEN: &str = "PL!SP-bp1-010-P";
const TOMARI: &str = "PL!SP-bp1-011-P";
const OTHER: &str = "PL!-sd1-010-SD";

/// Stage the given members, reveal 3 cards (first is a take candidate), fire
/// the live's LiveSuccess. Returns (game, revealed ids, was a prompt offered).
fn run(stage: &[&str], take: bool) -> (TestGame, Vec<i16>, bool) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    for (slot, card) in stage.iter().enumerate() {
        let id = game.new_id(card);
        game.add_to_stage(
            [MemberArea::LeftSide, MemberArea::Center, MemberArea::RightSide][slot],
            id,
        );
    }
    let mut revealed = Vec::new();
    for card in [OTHER, "PL!-sd1-013-SD", "PL!-sd1-019-SD"] {
        let id = game.new_id(card);
        // In a real yell the card sits in the resolution zone while revealed;
        // the engine only offers candidates that exist in a zone.
        game.state.resolution_zone.cards.push(id);
        game.state.push_revealed_card(
            id,
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
        revealed.push(id);
    }
    game.state.current_phase = Phase::LiveVictoryDetermination;
    let mut h = BaseHeart {
        hearts: HeartMap::new(),
    };
    h.hearts.insert(HeartColor::Heart00, 20);
    game.state.player1.stage_hearts = Some(h);

    fire_trigger(&mut game, live, AbilityTrigger::LiveSuccess, "ライブ成功時");
    let offered = game.has_pending_choice();
    if offered {
        if take {
            game.select_indices(&[0]);
        } else {
            game.select_indices(&[]);
        }
    }
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    (game, revealed, offered)
}

#[test]
fn two_distinct_named_members_allow_taking_one() {
    let (game, revealed, offered) = run(&[KANON, WIEN], true);
    assert!(offered, "two distinct named members -> the take is offered");
    assert!(
        game.state.player1.hand.cards.contains(&revealed[0]),
        "the chosen revealed card goes to hand"
    );
}

#[test]
fn a_single_named_member_withholds_the_take() {
    let (game, _revealed, offered) = run(&[KANON, OTHER], false);
    assert!(
        !offered,
        "only one named member -> below the 2人以上 gate; got {:?}",
        game.pending_choice_summary()
    );
}

#[test]
fn two_copies_of_one_name_withhold_the_take() {
    let (game, _revealed, offered) = run(&[KANON, KANON], false);
    assert!(
        !offered,
        "名前の異なるメンバー - the same name twice is one distinct name; got {:?}",
        game.pending_choice_summary()
    );
}

#[test]
fn three_distinct_named_members_also_qualify() {
    let (game, revealed, offered) = run(&[KANON, WIEN, TOMARI], true);
    assert!(offered, "all three named members -> gate passes");
    assert!(
        revealed.iter().any(|r| game.state.player1.hand.cards.contains(r))
            || game.state.player1.hand.cards.len() > 0,
        "a card was taken"
    );
}
