//! Q354 — Circle of Love `PL!N-bp8-029-L` (ライブ成功時): per 2 surplus
//! heart02, score +1 (max +3), then lose all surplus hearts. The surplus
//! count is the snapshot taken at performance end: a heart02 gained by
//! Setsuna's own ライブ成功時 (energy under her → +1 constant heart02)
//! resolved BEFORE Circle's ability does not change it.
//!
//! Walk idiom copied from
//! `live_success_energy_deck_under_setsuna_bp7_007_real_live_test.rs`.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::Phase;
use rabuka_engine::zones::MemberArea;

const SETSUNA: &str = "PL!N-bp7-007-R＋";
const CIRCLE: &str = "PL!N-bp8-029-L"; // need heart02:2 + heart0:1, score 1
const ENERGY: &str = "LL-E-001-SD";

struct Walk {
    game: TestGame,
    setsuna: i16,
    circle: i16,
    saw_ordering_prompt: bool,
}

/// Real live walk: Setsuna alone on stage with `energy_under` energy cards
/// under her (constant heart02 = energy_under), Circle performed, then at
/// victory determination the live-success abilities resolve with Setsuna
/// chosen FIRST in the ordering prompt.
fn walk(energy_under: usize) -> Walk {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(ENERGY);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    let setsuna = game.new_id(SETSUNA);
    game.assert_card_identity(setsuna, SETSUNA);
    game.state.player1.stage.stage = [-1, setsuna, -1];
    for _ in 0..energy_under {
        let e = game.new_id(ENERGY);
        game.state
            .player1
            .stage
            .place_under_card(MemberArea::Center, e);
    }
    fill_energy_deck(&mut game, 0, 8);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        energy_under as i16,
        "premise: constant heart02 equals the energy under her"
    );

    let circle = game.id(CIRCLE);
    game.assert_card_identity(circle, CIRCLE);
    game.add_to_hand(circle);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(circle);
    game.advance_to_phase(Phase::LiveVictoryDetermination);

    // Victory determination: success-zone choice (if prompted), then the
    // ライブ成功時 ordering — Setsuna first.
    game.pass();
    let mut saw_ordering_prompt = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard < 16, "Q354: runaway prompt loop");
        match game.get_pending_choice().clone() {
            Choice::SelectLiveSuccess { options, .. } => {
                let idx = game
                    .state
                    .player1
                    .live_card_zone
                    .cards
                    .iter()
                    .position(|&c| c == circle)
                    .expect("Q354: Circle must be selectable");
                let opt = options
                    .iter()
                    .position(|o| o.card_index == idx)
                    .expect("Q354: options must name Circle's slot");
                game.select_option(opt as i16);
            }
            Choice::SelectAutoAbility { options, .. } => {
                saw_ordering_prompt = true;
                let opt = options
                    .iter()
                    .position(|o| o.card_id == Some(setsuna))
                    .expect("Q354: Setsuna's live-success must be orderable");
                game.select_option(opt as i16);
            }
            Choice::SelectTarget { target, .. } if target == "conditional_optional" => {
                game.select_option(0);
            }
            other => panic!("Q354: unexpected prompt: {other:?}"),
        }
    }

    // The snapshot's per-colour surplus (computed before ライブ成功時
    // abilities) is the premise every leg reads: heart02 surplus equals
    // total heart02 (1 + energy_under) minus the 3 the allocation fills
    // (need heart02×2 + colourless×1, the latter also paid from heart02).
    let snap = game
        .state
        .performance_snapshots
        .iter()
        .rev()
        .find(|s| s.player_id == "p1")
        .expect("Q354 premise: a P1 performance snapshot exists");
    assert_eq!(
        snap.surplus_hearts[HeartColor::Heart02.index()],
        (energy_under - 2) as u8,
        "Q354 premise: snapshot surplus heart02 = (1 + {energy_under}) − 3 filled"
    );
    assert!(
        game.state.p1_live_success_this_turn,
        "premise: Circle's live succeeded"
    );
    Walk { game, setsuna, circle, saw_ordering_prompt }
}

fn energy_under_count(game: &TestGame, area: MemberArea) -> usize {
    game.state
        .player1
        .stage
        .get_under_cards(area)
        .iter()
        .filter(|&&c| game.db.get_card(c).is_some_and(|x| x.is_energy()))
        .count()
}

/// Q354 — the ruling's exact shape: surplus heart02 = 3 at performance
/// end (energy under = 5). Setsuna resolves FIRST and gains +1 heart02 of
/// constant — a recomputed surplus would read 4 and score +2; Circle
/// scores +1 from the frozen 3, as ruled.
#[test]
fn q354_setsuna_first_gain_does_not_change_circle_bonus() {
    let w = walk(5);
    let game = &w.game;

    assert!(
        w.saw_ordering_prompt,
        "Q354: the ライブ成功時 ordering must be prompt-driven so Setsuna-first is real"
    );
    assert_eq!(
        energy_under_count(game, MemberArea::Center),
        6,
        "Q354 premise: Setsuna's live-success placed its energy under her (5+1)"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(w.circle),
        1,
        "Q354: ⌊3 surplus heart02 / 2⌋ = +1 score, frozen at performance end"
    );
}

/// Q354 leg — surplus 5 (energy under = 7): frozen score ⌊5/2⌋ = +2. A
/// recomputed surplus after Setsuna's gain would read 6 and score +3.
#[test]
fn q354_surplus_five_scores_two_not_three() {
    let w = walk(7);
    let game = &w.game;

    assert!(w.saw_ordering_prompt, "Q354: Setsuna-first ordering must occur");
    assert_eq!(
        energy_under_count(game, MemberArea::Center),
        8,
        "Q354 premise: Setsuna's energy placement fired (7+1)"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(w.circle),
        2,
        "Q354: ⌊5 / 2⌋ = +2 from the snapshot, not ⌊6 / 2⌋ = +3 recomputed"
    );
}

/// Q354 boundary — surplus exactly 2 (energy under = 4): +1. The pair
/// boundary ⌊2/2⌋ is inclusive, and Setsuna's gain (would-be 3) must not
/// change it either way.
#[test]
fn q354_surplus_two_boundary_scores_one() {
    let w = walk(4);
    let game = &w.game;

    assert!(w.saw_ordering_prompt, "Q354: Setsuna-first ordering must occur");
    assert_eq!(
        energy_under_count(game, MemberArea::Center),
        5,
        "Q354 premise: Setsuna's energy placement fired (4+1)"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(w.circle),
        1,
        "Q354: ⌊2 / 2⌋ = +1 at the exact pair boundary"
    );
}

/// Q354 zero leg — surplus 0 (energy under = 2: heart02 total 3, all
/// filled): no bonus, and Setsuna's +1 constant afterwards (would-be
/// surplus 1) still earns nothing.
#[test]
fn q354_surplus_zero_scores_nothing() {
    let w = walk(2);
    let game = &w.game;

    assert!(w.saw_ordering_prompt, "Q354: Setsuna-first ordering must occur");
    assert_eq!(
        energy_under_count(game, MemberArea::Center),
        3,
        "Q354 premise: Setsuna's energy placement fired (2+1)"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(w.circle),
        0,
        "Q354: ⌊0 / 2⌋ = 0 — the post-resolution gain creates no bonus"
    );
}
