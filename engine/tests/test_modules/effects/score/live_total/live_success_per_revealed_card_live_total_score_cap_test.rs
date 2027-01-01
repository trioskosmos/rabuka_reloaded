//! 若菜四季 `PL!SP-pb2-008-PP` / `-R` (ライブ成功時)
//!
//! エールにより公開された自分のカードの中にあるブレードハートを持たない『Liella!』の
//! メンバーカード２枚につき、ライブの合計スコアを＋１する。この能力では合計スコアは
//! ２までしか増えない。
//!
//! **The counted zone is the REVEAL buffer** — 「エールにより公開された自分のカードの
//! 中」. It used to be read from the under-member stacks, because the parser derived the
//! zone from the counter noun 「枚」 plus `card_type: member_card` and never looked at
//! which zone the clause actually named (`per_unit_type: under_member`). The count was
//! therefore taken over a set the printed text never mentions. docs/FINDINGS.md PUZ has
//! the measurement; `cards_stacked_under_a_member_are_not_counted` is the regression
//! guard for the half that was wrong.
//!
//! The bonus is `floor(matching / 2)` capped at 2 (`max_repeats: 2`, i.e. 「合計スコアは
//! ２までしか増えない」), and it lands on the live's TOTAL score — never as a per-card
//! modifier on a stage member.

use crate::helpers::*;
use rabuka_engine::card::{BaseHeart, HeartColor, HeartMap};
use rabuka_engine::game_state::Phase;
use rabuka_engine::game_state::RevealType;
use rabuka_engine::turn::TurnEngine;

const SHIKI: &str = "PL!SP-pb2-008-R";
/// Liella! member WITHOUT a blade heart — the counted kind.
const QUALIFYING: &str = "PL!SP-sd1-002-SD";
/// Liella! member WITH a blade heart (CatChu!) — excluded by 「持たない」.
const BLADE_HEART_LELLA: &str = "PL!SP-sd1-001-SD";
/// 虹ヶ咲 member WITHOUT a blade heart — fails on the group alone, so the group
/// filter is isolated from the property filter.
const OTHER_GROUP: &str = "PL!N-bp7-006-P";

fn trigger_and_drain(game: &mut TestGame) {
    game.state.current_phase = Phase::LiveVictoryDetermination;
    // This helper is the single door every test in this file dispatches through, so
    // the window is asserted HERE rather than at each call site. Without it a
    // zero-matching test is indistinguishable from a closed window, and a "no cap
    // needed" positive would fail for a reason that has nothing to do with the
    // count under test.
    assert!(
        game.state.should_trigger_live_success(&game.state.player1),
        "precondition: the ライブ成功時 window must be OPEN — each caller seeds \
         stage_hearts and zones the live card, and if those stop sufficing the \
         dispatch below is a silent no-op"
    );
    TurnEngine::trigger_live_success_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");
    // Drain any remaining choices (e.g. from the live card's own LiveSuccess)
    loop {
        if !game.state.has_pending_choice() {
            break;
        }
        let choice = game.state.get_pending_choice().unwrap().clone();
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { allow_skip, .. } => {
                if allow_skip {
                    TurnEngine::resume_with_choice(&mut game.state, None, Some(vec![].into()))
                        .expect("skip select card");
                } else {
                    break;
                }
            }
            rabuka_engine::ability::types::Choice::SelectTarget { options, .. } => {
                if let Some(opts) = options {
                    if !opts.is_empty() {
                        TurnEngine::resume_with_choice(&mut game.state, Some(0), None)
                            .expect("select option 0");
                    }
                }
            }
            _ => break,
        }
        game.state.process_pending_auto_abilities("p1");
    }
}

/// Shiki on stage next to a second Liella! member, a live card in the live zone
/// (required for `should_trigger_live_success`) and decks deep enough to survive
/// any incidental draw. Reveals are added by the individual tests.
fn setup() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let shiki = game.id(SHIKI);
    let kanon = game.id(BLADE_HEART_LELLA);
    game.assert_card_identity(shiki, SHIKI);
    game.assert_card_cost(shiki, 17);

    game.state.player1.stage.stage = [kanon, shiki, -1];
    game.state
        .player1
        .live_card_zone
        .cards
        .push(game.id("PL!-sd1-020-SD"));

    let mut h = BaseHeart {
        hearts: HeartMap::new(),
    };
    for color in [
        HeartColor::Heart01,
        HeartColor::Heart02,
        HeartColor::Heart03,
        HeartColor::Heart04,
        HeartColor::Heart05,
        HeartColor::Heart06,
        HeartColor::Heart00,
    ] {
        h.hearts.insert(color, 20);
    }
    game.state.player1.stage_hearts = Some(h);

    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }

    (game, shiki)
}

/// Reveal `count` copies of `card_no`, owned by player 1.
fn reveal(game: &mut TestGame, card_no: &str, count: usize) {
    let id = game.id(card_no);
    for _ in 0..count {
        game.state
            .push_revealed_card(id, None, false, Some(0), RevealType::Yell);
    }
}

/// The live-total bonus for a board whose only contents are the given reveals.
fn bonus(reveals: &[(&str, usize)]) -> i16 {
    let (mut game, _) = setup();
    for (card_no, count) in reveals {
        reveal(&mut game, card_no, *count);
    }
    trigger_and_drain(&mut game);
    game.state.mods.p1_constant_total_score_bonus
}

/// Six qualifying reveals are 3 units raw, and the printed cap holds it to 2.
#[test]
fn six_qualifying_reveals_are_capped_at_two() {
    assert_eq!(
        bonus(&[(QUALIFYING, 6)]),
        2,
        "6 qualifying reveals / 2 = 3 raw, 「合計スコアは２までしか増えない」 → +2"
    );
}

/// The cap is reachable exactly, not merely approached.
#[test]
fn four_qualifying_reveals_reach_the_cap_exactly() {
    assert_eq!(
        bonus(&[(QUALIFYING, 4)]),
        2,
        "4 / 2 = 2 units, exactly the printed cap"
    );
}

#[test]
fn two_qualifying_reveals_grant_one() {
    assert_eq!(bonus(&[(QUALIFYING, 2)]), 1, "2 / 2 = 1 unit → +1");
}

/// 「２枚につき」 rounds DOWN: a single leftover card is not a unit.
#[test]
fn three_qualifying_reveals_round_down_to_one() {
    assert_eq!(
        bonus(&[(QUALIFYING, 3)]),
        1,
        "3 / 2 = 1 unit (floor), not 1.5 → +1"
    );
}

#[test]
fn one_qualifying_reveal_is_below_one_unit() {
    assert_eq!(
        bonus(&[(QUALIFYING, 1)]),
        0,
        "1 / 2 = 0 units — a single card does not reach the first unit"
    );
}

#[test]
fn no_reveals_grant_nothing() {
    assert_eq!(bonus(&[]), 0, "no revealed cards → no live total bonus");
}

/// 「ブレードハートを持たない」 is a property of the COUNTED card. A Liella! member
/// that carries one must not be counted, or every reveal would qualify.
#[test]
fn a_revealed_member_with_a_blade_heart_is_not_counted() {
    assert_eq!(
        bonus(&[(BLADE_HEART_LELLA, 4)]),
        0,
        "four Liella! members that all carry a blade heart are 「持たない」 by \
         definition of the printed clause"
    );
    // Paired positive: the same magnitude of qualifying cards does pay out, so the
    // zero above is the property filter and not a broken fixture.
    assert_eq!(bonus(&[(QUALIFYING, 4)]), 2, "control: qualifying cards pay");
}

/// 「『Liella!』のメンバーカード」 — a blade-less member of another group fails on the
/// group alone.
#[test]
fn a_revealed_member_of_another_group_is_not_counted() {
    assert_eq!(
        bonus(&[(OTHER_GROUP, 6)]),
        0,
        "6 blade-less 虹ヶ咲 members fail 『Liella!』, so no unit is reached"
    );
}

/// The regression guard for PUZ: cards stacked UNDER a stage member are not
/// reveals. Before the fix this exact board paid +2, because `per_unit_type` said
/// `under_member` and the reveal clause was counted there instead.
#[test]
fn cards_stacked_under_a_member_are_not_counted() {
    let (mut game, shiki) = setup();
    let qualifying = game.id(QUALIFYING);
    // Stack six qualifying cards under Shiki's own area.
    let slot = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .position(|&c| c == shiki)
        .expect("Shiki is on the stage");
    for _ in 0..6 {
        game.state.player1.stage.under_cards[slot].push(qualifying);
    }
    trigger_and_drain(&mut game);
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 0,
        "「エールにより公開された自分のカードの中」 counts the reveal buffer — six \
         cards under a member are not revealed by a yell, so nothing is counted"
    );
}

/// 「自分の」 — the opponent's reveals belong to a different clause.
#[test]
fn the_opponents_reveals_are_not_counted() {
    let (mut game, _) = setup();
    let qualifying = game.id(QUALIFYING);
    for _ in 0..6 {
        game.state
            .push_revealed_card(qualifying, None, false, Some(1), RevealType::Yell);
    }
    trigger_and_drain(&mut game);
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus, 0,
        "six qualifying cards revealed for player 2 must not raise player 1's total"
    );
}
