//! 園田海未 `PL!-pb2-004-PP` / `-R` (自動・ターン1回)
//!
//! {{jidou.png|自動}}{{turn1.png|ターン1回}}自分がエールしたとき、エールにより公開された
//! 自分のカードの中にある{{icon_score.png|スコア}}を持つ『μ's』のカード1枚につき、
//! 1枚追加でエールを行う。
//!
//! This ability performed **zero** extra yells for every board before the fix.
//! `execute_perform_yell` read the per-unit pool from `selection.moved_cards`
//! unconditionally, and nothing has moved when this fires, so the count was always 0.
//! The zone is the reveal buffer (`per_unit_type: revealed_cards`), not the moved-card
//! pool. docs/FINDINGS.md PUZ has the measurement.
//!
//! The observable is the DECK SHRINK: each extra yell draws `total_blade` cards, so
//! `n` qualifying cards draw `n × blade`. The tests never hard-code the blade count —
//! they compare magnitudes against each other, so a fixture or blade-modifier change
//! cannot silently turn them into tautologies.
//!
//! Two filters stack on the count: 『μ's』 and {{icon_score}}. Both are pinned
//! separately, using the same fixture set as
//! `pb2_mus_score_cards_per_blade_pl_pb2_004_pp_test.rs` (the 常時 half of the same
//! card), so a change to either filter shows up in one of the two files.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::Phase;

const UMI: &str = "PL!-pb2-004-PP";
/// μ's (BiBi) live carrying the スコア icon — the counted kind.
const MUS_SCORE: &str = "PL!-bp4-026-L";
/// μ's (Printemps) live printing the ドロー icon instead — right group, wrong icon.
const MUS_DRAW: &str = "PL!-bp6-023-L";
/// DOLLCHESTRA live carrying the スコア icon — right icon, wrong group.
const NON_MUS_SCORE: &str = "PL!HS-bp1-019-L";
const FILLER: &str = "PL!-sd1-010-SD";

/// Drive the 自動 ability the way the other yell-triggered auto tests do: seed the
/// trigger, then dispatch the named ability directly.
fn trigger_auto(game: &mut TestGame, umi: i16) {
    let card = game.state.card_database.get_card(umi).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("自動"))
        .expect("PL!-pb2-004-PP should have a 自動 ability");
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        AbilityTrigger::Auto,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(umi),
        None,
        None,
    );
    game.state.process_pending_auto_abilities(&pid);
}

/// How many cards one board's worth of extra yells draws off the top of the deck.
fn extra_yell_draws(revealed: &[(&str, usize)]) -> usize {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let umi = game.id(UMI);
    game.assert_card_identity(umi, UMI);
    game.state.player1.stage.stage = [-1, umi, -1];

    // Deep enough that the draw never refreshes from the waitroom mid-yell, which
    // would make the shrink count ambiguous.
    let filler = game.id(FILLER);
    for _ in 0..60 {
        game.state.player1.main_deck.cards.push(filler);
    }

    for (card_no, count) in revealed {
        let id = game.id(card_no);
        for _ in 0..*count {
            game.state.push_revealed_card(id, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
        }
    }
    game.state.yell_occurred = true;
    game.state.current_phase = Phase::Main;

    let before = game.state.player1.main_deck.cards.len();
    trigger_auto(&mut game, umi);
    before - game.state.player1.main_deck.cards.len()
}

/// 「1枚につき、1枚追加でエールを行う」 — one qualifying reveal is one extra yell.
/// The ability used to do nothing here, so this is the direct regression guard.
#[test]
fn one_qualifying_reveal_performs_one_extra_yell() {
    let draws = extra_yell_draws(&[(MUS_SCORE, 1)]);
    assert!(
        draws > 0,
        "one 『μ's』 card with the スコア icon must perform an extra yell, which \
         draws at least one card off the deck; got {draws}"
    );
}

/// Two qualifying cards are twice the yells — the count is per card, not a flat one.
#[test]
fn two_qualifying_reveals_perform_two_extra_yells() {
    let one = extra_yell_draws(&[(MUS_SCORE, 1)]);
    let two = extra_yell_draws(&[(MUS_SCORE, 2)]);
    assert!(one > 0, "precondition: a single qualifying card draws something");
    assert_eq!(
        two,
        2 * one,
        "two qualifying cards are two extra yells; one yell draws {one} cards, so \
         two must draw {two_expected}",
        two_expected = 2 * one
    );
}

/// Three is where a flat-1 or off-by-one count shows up clearly.
#[test]
fn three_qualifying_reveals_perform_three_extra_yells() {
    let one = extra_yell_draws(&[(MUS_SCORE, 1)]);
    let three = extra_yell_draws(&[(MUS_SCORE, 3)]);
    assert!(one > 0, "precondition: a single qualifying card draws something");
    assert_eq!(
        three,
        3 * one,
        "three qualifying cards are three extra yells"
    );
}

/// With nothing qualifying the ability does not fire at all, so the deck is untouched.
#[test]
fn no_reveal_performs_no_extra_yell() {
    assert_eq!(
        extra_yell_draws(&[]),
        0,
        "no revealed card means the 「スコアを持つ」 condition fails, so no yell"
    );
}

/// 『μ's』 is a filter on the COUNTED cards: a score-icon live from another group
/// passes the trigger condition but contributes no unit.
#[test]
fn a_non_mus_card_with_the_score_icon_contributes_no_extra_yell() {
    assert_eq!(
        extra_yell_draws(&[(NON_MUS_SCORE, 3)]),
        0,
        "three DOLLCHESTRA lives with the スコア icon fail 『μ's』, so the count is 0"
    );
}

/// {{icon_score}} is a filter on the COUNTED cards: a μ's live that prints the
/// ドロー icon instead contributes no unit.
#[test]
fn a_mus_card_with_the_draw_icon_contributes_no_extra_yell() {
    assert_eq!(
        extra_yell_draws(&[(MUS_DRAW, 3)]),
        0,
        "three μ's lives printing the ドロー icon fail 「スコアを持つ」"
    );
}

/// Mixed board: only the qualifying card counts, so the draw matches one yell.
#[test]
fn a_mixed_reveal_counts_only_the_qualifying_card() {
    let one = extra_yell_draws(&[(MUS_SCORE, 1)]);
    let mixed = extra_yell_draws(&[(MUS_SCORE, 1), (MUS_DRAW, 1), (NON_MUS_SCORE, 1)]);
    assert!(one > 0, "precondition: a single qualifying card draws something");
    assert_eq!(
        mixed, one,
        "among three revealed cards only the μ's スコア-icon one qualifies, so this \
         is the same as the single-card board"
    );
}
