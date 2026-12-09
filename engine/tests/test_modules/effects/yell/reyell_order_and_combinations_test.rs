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
const DAISUKI: &str = "PL!S-bp3-020-L"; // live, re-yell when <=2 blade_heart revealed
const UMI: &str = "PL!-pb2-004-R"; // 1 blade, +1 card per revealed μ's score card
const NATSUMI: &str = "PL!SP-pb2-020-R"; // 2 blades, discard Liella! live -> +2 yell cards
const MIRAI: &str = "PL!S-bp6-021-L"; // live, discard 1 bladeless Aqours -> +(cost/5, max 4) cards
const MITSUKI: &str = "PL!HS-bp6-027-L"; // live, discard up to 3 bladeless 蓮ノ空 -> +discarded cards
const HIKARI: &str = "PL!-pb2-039-L"; // live, LiveStart: >=2 μ's in success -> +10 yell cards
const WIEN: &str = "PL!SP-bp2-010-P"; // member, LiveStart: other member on stage -> -8 yell cards
const AQUARIUM: &str = "PL!S-bp7-022-L"; // live, 常時: yell from bottom of deck

const FILLER_BH: &str = "PL!-sd1-010-SD"; // 1 blade, has blade heart (heart01)
const BLADELESS_ENERGY: &str = "LL-E-001-SD"; // no blade heart
const MUS_SCORE_LIVE: &str = "PL!-bp4-026-L"; // μ's live with score icon (and blade heart)
const LIELLA_LIVE: &str = "PL!SP-sd1-023-SD"; // Liella! live for Natsumi hand discard
const HASU_NO_BH: &str = "PL!HS-bp1-010-N"; // 蓮ノ空 member, NO blade heart
const AQOURS_COST10_NO_BH: &str = "PL!S-bp5-001-R+"; // Aqours cost 10, NO blade heart -> +2 cards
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

/// 4. Daisuki (`PL!S-bp3-020-L`) + Umi (`PL!-pb2-004-R`) in BOTH resolution orders:
///    - Order A (Daisuki first, then Umi): Daisuki replaces initial yell with
///      fresh `blades` cards containing 2 μ's score lives -> Umi then sees 2
///      score lives and appends 2 more cards -> final = `blades + 2` cards, 2 notes.
///    - Order B (Umi first, then Daisuki): Umi sees 1 initial μ's score live and
///      appends 1 card -> Daisuki then discards ALL (`blades + 1`) cards and
///      replaces with fresh `blades` cards (0 score lives) -> final = `blades` cards, 0 notes.
fn run_daisuki_and_umi(daisuki_first: bool) -> (usize, u8) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let umi = game.new_id(UMI);
    let filler_stage = game.new_id(FILLER_BH);
    let daisuki = game.new_id(DAISUKI);
    game.state.player1.stage.stage = [umi, filler_stage, -1];
    game.state.player1.hand.cards.push(daisuki);

    let blades = game
        .state
        .player1
        .stage
        .total_blades(&game.db, &game.state.mods.blade_modifiers, &game.state.mods.orientation_modifiers, false)
        as usize;

    let mut seq = Vec::new();
    // Initial yell (`blades` cards): 1 MUS_SCORE_LIVE (has blade_heart) + rest BLADELESS_ENERGY
    // -> total blade_heart cards = 1 <= 2 (so Daisuki triggers) AND 1 μ's score card (so Umi triggers).
    seq.push(game.new_id(MUS_SCORE_LIVE));
    for _ in 1..blades {
        seq.push(game.new_id(BLADELESS_ENERGY));
    }
    if daisuki_first {
        // Daisuki's re-yell (`blades` cards): 2 MUS_SCORE_LIVE + rest BLADELESS_ENERGY
        seq.push(game.new_id(MUS_SCORE_LIVE));
        seq.push(game.new_id(MUS_SCORE_LIVE));
        for _ in 2..blades {
            seq.push(game.new_id(BLADELESS_ENERGY));
        }
        // Umi's 2 additional cards: 2 FILLER_BH
        seq.push(game.new_id(FILLER_BH));
        seq.push(game.new_id(FILLER_BH));
    } else {
        // Umi's 1 additional card: BLADELESS_ENERGY (so total blade_heart stays 1 <= 2!)
        seq.push(game.new_id(BLADELESS_ENERGY));
        // Daisuki's re-yell (`blades` cards): all FILLER_BH (0 score icons)
        for _ in 0..blades {
            seq.push(game.new_id(FILLER_BH));
        }
    }
    seed_p1_deck_top_first(&mut game, &seq);
    fill_p2_deck(&mut game);

    set_live_and_start_yell(&mut game, daisuki);

    // Find which SelectAutoAbility option is Daisuki vs Umi.
    let pick = match game.get_pending_choice() {
        Choice::SelectAutoAbility { options, .. } => {
            let daisuki_idx = options
                .iter()
                .position(|o| {
                    o.card_name.contains("ダイスキ") || o.ability_text.contains("もう一度エール")
                })
                .expect("Daisuki option present");
            let umi_idx = options
                .iter()
                .position(|o| {
                    o.card_name.contains("海未") || o.ability_text.contains("追加でエール")
                })
                .expect("Umi option present");
            if daisuki_first { daisuki_idx } else { umi_idx }
        }
        other => panic!("expected SelectAutoAbility for Daisuki+Umi, got {other:?}"),
    };
    game.select_option(pick as i16);

    while game.has_pending_choice() {
        match game.get_pending_choice() {
            Choice::SelectAutoAbility { .. } => game.select_option(0),
            Choice::SelectCard { count, .. } => {
                game.select_indices(&(0..*count).collect::<Vec<_>>());
            }
            other => panic!("unexpected choice: {other:?}"),
        }
    }
    assert_no_waitroom_duplicates(&game, if daisuki_first { "daisuki_first" } else { "umi_first" });

    let snap = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == game.state.player1.id)
        .expect("p1 snapshot");
    (snap.yell_cards.len(), snap.note_icons)
}

#[test]
fn daisuki_and_umi_both_orders_compose_exactly() {
    let (len_a, notes_a) = run_daisuki_and_umi(true);
    let (len_b, notes_b) = run_daisuki_and_umi(false);
    // Stage has Umi + FILLER_BH; in Order A Daisuki re-yells `blades` (with 2 score cards)
    // and Umi adds 2 -> `len_a == len_b + 2`, `notes_a == 2`, `notes_b == 0`.
    assert_eq!(len_a, len_b + 2, "Daisuki->Umi appends 2 cards on top of re-yell");
    assert_eq!(notes_a, 2, "Daisuki->Umi keeps the 2 score icons from Daisuki's re-yell");
    assert_eq!(notes_b, 0, "Umi->Daisuki replaces Umi's yell and initial score icon with 0");
}

/// 5. Umi (`PL!-pb2-004-R`) + 月夜見海月 (`PL!HS-bp6-027-L`) in a REAL
///    performance phase in BOTH orders:
///    Mitsuki actually draws & reveals `discarded` cards from deck (no dead
///    `modify_yell_count` delta!) and produces zero waitroom duplicates.
fn run_umi_and_mitsuki_real_perf(umi_first: bool) -> (usize, usize) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let umi = game.new_id(UMI);
    let f1 = game.new_id(FILLER_BH);
    let f2 = game.new_id(FILLER_BH);
    let mitsuki = game.new_id(MITSUKI);
    game.state.player1.stage.stage = [umi, f1, f2];
    game.state.player1.hand.cards.push(mitsuki);

    let blades = game
        .state
        .player1
        .stage
        .total_blades(&game.db, &game.state.mods.blade_modifiers, &game.state.mods.orientation_modifiers, false)
        as usize;
    assert!(blades >= 3);

    // Initial yell (`blades` cards): 1 MUS_SCORE_LIVE + 2 HASU_NO_BH + rest FILLER_BH
    let mut seq = Vec::new();
    seq.push(game.new_id(MUS_SCORE_LIVE));
    seq.push(game.new_id(HASU_NO_BH));
    seq.push(game.new_id(HASU_NO_BH));
    for _ in 3..blades {
        seq.push(game.new_id(FILLER_BH));
    }
    // Next card drawn by Umi (if Umi first) OR Mitsuki (if Mitsuki first):
    // 1 HASU_NO_BH + 3 FILLER_BH
    seq.push(game.new_id(HASU_NO_BH));
    for _ in 0..4 {
        seq.push(game.new_id(FILLER_BH));
    }
    seed_p1_deck_top_first(&mut game, &seq);
    fill_p2_deck(&mut game);

    set_live_and_start_yell(&mut game, mitsuki);

    let pick = match game.get_pending_choice() {
        Choice::SelectAutoAbility { options, .. } => {
            let umi_idx = options
                .iter()
                .position(|o| o.card_name.contains("海未") || o.ability_text.contains("μ's"))
                .expect("Umi option");
            let mit_idx = options
                .iter()
                .position(|o| o.card_name.contains("月夜見") || o.ability_text.contains("蓮ノ空"))
                .expect("Mitsuki option");
            if umi_first { umi_idx } else { mit_idx }
        }
        other => panic!("expected SelectAutoAbility, got {other:?}"),
    };
    game.select_option(pick as i16);

    let mut mitsuki_eligible = 0usize;
    let mut mitsuki_discarded = 0usize;
    while game.has_pending_choice() {
        match game.get_pending_choice().clone() {
            Choice::SelectAutoAbility { .. } => game.select_option(0),
            Choice::SelectCard {
                count,
                filtered_indices,
                ..
            } => {
                mitsuki_eligible = filtered_indices.as_ref().map_or(count, Vec::len);
                let take = count.min(mitsuki_eligible);
                mitsuki_discarded = take;
                game.select_indices(&(0..take).collect::<Vec<_>>());
            }
            other => panic!("unexpected choice: {other:?}"),
        }
    }
    assert_no_waitroom_duplicates(&game, if umi_first { "umi_then_mitsuki" } else { "mitsuki_then_umi" });
    (mitsuki_eligible, mitsuki_discarded)
}

#[test]
fn umi_and_mitsuki_real_performance_both_orders() {
    let (elig_umi_first, disc_umi_first) = run_umi_and_mitsuki_real_perf(true);
    let (elig_mit_first, disc_mit_first) = run_umi_and_mitsuki_real_perf(false);
    assert_eq!(elig_mit_first, 2, "Mitsuki first sees only the 2 initial HASU_NO_BH");
    assert_eq!(disc_mit_first, 2);
    assert_eq!(
        elig_umi_first, 3,
        "Umi first reveals a 3rd HASU_NO_BH, expanding Mitsuki's eligible set to 3"
    );
    assert_eq!(disc_umi_first, 3);
}

/// The bot acts only through `generate_possible_actions`. At Mitsuki's
/// 8.3.14 pause the revealed cards sit in the boxed `PendingPerformance`
/// resolution zone (the live `gs.resolution_zone` was `mem::take`n), so the
/// zone-membership filter in `select_card_candidates` dropped every
/// candidate and the prompt offered only empty-select + skip — the bot
/// could never take the extra yells (32/32 empty answers in arena audits).
/// The generated actions must offer one pick per eligible revealed card.
#[test]
fn mitsuki_revealed_prompt_offers_per_card_actions() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let f1 = game.new_id(FILLER_BH);
    let f2 = game.new_id(FILLER_BH);
    let f3 = game.new_id(FILLER_BH);
    let mitsuki = game.new_id(MITSUKI);
    game.state.player1.stage.stage = [f1, f2, f3];
    game.state.player1.hand.cards.push(mitsuki);

    // Initial yell (3 blades): 2 eligible 蓮ノ空 bladeless + 1 filler.
    let mut seq = vec![
        game.new_id(HASU_NO_BH),
        game.new_id(HASU_NO_BH),
        game.new_id(FILLER_BH),
    ];
    for _ in 0..4 {
        seq.push(game.new_id(FILLER_BH));
    }
    seed_p1_deck_top_first(&mut game, &seq);
    fill_p2_deck(&mut game);
    set_live_and_start_yell(&mut game, mitsuki);

    let filtered = match game.get_pending_choice().clone() {
        Choice::SelectCard {
            zone,
            filtered_indices,
            ..
        } => {
            assert_eq!(zone, "revealed_cards");
            filtered_indices.expect("eligible revealed indices")
        }
        other => panic!("expected Mitsuki revealed SelectCard, got {other:?}"),
    };
    assert_eq!(filtered.len(), 2, "two eligible revealed 蓮ノ空 cards");

    let actions = rabuka_engine::game_setup::generate_possible_actions(&game.state);
    let picks: Vec<_> = actions
        .iter()
        .filter(|a| {
            a.action_type == rabuka_engine::game_setup::ActionType::ChoiceSelect
                && a.parameters
                    .as_ref()
                    .and_then(|p| p.card_indices.as_ref())
                    .is_some_and(|idx| !idx.is_empty())
        })
        .collect();
    assert_eq!(
        picks.len(),
        filtered.len(),
        "one generated pick action per eligible revealed card; actions: {:?}",
        actions
            .iter()
            .map(|a| (a.action_type, a.parameters.clone()))
            .collect::<Vec<_>>()
    );
    for &fi in &filtered {
        assert!(
            picks.iter().any(|a| {
                a.parameters
                    .as_ref()
                    .and_then(|p| p.card_indices.as_ref())
                    .is_some_and(|idx| idx.contains(&fi))
            }),
            "a pick must exist for filtered index {fi}"
        );
    }
}

/// 6. Natsumi (`PL!SP-pb2-020-R`) + MIRAI TICKET (`PL!S-bp6-021-L`) in BOTH orders:
///    - Natsumi first: reveals 2 cards (including a cost-10 bladeless Aqours member!),
///      then MIRAI TICKET discards it and reveals 10/5 = 2 more cards -> total = blades + 4.
///    - MIRAI TICKET first: discards an initial cost-10 bladeless Aqours member and
///      reveals 2 cards, then Natsumi reveals 2 cards -> total = blades + 4.
fn run_natsumi_and_mirai(natsumi_first: bool) -> usize {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let natsumi = game.new_id(NATSUMI);
    let mirai = game.new_id(MIRAI);
    let liella_disc = game.new_id(LIELLA_LIVE);
    game.state.player1.stage.stage = [natsumi, -1, -1];
    game.state.player1.hand.cards.push(mirai);
    game.state.player1.hand.cards.push(liella_disc);

    let blades = game
        .state
        .player1
        .stage
        .total_blades(&game.db, &game.state.mods.blade_modifiers, &game.state.mods.orientation_modifiers, false)
        as usize;

    let mut seq = Vec::new();
    // Initial yell (`blades` cards): 1 AQOURS_COST10_NO_BH + rest FILLER_BH
    seq.push(game.new_id(AQOURS_COST10_NO_BH));
    for _ in 1..blades {
        seq.push(game.new_id(FILLER_BH));
    }
    // 4 additional cards (2 from Natsumi, 2 from MIRAI TICKET)
    for _ in 0..4 {
        seq.push(game.new_id(FILLER_BH));
    }
    seed_p1_deck_top_first(&mut game, &seq);
    fill_p2_deck(&mut game);

    set_live_and_start_yell(&mut game, mirai);

    let pick = match game.get_pending_choice() {
        Choice::SelectAutoAbility { options, .. } => {
            let nat_idx = options
                .iter()
                .position(|o| o.card_name.contains("夏美") || o.ability_text.contains("Liella!"))
                .expect("Natsumi option");
            let mir_idx = options
                .iter()
                .position(|o| o.card_name.contains("MIRAI") || o.ability_text.contains("Aqours"))
                .expect("MIRAI TICKET option");
            if natsumi_first { nat_idx } else { mir_idx }
        }
        other => panic!("expected SelectAutoAbility, got {other:?}"),
    };
    game.select_option(pick as i16);

    while game.has_pending_choice() {
        match game.get_pending_choice() {
            Choice::SelectAutoAbility { .. } => game.select_option(0),
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            other => panic!("unexpected choice: {other:?}"),
        }
    }
    assert_no_waitroom_duplicates(&game, if natsumi_first { "natsumi_first" } else { "mirai_first" });
    let snap = game
        .state
        .performance_snapshots
        .iter()
        .find(|s| s.player_id == game.state.player1.id)
        .expect("p1 snapshot");
    snap.yell_cards.len()
}

#[test]
fn natsumi_and_mirai_ticket_both_orders_reveal_exact_cards() {
    let total_a = run_natsumi_and_mirai(true);
    let total_b = run_natsumi_and_mirai(false);
    // Natsumi has 2 blades -> 2 initial + 2 (Natsumi) + 2 (MIRAI cost 10 / 5) = 6
    assert_eq!(total_a, 6, "Natsumi->MIRAI: 2 initial + 2 + 2 = 6");
    assert_eq!(total_b, 6, "MIRAI->Natsumi: 2 initial + 2 + 2 = 6");
}

/// 7. LiveStart `modify_yell_count` (`PL!-pb2-039-L` +10 and `PL!SP-bp2-010-P` -8)
///    actually changes the revealed card count in REAL performance phases (not
///    just legacy `perform_cheer_check`), AND Dia's re-yell honors it too.
#[test]
fn live_start_modify_yell_count_plus_ten_works_in_real_performance() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let dia = game.new_id(DIA); // 3 blades
    let hikari = game.new_id(HIKARI);
    // Put 2 μ's cards in success_live_card_zone so 僕たちはひとつの光 triggers +10!
    game.state
        .player1
        .success_live_card_zone
        .add_card(game.new_id(SIMPLE_LIVE));
    game.state
        .player1
        .success_live_card_zone
        .add_card(game.new_id(MUS_SCORE_LIVE));
    game.state.player1.stage.stage = [dia, -1, -1];
    game.state.player1.hand.cards.push(hikari);

    let mut seq = Vec::new();
    for _ in 0..30 {
        seq.push(game.new_id(FILLER_BH));
    }
    seed_p1_deck_top_first(&mut game, &seq);
    fill_p2_deck(&mut game);

    set_live_and_start_yell(&mut game, hikari);

    // 3 blades + 10 from 僕たちはひとつの光 = 13 cards revealed!
    assert_eq!(
        game.state.initial_yell_revealed_cards.len(),
        13,
        "PL!-pb2-039-L +10 must apply in real player_perform_live (3 + 10 = 13)"
    );
    // Dia triggers (all FILLER_BH, no live cards) -> accept re-yell -> must ALSO yell 13!
    let count = match game.get_pending_choice() {
        Choice::SelectCard { count, .. } => *count,
        other => panic!("expected Dia discard prompt, got {other:?}"),
    };
    assert_eq!(count, 13);
    game.select_indices(&(0..count).collect::<Vec<_>>());
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        game.state.re_yell_revealed_cards.len(),
        13,
        "Dia's re-yell must also honor the +10 live-scoped yell count modifier"
    );
    assert_no_waitroom_duplicates(&game, "hikari_plus_ten_and_dia");
}

#[test]
fn live_start_modify_yell_count_wien_minus_eight_works_in_real_performance() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wien = game.new_id(WIEN);
    let other = game.new_id(FILLER_BH);
    let live = game.new_id(SIMPLE_LIVE);
    game.state.player1.stage.stage = [wien, other, -1];
    game.state.player1.hand.cards.push(live);

    let base_blades = game
        .state
        .player1
        .stage
        .total_blades(&game.db, &game.state.mods.blade_modifiers, &game.state.mods.orientation_modifiers, false);
    // Give +10 blades so base_blades + 10 - 8 > 0 and we can verify exact -8 delta.
    game.state.mods.add_blade_modifier(wien, 10);
    let expected = (base_blades + 10).saturating_sub(8) as usize;

    let mut seq = Vec::new();
    for _ in 0..20 {
        seq.push(game.new_id(FILLER_BH));
    }
    seed_p1_deck_top_first(&mut game, &seq);
    fill_p2_deck(&mut game);

    set_live_and_start_yell(&mut game, live);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.initial_yell_revealed_cards.len(),
        expected,
        "Wien -8 must reduce revealed cards in real player_perform_live"
    );
}

/// 8. `yell_from_bottom` (`PL!S-bp7-022-L` 恋になりたいAQUARIUM) is honored by
///    additional yells (`PL!SP-pb2-020-R` 鬼塚夏美) as well as the initial yell.
#[test]
fn yell_from_bottom_respected_by_additional_yell() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let natsumi = game.new_id(NATSUMI); // 2 blades
    let aquarium = game.new_id(AQUARIUM);
    let liella_disc = game.new_id(LIELLA_LIVE);
    game.state.player1.stage.stage = [natsumi, -1, -1];
    game.state.player1.hand.cards.push(aquarium);
    game.state.player1.hand.cards.push(liella_disc);

    // `Deck::draw()` removes from index 0 (top), `Deck::draw_bottom()` pops
    // from the back (bottom). Put 20 top cards first, then [bot3, bot2, bot1, bot0]
    // at the back so draw_bottom pops bot0, bot1 (initial) then bot2, bot3 (Natsumi).
    game.state.player1.main_deck.cards.clear();
    for _ in 0..20 {
        let top = game.new_id(BLADELESS_ENERGY);
        game.state.player1.main_deck.cards.push(top);
    }
    let bot0 = game.new_id(FILLER_BH);
    let bot1 = game.new_id(FILLER_BH);
    let bot2 = game.new_id(MUS_SCORE_LIVE);
    let bot3 = game.new_id(MUS_SCORE_LIVE);
    game.state.player1.main_deck.cards.push(bot3);
    game.state.player1.main_deck.cards.push(bot2);
    game.state.player1.main_deck.cards.push(bot1);
    game.state.player1.main_deck.cards.push(bot0);
    fill_p2_deck(&mut game);

    set_live_and_start_yell(&mut game, aquarium);

    assert_eq!(
        game.state.initial_yell_revealed_cards.as_slice(),
        &[bot0, bot1],
        "initial yell draws from deck bottom"
    );
    assert!(game.has_pending_choice(), "Natsumi optional discard prompt");
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.re_yell_revealed_cards.as_slice(),
        &[bot2, bot3],
        "additional yell must ALSO draw from deck bottom when yell_from_bottom is active"
    );
    assert_no_waitroom_duplicates(&game, "yell_from_bottom_natsumi");
}
