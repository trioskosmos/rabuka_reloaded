//! Event-driven `自動` (jidou) bus tests — see `docs/JIDOU_EVENT_BUS.md`.
//!
//! Gate 1 pins the typed `Event`/`EventKind`/`EventLog` shadow stream and
//! Gate 2 pins `FireLog` + `SubscriberIndex`.
//!
//! Pins:
//! 1. Parser-owned `subscriptions` classification for BP08 `自動` triggers.
//! 2. `PL!N-bp8-011-P` (ミア・テイラー, `DeckRefreshed`) stays silent
//!    when no deck refresh occurred — previously the legacy polling scanner
//!    evaluated `location_condition { location: deck }` as `deck.len() >= 1`
//!    and falsely fired Mia on non-refreshing turns.
//! 3. `PL!N-bp8-011-P` fires exactly once when a real `Player::refresh()`
//!    emits `EventKind::DeckRefreshed`.

use crate::helpers::*;
use rabuka_engine::card::SubscriptionKind;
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

    let first_auto_subscription = |card_no: &str| -> SubscriptionKind {
        let cid = game.id(card_no);
        let card = game.db.get_card(cid).expect("card must exist");
        for ar in &card.abilities {
            let owned;
            let ab = rabuka_engine::resolve_ability!(ar, owned);
            if ab.triggers.as_deref() == Some(rabuka_engine::triggers::AUTO) {
                return ab.subscriptions[0].kind;
            }
        }
        panic!("{card_no} must have an 自動 ability");
    };

    assert_eq!(first_auto_subscription(MIRACLE), SubscriptionKind::PlacedInSuccess);
    assert_eq!(first_auto_subscription(MIA), SubscriptionKind::DeckRefreshed);
    assert_eq!(first_auto_subscription(KOSUZU), SubscriptionKind::StateInvariant);
    assert_eq!(first_auto_subscription(KAHO), SubscriptionKind::CardMoved);
}

/// Every single `自動` ability in the real card database MUST carry a
/// non-empty parser-owned subscription list — zero unclassified fallbacks.
#[test]
fn every_jidou_ability_in_corpus_has_a_non_empty_subscription_list() {
    let db = load_real_database();
    let mut total_auto = 0usize;
    let mut unclassified = Vec::new();
    for (_cid, card) in db.iter_cards() {
        for (idx, ar) in card.abilities.iter().enumerate() {
            let owned;
            let ab = rabuka_engine::resolve_ability!(ar, owned);
            if ab.triggers.as_deref() == Some(rabuka_engine::triggers::AUTO) {
                total_auto += 1;
                if ab.subscriptions.is_empty() {
                    unclassified.push(format!("{} ab#{}: {}", card.card_no, idx, ab.full_text));
                }
            }
        }
    }
    assert!(total_auto > 0, "corpus must contain 自動 abilities");
    assert!(
        unclassified.is_empty(),
        "every 自動 ability must carry subscriptions; unclassified: {unclassified:#?}"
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

    // Perform a real refresh — sets `deck_refresh_pending_event` -> `EventKind::DeckRefreshed`.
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

/// Gate 1: every mutation emits a typed fact, and event ids are strictly
/// increasing in emission order. Shadow-compare the stream against the legacy
/// appearance/orientation/movement ledgers on the same game.
#[test]
fn gate1_typed_event_stream_shadows_legacy_tracking() {
    use rabuka_engine::game_state::{EventId, EventKind, EventKindTag, Role};

    let db = load_real_database();
    let mut game = TestGame::new(db);
    let card = game.new_id(KAHO);
    game.state.player1.stage.stage = [card, -1, -1];
    game.state.record_card_appearance(card, "hand");
    game.state.record_state_change(card, rabuka_engine::core::game_state::RecordedState::Wait,
        rabuka_engine::core::game_state::RecordedState::Active);
    game.state.push_movement_event(card, "stage", "waitroom", None, "p1", false);

    let events: Vec<_> = game.state.event_log.iter().cloned().collect();
    assert!(events.len() >= 3, "appearance, orientation and movement must emit");
    for (i, ev) in events.iter().enumerate() {
        assert_eq!(ev.id, EventId(i as u32), "event ids strictly increasing");
        assert_eq!(
            ev.kind.watch_mask().0.trailing_zeros() as usize,
            ev.kind.tag() as usize,
            "tag and WatchMask bit agree for every family"
        );
        assert_eq!(ev.kind.watch_mask().0.count_ones(), 1);
    }
    assert!(events.iter().any(|e| matches!(e.kind, EventKind::Appeared { card: c } if c == card)
        && e.subjects.first().is_some_and(|s| s.role == Role::Appeared)));
    assert!(events.iter().any(|e| matches!(e.kind, EventKind::Oriented { card: c, .. } if c == card)
        && e.subjects.first().is_some_and(|s| s.role == Role::Oriented)));
    assert!(events.iter().any(|e| matches!(e.kind, EventKind::CardMoved { card: c, .. } if c == card)));
    assert!(events.iter().any(|e| e.kind.tag() == EventKindTag::Appeared));
    // Shadow comparison against legacy ledgers: one appearance and one
    // orientation fact were recorded alongside the typed events.
    assert!(game.state.recently_appeared_cards.contains(&card));
    assert!(game.state.recently_state_changed.iter().any(|(c, ..)| *c == card));
}

/// Gate 2: `SubscriberIndex` covers every auto ability's mask and `FireLog`
/// dedupes by `(ability_key, event_id, copy)`.
#[test]
fn gate2_subscriber_index_and_fire_log() {
    use rabuka_engine::game_state::{EventId, FireLog, SubscriberIndex};

    let db = load_real_database();
    let index = SubscriberIndex::from_card_database(&db);
    assert!(index.count() > 0, "index must contain 自動 subscribers");
    assert!(index.any_matches(rabuka_engine::card::WatchMask::ZONE_CHANGE));
    assert!(index.any_matches(rabuka_engine::card::WatchMask::STATE_CHANGED));
    assert!(index.any_matches(rabuka_engine::card::WatchMask::AREA_MOVED));

    // PR-034 (葉月 恋) is a BatonTouch watcher that must be indexed.
    let pr034 = db
        .get_card_id("PL!SP-PR-034-PR")
        .expect("PR-034 in real database");
    let card = db.get_card(pr034).expect("card resolves");
    let ab = card.abilities[0].resolve();
    assert_eq!(ab.subscription_mask(), rabuka_engine::card::WatchMask::BATON_TOUCH);
    let key = ((pr034 as u32) << 16) | 0u32;
    assert!(
        index
            .for_tag(rabuka_engine::game_state::EventKindTag::BatonTouch)
            .iter()
            .any(|s| s.key == key),
        "PR-034's BatonTouch subscription must appear in SubscriberIndex"
    );

    let mut log = FireLog::default();
    let ev = EventId(7);
    assert!(log.claim(0x0001_0002, ev, 0));
    assert!(!log.claim(0x0001_0002, ev, 0), "same key+event+copy dedupes");
    assert!(log.claim(0x0001_0002, ev, 1), "different copy fires");
    assert!(log.claim(0x0001_0002, EventId(8), 0), "different event fires");
    log.clear_for(ev);
    assert_eq!(log.len(), 1);
    log.clear();
    assert!(log.is_empty());
}
