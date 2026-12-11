//! 上原歩夢 `PL!N-bp5-001-R＋` ab#0 (自動, idx 101 — Anniversary2026 QA):
//! when I yell, if my revealed cards' blade hearts contain ≥3 distinct
//! colours among {heart01..heart06, ALL}, gain heart01 until live end;
//! at ≥6 distinct, also gain the constant 「ライブの合計スコアを+1する」
//! until live end.
//!
//! The sibling `distinct_blade_heart_types_three_and_six_gain_heart01_test`
//! pins every threshold synthetically (hand-pushed revealed cards).
//! This file pins the same tiers through a REAL yell: seeded deck top,
//! genuine performance phase (Ayumu blades 4 alone; + Izumi blades 2
//! for the six-reveal tier).

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const AYUMU: &str = "PL!N-bp5-001-R\u{ff0b}"; // blades 4, no base hearts
const IZUMI: &str = "PL!HS-bp5-008-R"; // blades 2 (pads the yell to 6)
const LIVE: &str = "PL!-bp4-026-L"; // score 1, no abilities (live may fail; the yell still runs)
const B01: &str = "PL!-sd1-013-SD";
const B02: &str = "PL!S-PR-017-PR";
const B04: &str = "PL!S-PR-015-PR";
const B05: &str = "PL!S-bp2-015-PR";
const B06: &str = "PL!N-bp1-021-N";
const B03: &str = "PL!-sd1-010-SD";

/// Stage Ayumu (+ optional Izumi), seed the deck top with `seeds`, and
/// run the real performance so the yell reveals exactly the seeds.
/// Returns Ayumu's instance id.
fn real_yell_walk(game: &mut TestGame, seeds: Vec<i16>, with_izumi: bool) -> i16 {
    fill_decks_default(game);
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    for id in &seeds {
        game.state.player1.main_deck.cards.push(*id);
    }
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }

    let ayumu = game.id(AYUMU);
    game.assert_card_identity(ayumu, AYUMU);
    game.add_to_stage(MemberArea::LeftSide, ayumu);
    if with_izumi {
        let izumi = game.id(IZUMI);
        game.assert_card_identity(izumi, IZUMI);
        game.add_to_stage(MemberArea::Center, izumi);
    }

    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    // The traversal draws the deck top into the hand; re-seat the seeds
    // so the yell reveals exactly them (idx39 repair idiom).
    {
        let p1 = &mut game.state.player1;
        p1.hand.cards.retain(|c| !seeds.contains(c));
        p1.main_deck.cards.retain(|c| !seeds.contains(c));
        for (i, id) in seeds.iter().enumerate() {
            p1.main_deck.cards.insert(i, *id);
        }
    }

    game.pass();
    ayumu
}

fn settle_prompts(game: &mut TestGame) {
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "yell auto chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt after real yell: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
}

fn distinct_seed_colours(game: &TestGame, seeds: &[i16]) -> usize {
    let set: std::collections::HashSet<String> = seeds
        .iter()
        .flat_map(|&id| {
            game.db
                .get_card(id)
                .and_then(|c| c.blade_heart.clone())
                .map(|bh| bh.hearts.iter().map(|(k, _)| k.to_string()).collect::<Vec<_>>())
                .unwrap_or_default()
        })
        .collect();
    set.len()
}

#[test]
fn real_yell_three_distinct_blade_colours_grants_heart01_only() {
    let mut game = TestGame::new(load_real_database());
    // 4 reveals (Ayumu blades): colours {01, 02, 04} + a repeat of 01.
    let seeds = vec![
        game.id(B01),
        game.id(B02),
        game.id(B04),
        game.id(B01),
    ];
    assert_ne!(seeds[0], seeds[3], "repeat colour, distinct instance");
    assert_eq!(distinct_seed_colours(&game, &seeds), 3, "fixture: 3 distinct colours");

    let ayumu = real_yell_walk(&mut game, seeds, false);
    settle_prompts(&mut game);

    assert_eq!(
        game.state.mods.get_heart_modifier(ayumu, HeartColor::Heart01),
        1,
        ">=3 distinct blade-heart colours among real yell reveals: +1 heart01"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        0,
        "below 6 distinct colours: no total-score constant gained"
    );
}

/// Tier-2 distinctness: SIX revealed cards spanning only FIVE blade
/// colours (b_heart01 twice, on two different-named cards) must NOT
/// grant the score constant — 「6種類以上」 counts COLOURS, not cards
/// or names. (The tier-2 IR condition is elliptical — no heart_colors
/// of its own — so this pins that the engine still counts types.)
#[test]
fn real_yell_six_cards_five_colours_grants_heart01_only() {
    let mut game = TestGame::new(load_real_database());
    let other_b01 = game.id("PL!-PR-004-PR"); // b_heart01, different name than B01
    assert!(
        game.db
            .get_card(other_b01)
            .and_then(|c| c.blade_heart.clone())
            .is_some_and(|bh| bh.hearts.iter().any(|(k, _)| k.to_string().contains("01"))),
        "precondition: second seed really carries b_heart01"
    );
    let seeds = vec![
        game.id(B01),
        other_b01,
        game.id(B02),
        game.id(B04),
        game.id(B05),
        game.id(B06),
    ];
    assert_eq!(
        distinct_seed_colours(&game, &seeds),
        5,
        "fixture: 6 cards, 5 distinct blade colours"
    );
    let names: std::collections::HashSet<String> = seeds
        .iter()
        .map(|&id| game.db.get_card(id).unwrap().card_no.to_string())
        .collect();
    assert_eq!(names.len(), 6, "fixture: six distinct card prints/names");

    let ayumu = real_yell_walk(&mut game, seeds, true);
    settle_prompts(&mut game);

    assert_eq!(
        game.state.mods.get_heart_modifier(ayumu, HeartColor::Heart01),
        1,
        ">=3 distinct colours: +1 heart01 still granted"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        0,
        "only 5 distinct blade colours among 6 revealed cards: NO total-score constant"
    );
}

/// The printed type list includes {{icon_all}}: five colours plus one
/// ALL-blade card make SIX types, so the score constant must grant.
#[test]
fn real_yell_five_colours_plus_all_grants_both() {
    let mut game = TestGame::new(load_real_database());
    let ball = game.id("PL!-sd1-020-SD"); // b_all carrier (synthetic-file fixture)
    assert!(
        game.db
            .get_card(ball)
            .and_then(|c| c.blade_heart.clone())
            .is_some_and(|bh| bh.hearts.iter().any(|(k, _)| k.to_string().contains("all"))),
        "precondition: seed really carries a b_all blade heart"
    );
    // 6 reveals: colours {01,02,04,05,06} + ALL = 6 types.
    let seeds = vec![
        game.id(B01),
        game.id(B02),
        game.id(B04),
        game.id(B05),
        game.id(B06),
        ball,
    ];

    let ayumu = real_yell_walk(&mut game, seeds, true);
    settle_prompts(&mut game);

    assert_eq!(
        game.state.mods.get_heart_modifier(ayumu, HeartColor::Heart01),
        1,
        ">=3 types: +1 heart01"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        1,
        "5 colours + ALL = 6 types (ALL is in the printed type list): score constant granted"
    );
}

#[test]
fn real_yell_six_distinct_blade_colours_grants_heart01_and_score() {
    let mut game = TestGame::new(load_real_database());
    // 6 reveals (Ayumu 4 + Izumi 2): all six colours.
    let seeds = vec![
        game.id(B01),
        game.id(B02),
        game.id(B03),
        game.id(B04),
        game.id(B05),
        game.id(B06),
    ];
    assert_eq!(distinct_seed_colours(&game, &seeds), 6, "fixture: 6 distinct colours");

    let ayumu = real_yell_walk(&mut game, seeds, true);
    settle_prompts(&mut game);

    assert_eq!(
        game.state.mods.get_heart_modifier(ayumu, HeartColor::Heart01),
        1,
        ">=3 distinct colours: +1 heart01"
    );
    assert_eq!(
        game.state.mods.p1_constant_total_score_bonus,
        1,
        ">=6 distinct colours: gained constant ライブの合計スコアを+1する (player-level total bonus)"
    );
}
