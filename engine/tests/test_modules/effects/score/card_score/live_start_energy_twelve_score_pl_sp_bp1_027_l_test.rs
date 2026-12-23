//! Sing！Shine！Smile！ `PL!SP-bp1-027-L` ab#0 (ライブ開始時, idx 623):
//!
//!   「自分のエネルギーが12枚以上ある場合、このカードのスコアを＋１する。」
//!
//! Driven through a real live-start window (set the live, walk to the
//! performance phase where ライブ開始時 is scanned) rather than a synthetic
//! trigger call. The gate is `>= 12` over the energy-zone count, so 11/12 is
//! the boundary pair and 13 pins that it is a threshold, not an exact count.

use crate::helpers::*;
use rabuka_engine::game_state::Phase;

const LIVE: &str = "PL!SP-bp1-027-L";

/// Real walk to the live-start scan with `energy` active energy cards staged,
/// returning this live's score modifier.
fn score_mod_with_energy(energy: usize) -> i16 {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);

    let filler = game.id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game.give_energy(energy);

    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    game.state.mods.get_score_modifier(live)
}

/// Exactly the printed bound → +1.
#[test]
fn twelve_energy_scores_plus_one() {
    assert_eq!(
        score_mod_with_energy(12),
        1,
        "「12枚以上」 includes 12 → this card's score is +1"
    );
}

/// One short of the bound → nothing.
#[test]
fn eleven_energy_scores_nothing() {
    assert_eq!(
        score_mod_with_energy(11),
        0,
        "11 is below 「12枚以上」 → no score bonus"
    );
}

/// Above the bound → still exactly +1 (a condition, not a per-card multiplier).
#[test]
fn thirteen_energy_still_scores_one() {
    assert_eq!(
        score_mod_with_energy(13),
        1,
        "the printed text is a single +1, not +1 per energy above the bound"
    );
}
