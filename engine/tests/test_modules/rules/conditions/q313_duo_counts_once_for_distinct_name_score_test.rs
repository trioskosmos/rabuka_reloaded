//! Q313 — a DUO card counts ONCE for 「名前の異なる『μ's』のメンバー1人につき」.
//!
//! Ruling (2026.11.11): with only `PL!-pb2-000-R` 星空 凛&小泉花陽 present among the
//! stage members and the yell-revealed members, 僕たちはひとつの光 `PL!-pb2-039-L`
//! scores +1, for a printed total of 10. A DUO is treated as EITHER of its two
//! names, never both at once.
//!
//! The count path (`count_distinct_member_name_units`) already yields 1 for a lone
//! DUO. The recipient path did not: the effect's `card_type: member_card` shaped
//! the score RECIPIENT pool, which excluded the LIVE that prints 「このカードの
//! スコアを＋１する」. This file pins both the DUO count and that the score lands
//! on the live.

use crate::helpers::*;
use rabuka_engine::card::{BaseHeart, HeartColor, HeartMap};
use rabuka_engine::core::types::Phase;
use rabuka_engine::turn::TurnEngine;

const HIKARI: &str = "PL!-pb2-039-L";
/// 星空 凛&小泉花陽 — one card, two printable names.
const DUO: &str = "PL!-pb2-000-R";
/// Two differently-named μ's singles, for the unit-count control.
const ERI: &str = "PL!-pb2-002-PP";
const HANAYO: &str = "PL!-bp6-017-N";
/// Not μ's.
const AZALEA: &str = "PL!S-bp5-012-N";

fn fill_decks(game: &mut TestGame) {
    let f = game.id("PL!-sd1-010-SD");
    for _ in 0..12 {
        game.state.player1.main_deck.cards.push(f);
        game.state.player2.main_deck.cards.push(f);
    }
}

/// Stage `stage`, reveal `revealed`, open the ライブ成功時 window, fire 039 and
/// return `(score modifier, printed total)` **on 039 itself**. The total is the
/// card's printed base score plus the modifier — Q313's answer is 「10」, so
/// pinning only the +1 would let a wrong base score go unnoticed.
fn hikari_score(stage: &[&str], revealed: &[&str]) -> (i16, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    fill_decks(&mut game);

    let hikari = game.id(HIKARI);
    game.assert_card_identity(hikari, HIKARI);
    for (i, c) in stage.iter().enumerate() {
        game.state.player1.stage.stage[i] = game.id(c);
    }
    for c in revealed {
        game.state.revealed_cards.push(game.id(c));
    }
    game.state.player1.live_card_zone.cards.push(hikari);

    // Derive the wildcard amount from the card so a data change cannot silently
    // close the ライブ成功時 window and make every score below read 0 for free.
    let need_total: u8 = game
        .db
        .get_card(hikari)
        .and_then(|c| c.need_heart.as_ref())
        .map(|nh| nh.hearts.values().copied().fold(0u8, |a, b| a.saturating_add(b)))
        .unwrap_or(0);
    assert!(need_total > 0, "precondition: 039 must print a need_heart");
    let mut h = BaseHeart { hearts: HeartMap::new() };
    h.hearts.insert(HeartColor::Heart00, need_total);
    game.state.player1.stage_hearts = Some(h);
    game.state.current_phase = Phase::LiveVictoryDetermination;
    assert!(
        game.state.should_trigger_live_success(&game.state.player1),
        "the ライブ成功時 window must be open or this test measures nothing"
    );

    TurnEngine::trigger_live_success_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");
    let _ = game.drain_auto_ability_choices();
    let modifier = game.state.mods.get_score_modifier(hikari);
    let base = game
        .db
        .get_card(hikari)
        .and_then(|c| c.score)
        .unwrap_or(0) as i16;
    (modifier, base + modifier)
}

/// Q313's printed answer is the TOTAL 10 (base 9 + the +1 modifier). Pin the
/// total, not just the modifier — a wrong base score would otherwise pass.
#[test]
fn q313_printed_total_is_ten() {
    let (modifier, total) = hikari_score(&[DUO], &[]);
    assert_eq!(modifier, 1, "the DUO adds exactly +1");
    assert_eq!(total, 10, "Q313: 僕たちはひとつの光's printed total is 10");
}

#[test]
fn q313_a_lone_duo_is_one_distinct_name_and_scores_one() {
    let db = load_real_database();
    let game = TestGame::new(db);
    game.assert_card_identity(game.id(DUO), DUO);
    assert_eq!(
        game.db.get_card(game.id(DUO)).map(|c| c.name_key.to_string()).as_deref(),
        Some("星空凛&小泉花陽"),
        "the fixture must really be the two-name DUO print"
    );

    assert_eq!(
        hikari_score(&[DUO], &[]).0,
        1,
        "Q313: 凛+花陽 on ONE card is a single 名前の異なる member → +1, not +2"
    );
}

#[test]
fn q313_a_duo_in_the_yell_reveal_counts_once_too() {
    assert_eq!(
        hikari_score(&[], &[DUO]).0,
        1,
        "the pool is stage members UNION yell-revealed members; a revealed DUO \
         is still one distinct name"
    );
}

#[test]
fn q313_two_differently_named_singles_score_two() {
    assert_eq!(
        hikari_score(&[ERI, HANAYO], &[]).0,
        2,
        "control: two real, differently-named μ's members score +2"
    );
}

#[test]
fn q313_a_duo_adds_no_second_unit_for_a_name_already_present() {
    assert_eq!(
        hikari_score(&[ERI, DUO], &[]).0,
        2,
        "a DUO contributes at most one new name; with three printable names but \
         only two cards the printed count is 2"
    );
}

#[test]
fn q313_non_mus_members_never_count() {
    assert_eq!(
        hikari_score(&[AZALEA, DUO], &[]).0,
        1,
        "the DUO still counts, the non-μ's member does not"
    );
}
