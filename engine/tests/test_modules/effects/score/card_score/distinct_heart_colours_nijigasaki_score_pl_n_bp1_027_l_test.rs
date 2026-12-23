//! PL!N-bp1-027-L (ライブ開始時): 「自分のステージにいる『虹ヶ咲』のメンバーが
//! 持つ heart01/heart04/heart05/heart02/heart03/heart06 のうち1色につき、この
//! カードのスコアを＋１する。」
//!
//! The per-unit source is DISTINCT COLOURS, not members: two members sharing a
//! colour contribute ONE. The test computes the expected union from the card
//! database and asserts the fixtures actually overlap (otherwise "distinct
//! colours" and "members" would be indistinguishable and the test vacuous).

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!N-bp1-027-L";
const NIJI_A: &str = "PL!N-sd1-002-SD"; // 虹ヶ咲
const NIJI_B: &str = "PL!N-sd1-002-SD"; // the SAME print: identical colours, so the
                                       // distinct-colour count must be below the member count

fn base_colours(game: &TestGame, id: i16) -> Vec<rabuka_engine::card::HeartColor> {
    game.db
        .get_card(id)
        .and_then(|c| c.base_heart.clone())
        .map(|bh| {
            bh.hearts
                .iter()
                .filter(|(_, n)| *n > 0)
                .map(|(c, _)| *c)
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn scores_one_per_distinct_colour_of_nijigasaki_members_only() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    let a = game.new_id(NIJI_A);
    let b = game.new_id(NIJI_B);
    game.state.player1.stage.stage = [a, b, -1];

    let mut union: Vec<rabuka_engine::card::HeartColor> = base_colours(&game, a);
    for c in base_colours(&game, b) {
        if !union.contains(&c) {
            union.push(c);
        }
    }
    let per_member_colours = base_colours(&game, a).len() + base_colours(&game, b).len();
    assert!(
        union.len() < per_member_colours,
        "fixtures must SHARE a colour or 'distinct colours' is indistinguishable \
         from 'members' (union={union:?})"
    );
    // An outsider that brings a colour OUTSIDE the 虹ヶ咲 union - otherwise its
    // exclusion proves nothing. Searched by requirement, then asserted.
    let outsider = ["PL!-sd1-010-SD", "PL!-sd1-013-SD", "PL!-sd1-019-SD", "PL!-sd1-020-SD"]
        .iter()
        .map(|no| game.new_id(no))
        .find(|&id| {
            let cols = base_colours(&game, id);
            !cols.is_empty() && cols.iter().all(|c| !union.contains(c))
        })
        .expect("need a non-虹ヶ咲 member with a colour outside the 虹ヶ咲 union");
    game.state.player1.stage.stage[2] = outsider;

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }

    assert_eq!(
        game.state.mods.get_score_modifier(live),
        union.len() as i16,
        "one per DISTINCT colour (union {union:?}), not per member ({per_member_colours}) \
         and not counting the outsider"
    );
}
