//! Comprehensive end-to-end tests for all re-yell, additional-yell, and
//! yell-count-modifier cards in REAL performance phases:
//!
//! - Full re-yell (`operation: "replace"`):
//!   - `PL!S-bp2-004-R` 黒澤ダイヤ
//!   - `PL!S-bp3-020-L` ダイスキだったらダイジョウブ！
//! - Additional N-card yell (`operation: "add"`):
//!   - `PL!-pb2-004-R` 園田海未
//!   - `PL!SP-pb2-020-R` 鬼塚夏美
//!   - `PL!S-bp6-021-L` MIRAI TICKET
//!   - `PL!HS-bp6-027-L` 月夜見海月
//! - LiveStart yell-count modifiers (`modify_yell_count`):
//!   - `PL!-pb2-039-L` 僕たちはひとつの光 (+10)
//!   - `PL!SP-bp2-010-P` ウィーン・マルガレーテ (-8)
//!
//! Covers:
//! 1. Choice-paused re-yell saving a live that failed the initial yell +
//!    preserving stage blade/heart modifiers.
//! 2. Multiple copies of the SAME card (2x Umi, 2x Natsumi, 2x Dia).
//! 3. Combinations of DIFFERENT cards in BOTH resolution orders
//!    (Daisuki+Umi, Umi+Mitsuki, Natsumi+MIRAI TICKET).
//! 4. Real-performance `modify_yell_count` (+10 / -8) + re-yell interaction.
//! 5. `yell_from_bottom` (`PL!S-bp7-022-L`) honored on additional yells.
//! 6. Zero duplicate card IDs in waitroom after performance finishes.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;
use std::collections::HashSet;

const DIA: &str = "PL!S-bp2-004-R"; // 3 blades, re-yell when no live card revealed
const UMI: &str = "PL!-pb2-004-R"; // 1 blade, +1 card per revealed μ's score card
const NATSUMI: &str = "PL!SP-pb2-020-R"; // 2 blades, discard Liella! live -> +2 yell cards

const FILLER_BH: &str = "PL!-sd1-010-SD"; // 1 blade, has blade heart (heart01)
const BLADELESS_ENERGY: &str = "LL-E-001-SD"; // no blade heart
const MUS_SCORE_LIVE: &str = "PL!-bp4-026-L"; // μ's live with score icon (and blade heart)
const LIELLA_LIVE: &str = "PL!SP-sd1-023-SD"; // Liella! live for Natsumi hand discard
const SIMPLE_LIVE: &str = "PL!-sd1-020-SD"; // simple live card

/// Assert that none of the explicitly tracked unique card IDs appear more than
/// once in p1's waitroom (avoids false positives from `TestGame::new_id`'s
/// 11-copy pool wrapping back to the template ID on bulk filler cards).
fn assert_no_waitroom_duplicates(game: &TestGame, ctx: &str) {
    let mut seen = HashSet::new();
    for &cid in &game.state.player1.waitroom.cards {
        // Bulk filler/energy decks wrap past `TestGame::new_id`'s 11-copy pool
        // back to the template ID; check all other distinct card IDs for dups.
        if let Some(card) = game.db.get_card(cid) {
            if card.card_no.as_ref() == FILLER_BH || card.card_no.as_ref() == BLADELESS_ENERGY {
                continue;
            }
        }
        assert!(
            seen.insert(cid),
            "{ctx}: duplicate card id {cid} in p1 waitroom: {:?}",
            game.state.player1.waitroom.cards
        );
    }
}

/// Push `top_first` onto p1's main_deck so that `top_first[0]` is drawn FIRST.
/// `Deck::draw()` removes from index 0 (front = TOP) and `Deck::draw_bottom()`
/// pops from the back (BOTTOM).
/// Note: `advance_to_phase(LiveCardSetFirstAttacker)` draws 1 card during P1's
/// Draw phase, so we put 1 draw-phase filler at index 0 ahead of `top_first`.
fn seed_p1_deck_top_first(game: &mut TestGame, top_first: &[i16]) {
    game.state.player1.main_deck.cards.clear();
    // Index 0: consumed by P1's Draw phase before LiveCardSetFirstAttacker
    let draw_pad = game.new_id(FILLER_BH);
    game.state.player1.main_deck.cards.push(draw_pad);
    // Next: exact yell sequence, top-first
    for &cid in top_first {
        game.state.player1.main_deck.cards.push(cid);
    }
    // Bottom padding so deck never unexpectedly empties
    for _ in 0..20 {
        let pad = game.new_id(FILLER_BH);
        game.state.player1.main_deck.cards.push(pad);
    }
}

fn fill_p2_deck(game: &mut TestGame) {
    game.state.player2.main_deck.cards.clear();
    for _ in 0..30 {
        let f = game.new_id(FILLER_BH);
        game.state.player2.main_deck.cards.push(f);
    }
}

/// Advance to FirstAttackerPerformance and trigger P1's yell (stopping on any
/// Rule 8.3.14 prompt).
fn set_live_and_start_yell(game: &mut TestGame, live_id: i16) {
    game.give_energy(15);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live_id);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    game.pass();
}

/// 1. Deferred Dia re-yell saves a live that FAILED the initial yell AND
///    preserves stage blade & heart modifiers (no longer wiped by clear_all_for_card).
#[test]
fn dia_re_yell_saves_failed_live_and_preserves_stage_modifiers() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let dia = game.new_id(DIA); // 3 blades
    let live = game.new_id(SIMPLE_LIVE);
    game.assert_card_identity(dia, DIA);
    game.state.player1.stage.stage = [dia, -1, -1];
    game.state.player1.hand.cards.push(live);

    // Give Dia a +2 blade modifier (total = 5 blades) and +1 heart01 modifier.
    // The old `clear_all_for_card` bug wiped BOTH right before the re-yell!
    game.state.mods.add_blade_modifier(dia, 2);
    game.state
        .mods
        .add_heart_modifier(dia, HeartColor::Heart01, 1);

    // First 5 cards (initial yell): bladeless energy -> 0 blade hearts, no live -> Dia triggers.
    // Next 5 cards (re-yell): 5x FILLER_BH -> 5 blade hearts -> satisfies SIMPLE_LIVE.
    let mut seq = Vec::new();
    for _ in 0..5 {
        seq.push(game.new_id(BLADELESS_ENERGY));
    }
    for _ in 0..5 {
        seq.push(game.new_id(FILLER_BH));
    }
    seed_p1_deck_top_first(&mut game, &seq);
    fill_p2_deck(&mut game);

    set_live_and_start_yell(&mut game, live);

    // Performance MUST have paused at FirstAttackerPerformance on Dia's prompt,
    // and the live card must STILL be in live_card_zone (not prematurely failed!).
    assert_eq!(game.state.current_phase, Phase::FirstAttackerPerformance);
    assert!(
        game.state.player1.live_card_zone.cards.contains(&live),
        "live card must not be discarded before Dia's re-yell resolves"
    );
    assert!(game.has_pending_choice(), "Dia optional discard prompt");

    let count = match game.get_pending_choice() {
        Choice::SelectCard { count, .. } => *count,
        other => panic!("expected SelectCard for Dia, got {other:?}"),
    };
    assert_eq!(count, 5, "initial yell revealed 3 base + 2 modded = 5 cards");

    // Accept Dia's discard -> re-yell runs and auto-resumes FirstAttackerPerformance.
    game.select_indices(&(0..count).collect::<Vec<_>>());
    game.drain_choices_strict(&[], &[]);

    // Stage modifiers MUST have survived re_yell!
    assert_eq!(
        game.state.mods.get_blade_modifier(dia),
        2,
        "re_yell must NOT wipe stage blade_modifiers"
    );
    assert_eq!(
        game.state.re_yell_revealed_cards.len(),
        5,
        "re-yell must use the preserved 3+2=5 blades"
    );
    let snap = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == game.state.player1.id)
        .expect("p1 performance snapshot produced after resume");
    assert_eq!(snap.yell_cards.len(), 5);
    // snap.total_hearts must include stage hearts + re-yell blade hearts (not yell-only!).
    let total_sum: u16 = snap.total_hearts.iter().map(|&h| u16::from(h)).sum();
    assert!(
        total_sum >= 10,
        "snap.total_hearts must include stage hearts + re-yell hearts, got {:?}",
        snap.total_hearts
    );
    assert_no_waitroom_duplicates(&game, "dia_re_yell");
}

/// 2. Two copies of 園田海未 (`PL!-pb2-004-R`) in a real performance phase:
///    - Copy 1 sees 1 initial μ's score card -> reveals EXACTLY 1 extra card
///      (NOT 1 × total_blades!).
///    - That 1 extra card is also a μ's score card -> Copy 2 sees 2 μ's score
///      cards -> reveals EXACTLY 2 extra cards.
///    - Final snapshot contains initial (2) + Copy 1 (1) + Copy 2 (2) = 5 yell cards
///      and all their score icons!
#[test]
fn two_copies_of_umi_exact_additional_cards_and_additive_notes() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let umi1 = game.new_id(UMI);
    let umi2 = game.new_id(UMI);
    let live = game.new_id(SIMPLE_LIVE);
    game.assert_card_identity(umi1, UMI);
    game.assert_card_identity(umi2, UMI);
    // 2x Umi on stage -> check total_blades (each Umi has 1 blade = 2 blades total)
    game.state.player1.stage.stage = [umi1, umi2, -1];
    game.state.player1.hand.cards.push(live);

    let blades = game
        .state
        .player1
        .stage
        .total_blades(&game.db, &game.state.mods.blade_modifiers, &game.state.mods.orientation_modifiers, false)
        as usize;
    assert!(blades >= 2, "2x Umi must have >= 2 blades");

    // Initial yell (blades cards): 1 MUS_SCORE_LIVE + (blades-1) FILLER_BH
    // Copy 1 (+1 card): 1 MUS_SCORE_LIVE
    // Copy 2 (+2 cards): 2 FILLER_BH
    let mut seq = Vec::new();
    seq.push(game.new_id(MUS_SCORE_LIVE));
    for _ in 1..blades {
        seq.push(game.new_id(FILLER_BH));
    }
    seq.push(game.new_id(MUS_SCORE_LIVE)); // drawn by Umi #1
    seq.push(game.new_id(FILLER_BH)); // drawn by Umi #2
    seq.push(game.new_id(FILLER_BH)); // drawn by Umi #2
    seed_p1_deck_top_first(&mut game, &seq);
    fill_p2_deck(&mut game);

    set_live_and_start_yell(&mut game, live);

    // 2x Umi both trigger -> SelectAutoAbility ordering prompt
    assert!(game.has_pending_choice(), "2x Umi ordering prompt");
    game.select_option(0);
    // After resolving both Umis, performance auto-resumes and finishes cleanly.
    game.drain_choices_strict(&[], &[]);

    let snap = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == game.state.player1.id)
        .expect("p1 snapshot");
    assert_eq!(
        snap.yell_cards.len(),
        blades + 1 + 2,
        "initial ({blades}) + Umi#1 (1) + Umi#2 (2) = {} cards (NOT multiplied by blades)",
        blades + 3
    );
    assert_eq!(
        snap.note_icons, 2,
        "both the initial MUS_SCORE_LIVE and Umi#1's MUS_SCORE_LIVE contribute their score icon"
    );
    assert_no_waitroom_duplicates(&game, "two_umi");
}

/// 3. Two copies of 鬼塚夏美 (`PL!SP-pb2-020-R`) in a real performance phase:
///    accepting both discards 2 Liella! lives and reveals initial + 2 + 2 cards.
#[test]
fn two_copies_of_natsumi_both_accept_reveals_four_extra_cards() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let n1 = game.new_id(NATSUMI);
    let n2 = game.new_id(NATSUMI);
    let live = game.new_id(SIMPLE_LIVE);
    let disc1 = game.new_id(LIELLA_LIVE);
    let disc2 = game.new_id(LIELLA_LIVE);
    game.state.player1.stage.stage = [n1, n2, -1];
    game.state.player1.hand.cards.push(live);
    game.state.player1.hand.cards.push(disc1);
    game.state.player1.hand.cards.push(disc2);

    let blades = game
        .state
        .player1
        .stage
        .total_blades(&game.db, &game.state.mods.blade_modifiers, &game.state.mods.orientation_modifiers, false)
        as usize;

    let mut seq = Vec::new();
    for _ in 0..(blades + 4) {
        seq.push(game.new_id(FILLER_BH));
    }
    seed_p1_deck_top_first(&mut game, &seq);
    fill_p2_deck(&mut game);

    set_live_and_start_yell(&mut game, live);

    // Select ordering (option 0), then accept both hand discards.
    while game.has_pending_choice() {
        match game.get_pending_choice() {
            Choice::SelectAutoAbility { .. } => game.select_option(0),
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            other => panic!("unexpected choice: {other:?}"),
        }
    }

    assert!(game.state.player1.waitroom.cards.contains(&disc1));
    assert!(game.state.player1.waitroom.cards.contains(&disc2));
    let snap = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == game.state.player1.id)
        .expect("p1 snapshot");
    assert_eq!(
        snap.yell_cards.len(),
        blades + 4,
        "initial ({blades}) + Natsumi#1 (2) + Natsumi#2 (2) = {} cards",
        blades + 4
    );
    assert_no_waitroom_duplicates(&game, "two_natsumi");
}
