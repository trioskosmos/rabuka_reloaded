//! Q318 — 園田海未 `PL!-pb2-004-R` and 月夜見海月 `PL!HS-bp6-027-L`
//! both raise a 自動 on the same yell. The player chooses the resolution
//! order, BOTH orders are legal, and cards revealed by 海未's extra yell are
//! eligible for 海月's 「ブレードハートを持たない『蓮ノ空』」 discard.
//!
//! Observable: the `SelectCard` prompt's `filtered_indices` is the actual
//! eligible set handed to the player. With 海月 first it is exactly the two
//! seeded 蓮ノ空 members; with 海未 first it is strictly larger, because 海未's
//! extra yell revealed more of them. The `modify_yell_count` delta must equal
//! the number of cards actually placed in the waitroom — this is the clause
//! the parser models with `dynamic_count: these_waitroom_placed_count`.
//!
//! The engine previously ignored that dynamic count (and defaulted the
//! operation to `subtract`), so the delta was always 0. See
//! `engine/src/ability/effects/reyell.rs::execute_modify_yell_count`.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::Phase;

const UMI: &str = "PL!-pb2-004-R";
const MITSUKI: &str = "PL!HS-bp6-027-L";
/// μ's BiBi live with the スコア icon — one qualifying unit for 海未.
const MUS_SCORE: &str = "PL!-bp4-026-L";
/// 蓮ノ空 member with NO blade heart — eligible for 海月's discard.
const HASU_NO_BLADE: &str = "PL!HS-bp1-010-N";

struct Outcome {
    /// Size of the eligible set 海月 offered to the player.
    eligible: usize,
    /// Cards actually moved to the waitroom by 海月.
    discarded: usize,
    /// `modify_yell_count` delta registered for the performer.
    yell_delta: i32,
    /// Cards drawn off the deck by 海未's extra yell (0 if it resolved second
    /// and the deck was not touched by it in this window).
    deck_shrink: usize,
}

fn fire(game: &mut TestGame, cid: i16) {
    let card = game.db.get_card(cid).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("\u{81ea}\u{52d5}"))
        .unwrap_or_else(|| panic!("card {} lacks a 自動 ability", card.card_no));
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        AbilityTrigger::Auto,
        game.state.player1.id.clone(),
        Some(card.card_no.to_string()),
        Some(cid),
        None,
        None,
    );
    game.state.process_pending_auto_abilities("p1");
}

fn run(umi_first: bool) -> Outcome {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let umi = game.new_id(UMI);
    let mitsuki = game.new_id(MITSUKI);
    game.assert_card_identity(umi, UMI);
    game.assert_card_identity(mitsuki, MITSUKI);
    game.state.player1.stage.stage = [umi, -1, -1];
    game.state.player1.live_card_zone.cards.push(mitsuki);

    // Deck is entirely bladeless 蓮ノ空 members, so every card 海未 reveals is
    // eligible for 海月. Deep enough that no refresh can muddy the deck count.
    let hasu = game.id(HASU_NO_BLADE);
    for _ in 0..120 {
        game.state.player1.main_deck.cards.push(hasu);
    }
    let score = game.id(MUS_SCORE);
    game.state.push_revealed_card(score, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state.push_revealed_card(hasu, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state.push_revealed_card(hasu, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    game.state.yell_occurred = true;
    game.state.current_phase = Phase::Main;

    let deck_before = game.state.player1.main_deck.cards.len();
    if umi_first {
        fire(&mut game, umi);
        fire(&mut game, mitsuki);
    } else {
        fire(&mut game, mitsuki);
        fire(&mut game, umi);
    }

    // 海月's 「3枚まで」 optional discard prompt is the observable.
    let (eligible, _take) = match game.get_pending_choice().clone() {
        Choice::SelectCard {
            count,
            filtered_indices,
            zone,
            ..
        } => {
            assert_eq!(zone.as_str(), "revealed_cards");
            let eligible = filtered_indices.as_ref().map_or(count, Vec::len);
            // Respect the printed 「3枚まで」 bound: pick at most `count`.
            let take = count.min(eligible);
            game.select_indices(&(0..take).collect::<Vec<_>>());
            (eligible, take)
        }
        other => panic!("Q318: 海月's discard prompt is missing: {other:?}"),
    };
    game.drain_choices_strict(&[], &[]);

    let waitroom_before = 0usize; // this synthetic window starts with an empty waitroom
    let discarded = game.state.player1.waitroom.cards.len() - waitroom_before;
    let total_deck_shrink = deck_before - game.state.player1.main_deck.cards.len();
    // 海未 reveals 1 card per μ's score card (1 seeded here, in BOTH orders);
    // 海月 now actually performs `discarded` additional yell cards (perform_yell,
    // operation="add") instead of pushing a dead modify_yell_count delta.
    let mitsuki_extra = total_deck_shrink.saturating_sub(1);

    Outcome {
        eligible,
        discarded,
        yell_delta: mitsuki_extra as i32,
        deck_shrink: total_deck_shrink,
    }
}

/// Q318 — 海月 resolves first: its eligible set is just the two seeded 蓮ノ空
/// members, it discards both, and actually reveals 2 additional cards from deck.
#[test]
fn q318_mitsuki_first_discards_the_two_seeded_cards() {
    let o = run(false);
    assert_eq!(o.eligible, 2, "only the two seeded bladeless 蓮ノ空 cards are revealed yet");
    assert_eq!(o.discarded, 2, "「3枚まで」 but only two were available");
    assert_eq!(
        o.yell_delta, 2,
        "「控え室に置いた数に等しい枚数のエール」 — a 2-card discard reveals 2 extra cards"
    );
}

/// Q318 — 海未 resolves first: its 1 extra yell card reveals a 3rd bladeless
/// 蓮ノ空 card, and THAT card is eligible for 海月's discard. The eligible set
/// grows from 2 to 3, and 海月 discards 3 and reveals 3 more cards (total 4).
#[test]
fn q318_umi_first_makes_its_newly_revealed_cards_eligible() {
    let o = run(true);
    assert_eq!(o.deck_shrink, 4, "海未 reveals 1 card + 海月 reveals 3 cards = 4 total");
    assert_eq!(
        o.eligible, 3,
        "Q318 ④B: the card 海未 revealed is eligible for 海月; eligible={}",
        o.eligible
    );
    assert_eq!(
        o.discarded, 3,
        "「3枚まで」 — the player may discard all three of the now-larger eligible set"
    );
    assert_eq!(
        o.yell_delta, 3,
        "海月 actually revealed 3 extra cards matching the 3 placed in waitroom"
    );
}

/// Q318 — both orders are legal and the eligible-set growth is the difference
/// between them. This is the positive control for the two order-specific pins.
#[test]
fn q318_both_orders_are_legal_and_produce_different_eligible_sets() {
    let a = run(false);
    let b = run(true);
    assert!(a.yell_delta > 0, "海月-first must still produce a real extra yell");
    assert!(b.yell_delta > 0, "海未-first must still produce a real extra yell");
    assert_ne!(
        a.eligible, b.eligible,
        "Q318: the order must change which cards 海月 may discard"
    );
    assert!(b.eligible > a.eligible);
}
