//! The three ライブ成功時 score conditions that read the CHEER-REVEALED pool —
//! each one was on the trigger-gap worklist (shared-pool mutation: they read
//! `revealed_cards`, the pool the performance-phase drain rebuilds from):
//!
//! * idx 316 `PL!-bp8-023-L` Snow halation ab#1 — ≥6 revealed cards hold
//!   b_heart08 → this card's score +2. No card PRINTS b_heart08, so the
//!   positive case must run through the ab#0 grant
//!   (「コスト4以下のブレードハートを持たないメンバーカードはb_heart08を持つ」,
//!   idx 315) — the designed pair.
//! * idx 473 `PL!N-bp7-025-L` — ≥3 DISTINCT heart colours (01..06) among the
//!   revealed → +1 (`unit: types`).
//! * idx 475 `PL!N-bp7-026-L` — ≥2 revealed members WITHOUT a blade heart →
//!   +1 (`card_property: has_blade_heart` + `negation`, the PL!S-bp3-019-L
//!   polarity trap — pinned here on the card_count path).
//!
//! Every case pins the boundary from BOTH sides.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const SNOW: &str = "PL!-bp8-023-L";
const RAINBOW: &str = "PL!N-bp7-025-L";
const NOBLADE: &str = "PL!N-bp7-026-L";

/// Non-blade members, cost 4 — qualify for the orange grant.
const NB_H01: &str = "PL!-PR-007-PR";
const NB_H02: &str = "PL!N-bp1-019-N";
const NB_H03: &str = "PL!-PR-001-PR";
/// Blade-heart members (b_heart03) — must NOT count as 非ブレードハート.
const BLADER: &str = "PL!-PR-003-PR";

fn setup(card_no: &str) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let card = game.id(card_no);
    game.state.player1.stage.stage[0] = card;
    game.state.yell_occurred = true;
    (game, card)
}

fn score_of(game: &TestGame, card: i16) -> i16 {
    game.state.mods.get_score_modifier(card)
}

#[test]
fn snow_halation_grant_then_six_orange_reveals_score_plus2() {
    let (mut game, snow) = setup(SNOW);
    let ids: Vec<i16> = [NB_H01, NB_H02, NB_H03, NB_H01, NB_H02, NB_H03]
        .iter()
        .map(|no| game.id(no))
        .collect();
    for &cid in &ids {
        game.state.push_revealed_card(
            cid,
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
    }

    // ab#0 grants the orange blade heart to the qualifying reveals…
    fire_trigger(&mut game, snow, AbilityTrigger::LiveStart, "ライブ開始時");
    // …ab#1 counts them.
    fire_trigger(&mut game, snow, AbilityTrigger::LiveSuccess, "ライブ成功時");

    assert_eq!(
        score_of(&game, snow),
        2,
        "6 revealed cards holding (granted) b_heart08 must grant +2"
    );
}

#[test]
fn snow_halation_five_orange_reveals_no_score() {
    let (mut game, snow) = setup(SNOW);
    let ids: Vec<i16> = [NB_H01, NB_H02, NB_H03, NB_H01, NB_H02]
        .iter()
        .map(|no| game.id(no))
        .collect();
    for &cid in &ids {
        game.state.push_revealed_card(
            cid,
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
    }

    fire_trigger(&mut game, snow, AbilityTrigger::LiveStart, "ライブ開始時");
    fire_trigger(&mut game, snow, AbilityTrigger::LiveSuccess, "ライブ成功時");

    assert_eq!(
        score_of(&game, snow),
        0,
        "5 is one short of 6 — the threshold must not round up"
    );
}

#[test]
fn snow_halation_revealed_bladers_do_not_count_without_the_grant() {
    // The grant only reaches cost<=4 non-blade members; printed blade hearts
    // (b_heart03) never become orange, and WITHOUT ab#0 nothing else does.
    let (mut game, snow) = setup(SNOW);
    let ids: Vec<i16> = [BLADER, BLADER, BLADER, BLADER, BLADER, BLADER]
        .iter()
        .map(|no| game.id(no))
        .collect();
    for &cid in &ids {
        game.state.push_revealed_card(
            cid,
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
    }

    fire_trigger(&mut game, snow, AbilityTrigger::LiveStart, "ライブ開始時");
    fire_trigger(&mut game, snow, AbilityTrigger::LiveSuccess, "ライブ成功時");

    assert_eq!(
        score_of(&game, snow),
        0,
        "b_heart03 carriers are not b_heart08 — the orange grant must not \
         reach printed blade hearts"
    );
}

#[test]
fn three_distinct_heart_colors_among_reveals_score_plus1() {
    let (mut game, rainbow) = setup(RAINBOW);
    let ids: Vec<i16> = [NB_H01, NB_H02, NB_H03]
        .iter()
        .map(|no| game.id(no))
        .collect();
    for &cid in &ids {
        game.state.push_revealed_card(
            cid,
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
    }

    fire_trigger(&mut game, rainbow, AbilityTrigger::LiveSuccess, "ライブ成功時");

    assert_eq!(
        score_of(&game, rainbow),
        1,
        "heart01 + heart02 + heart03 = 3 distinct colours → +1"
    );
}

#[test]
fn two_distinct_heart_colors_among_reveals_no_score() {
    let (mut game, rainbow) = setup(RAINBOW);
    let ids: Vec<i16> = [NB_H01, NB_H02, NB_H01]
        .iter()
        .map(|no| game.id(no))
        .collect();
    for &cid in &ids {
        game.state.push_revealed_card(
            cid,
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
    }

    fire_trigger(&mut game, rainbow, AbilityTrigger::LiveSuccess, "ライブ成功時");

    assert_eq!(
        score_of(&game, rainbow),
        0,
        "only 2 distinct colours — 3種類以上 must not be met"
    );
}

#[test]
fn two_non_blade_members_among_reveals_score_plus1() {
    let (mut game, noblade) = setup(NOBLADE);
    let ids: Vec<i16> = [NB_H01, NB_H02]
        .iter()
        .map(|no| game.id(no))
        .collect();
    for &cid in &ids {
        game.state.push_revealed_card(
            cid,
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
    }

    fire_trigger(&mut game, noblade, AbilityTrigger::LiveSuccess, "ライブ成功時");

    assert_eq!(
        score_of(&game, noblade),
        1,
        "2 revealed members without blade hearts → +1 (the negated \
         has_blade_heart property must be honoured on the count path)"
    );
}

#[test]
fn one_non_blade_member_among_reveals_no_score() {
    let (mut game, noblade) = setup(NOBLADE);
    let ids: Vec<i16> = [NB_H01, BLADER]
        .iter()
        .map(|no| game.id(no))
        .collect();
    for &cid in &ids {
        game.state.push_revealed_card(
            cid,
            None,
            false,
            Some(0),
            rabuka_engine::game_state::RevealType::Yell,
        );
    }

    fire_trigger(&mut game, noblade, AbilityTrigger::LiveSuccess, "ライブ成功時");

    assert_eq!(
        score_of(&game, noblade),
        0,
        "the blade-heart carrier must not satisfy 「ブレードハートを持たない」 \
         — property polarity on the card_count path"
    );
}
