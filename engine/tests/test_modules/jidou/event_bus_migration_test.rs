//! Event-driven `自動` (jidou) bus tests — see `docs/JIDOU_EVENT_BUS.md`.
//!
//! Pins:
//! 1. `WatchEvent` classification for BP08 `自動` triggers.
//! 2. `PL!N-bp8-011-P` (ミア・テイラー, `WatchEvent::DeckRefreshed`) stays silent
//!    when no deck refresh occurred — previously the legacy polling scanner
//!    evaluated `location_condition { location: deck }` as `deck.len() >= 1`
//!    and falsely fired Mia on non-refreshing turns.
//! 3. `PL!N-bp8-011-P` fires exactly once when a real `Player::refresh()`
//!    emits `GameEvent::DeckRefreshed`.

use crate::helpers::*;
use rabuka_engine::card::WatchEvent;
use rabuka_engine::zones::MemberArea;

const MIA: &str = "PL!N-bp8-011-P";
const MIRACLE: &str = "PL!-bp8-021-L";
const KOSUZU: &str = "PL!HS-bp8-005-P";
const KAHO: &str = "PL!HS-bp8-001-P";
const FILLER: &str = "PL!-sd1-010-SD";

#[test]
fn bp08_jidou_watch_event_classification() {
    let db = load_real_database();
    let game = TestGame::new(db);

    let first_auto_watch = |card_no: &str| -> WatchEvent {
        let cid = game.id(card_no);
        let card = game.db.get_card(cid).expect("card must exist");
        for ar in &card.abilities {
            let owned;
            let ab = rabuka_engine::resolve_ability!(ar, owned);
            if ab.triggers.as_deref() == Some(rabuka_engine::triggers::AUTO) {
                return ab.watch_event();
            }
        }
        panic!("{card_no} must have an 自動 ability");
    };

    assert_eq!(first_auto_watch(MIRACLE), WatchEvent::PlacedInSuccessZone);
    assert_eq!(first_auto_watch(MIA), WatchEvent::DeckRefreshed);
    assert_eq!(first_auto_watch(KOSUZU), WatchEvent::StateInvariant);
    assert!(matches!(
        first_auto_watch(KAHO),
        WatchEvent::ZoneChange { .. }
    ));
}

/// Every single `自動` ability in the real card database MUST classify into a
/// non-empty `WatchMask` — zero unclassified/legacy fallbacks allowed.
#[test]
fn every_jidou_ability_in_corpus_has_a_non_empty_watch_mask() {
    let db = load_real_database();
    let mut total_auto = 0usize;
    let mut unclassified = Vec::new();
    for (_cid, card) in db.iter_cards() {
        for (idx, ar) in card.abilities.iter().enumerate() {
            let owned;
            let ab = rabuka_engine::resolve_ability!(ar, owned);
            if ab.triggers.as_deref() == Some(rabuka_engine::triggers::AUTO) {
                total_auto += 1;
                if ab.watch_mask().is_empty() {
                    unclassified.push(format!("{} ab#{}: {}", card.card_no, idx, ab.full_text));
                }
            }
        }
    }
    assert!(total_auto > 0, "corpus must contain 自動 abilities");
    assert!(
        unclassified.is_empty(),
        "every 自動 ability must classify into WatchMask; unclassified: {unclassified:#?}"
    );
}

#[test]
fn mia_bp8_011_does_not_fire_without_a_deck_refresh() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.new_id(MIA);
    let filler = game.id(FILLER);
    game.assert_card_identity(mia, MIA);
    game.add_to_stage(MemberArea::Center, mia);

    game.state.player1.main_deck.cards.clear();
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(game.new_id(FILLER));

    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_abilities_for_player(&pid);
    game.state.process_pending_auto_abilities(&pid);
    game.drain_choices_strict(&[], &[]);

    assert!(
        !game.state.player1.deck_refreshed_this_turn,
        "premise: no deck refresh occurred"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "Mia's DeckRefreshed 自動 must NOT draw when no deck refresh occurred"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        10,
        "Mia's DeckRefreshed 自動 must leave the deck untouched when no refresh occurred"
    );
}

#[test]
fn mia_bp8_011_fires_once_on_real_deck_refresh_event() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.new_id(MIA);
    game.assert_card_identity(mia, MIA);
    game.add_to_stage(MemberArea::Center, mia);

    game.state.player1.main_deck.cards.clear();
    game.state.player1.waitroom.cards.clear();
    for _ in 0..6 {
        let id = game.new_id(FILLER);
        game.state.player1.waitroom.cards.push(id);
    }
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(game.new_id(FILLER));

    // Perform a real refresh — sets `deck_refresh_pending_event` -> `GameEvent::DeckRefreshed`.
    game.state.player1.refresh(&game.db);
    assert!(game.state.player1.deck_refreshed_this_turn);

    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_abilities_for_player(&pid);
    game.state.process_pending_auto_abilities(&pid);

    // Mia's 自動 draws 2 (hand 1 -> 3) and prompts to discard 1.
    game.assert_pending_choice_type("SelectCard", "Mia refresh discard-1 prompt");
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        2,
        "Mia draws 2 and discards 1 on DeckRefreshed (net +1)"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        4,
        "6 refreshed cards minus 2 drawn = 4 remaining in deck"
    );
}

/// Simultaneous `DeckRefreshed` (`PL!N-bp8-011-P` ミア・テイラー) + `discard → deck`
/// (`PL!HS-bp8-001-P` 日野下花帆, Q339) on the SAME real deck refresh: both
/// `自動` abilities must fire cleanly without interfering with each other.
#[test]
fn simultaneous_deck_refresh_and_discard_to_deck_both_fire() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let mia = game.new_id(MIA);
    let kaho = game.new_id(KAHO);
    game.assert_card_identity(mia, MIA);
    game.assert_card_identity(kaho, KAHO);
    game.state.player1.stage.stage = [kaho, mia, -1];

    // Empty deck + 6 cards in waitroom; one real draw triggers Rule 10.2.2.1
    // refresh (shuffling waitroom -> main_deck AND emitting both
    // `GameEvent::DeckRefreshed` and `waitroom -> main_deck` movements).
    game.state.player1.main_deck.cards.clear();
    game.state.player1.waitroom.cards.clear();
    let mut refreshed_ids = Vec::new();
    for _ in 0..6 {
        let id = game.new_id(FILLER);
        refreshed_ids.push(id);
        game.state.player1.waitroom.cards.push(id);
    }
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(game.new_id(FILLER));

    let pid = game.state.player1.id.clone();
    game.state.player1.refresh(&game.db);
    for &cid in &refreshed_ids {
        game.state
            .push_movement_event(cid, "waitroom", "main_deck", None, &pid, false);
    }
    game.state
        .set_recently_moved_batch(refreshed_ids.into(), Some("waitroom"));
    game.state.trigger_auto_abilities_for_player(&pid);
    game.state.process_pending_auto_abilities(&pid);

    // Both Mia (draws 2, prompts discard 1) and Kaho (+3 blades until live end)
    // must fire. Drain Mia's discard prompt (and any SelectAutoAbility ordering prompt).
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "runaway choice loop");
        match choice {
            rabuka_engine::ability::types::Choice::SelectAutoAbility { .. } => {
                game.select_option(0);
            }
            rabuka_engine::ability::types::Choice::SelectCard { .. } => {
                game.select_indices(&[0]);
            }
            other => panic!("unexpected prompt in simultaneous refresh test: {other:?}"),
        }
    }

    assert_eq!(
        game.state.player1.hand.cards.len(),
        2,
        "Mia's DeckRefreshed 自動 must have drawn 2 and discarded 1 (1 + 2 - 1 = 2)"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(kaho),
        3,
        "Kaho's discard->deck 自動 (Q339) must have granted +3 blades"
    );
}
