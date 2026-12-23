//! PL!SP-bp1-026-L (ライブ開始時): 「自分の、ステージと控え室に名前の異なる
//! 『Liella!』のメンバーが5人以上いる場合、このカードを成功させるための必要
//! ハートは heart02×2 heart03×2 heart06×2 になる。」
//!
//! Pins the 5-distinct-name threshold across BOTH zones (stage + waitroom) and
//! the exact resulting heart profile.

use crate::helpers::*;
use rabuka_engine::card::{CardType, HeartColor};
use rabuka_engine::core::game_modifiers::ModifierEntry;
use rabuka_engine::core::types::AbilityTrigger;

const LIVE: &str = "PL!SP-bp1-026-L";

fn need(game: &TestGame, live: i16, color: HeartColor) -> i16 {
    game.state
        .mods
        .need_heart_modifiers
        .get(&live)
        .and_then(|m| m.get(&color))
        .map_or(0, ModifierEntry::total)
}

/// IDs of `n` Liella! members with pairwise distinct names, found in the DB.
fn distinct_liella_members(game: &mut TestGame, n: usize) -> Vec<i16> {
    let mut seen: Vec<String> = Vec::new();
    let mut out: Vec<i16> = Vec::new();
    for (id, card) in game.db.iter_cards() {
        if card.card_type != CardType::Member {
            continue;
        }
        if !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            id,
            Some("Liella!"),
        ) {
            continue;
        }
        let key = card.name_key.to_string();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        out.push(game.new_id(card.card_no.as_ref()));
        if out.len() == n {
            break;
        }
    }
    assert_eq!(out.len(), n, "the DB must hold {n} distinct-named Liella! members");
    out
}

/// Stage `stage_n` and waitroom `wait_n` distinct-named Liella! members.
fn run(stage_n: usize, wait_n: usize) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.player1.stage.stage = [-1, -1, -1];
    let members = distinct_liella_members(&mut game, stage_n + wait_n);
    for (i, &id) in members.iter().take(stage_n).enumerate() {
        game.state.player1.stage.stage[i] = id;
    }
    for &id in members.iter().skip(stage_n) {
        game.state.player1.waitroom.cards.push(id);
    }

    fire_trigger(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時");
    while game.has_pending_choice() {
        game.select_indices(&[]);
    }
    (game, live)
}

#[test]
fn five_distinct_names_across_both_zones_set_the_heart_profile() {
    let (game, live) = run(3, 2);
    assert_eq!(need(&game, live, HeartColor::Heart02), 2);
    assert_eq!(need(&game, live, HeartColor::Heart03), 2);
    assert_eq!(need(&game, live, HeartColor::Heart06), 2);
}

#[test]
fn four_distinct_names_change_nothing() {
    let (game, live) = run(2, 2);
    assert_eq!(need(&game, live, HeartColor::Heart02), 0);
    assert_eq!(need(&game, live, HeartColor::Heart03), 0);
    assert_eq!(need(&game, live, HeartColor::Heart06), 0);
}
