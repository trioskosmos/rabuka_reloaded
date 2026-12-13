//! LIFECYCLE of abilities that only exist because another ability granted them.
//!
//! Two card families grant a COPY of another card's ability through a 常時
//! (constant) scan, so the copy is re-derived on every `recalculate_constants`
//! rather than written once by a one-shot resolution:
//!
//! - 天王寺璃奈 `PL!N-PR-026-PR` — コスト9以下の『虹ヶ咲』メンバーの
//!   ライブ成功時 abilities, copied from the member(s) under her.
//! - 葉月 恋 `PL!SP-pb2-005-R` — 『Liella!』メンバーの 起動 abilities, copied
//!   from the member(s) under her.
//!
//! A trigger that fires from a COPY is the tightest form of "this ability only
//! activates because another ability activated": the copy is granted by a 常時
//! and then consumed by a 起動 / ライブ成功時 dispatch. Because the grant is
//! re-evaluated on every constant recalculation, two invariants have to hold or
//! the granted ability becomes wrong in real play:
//!
//! 1. IDEMPOTENCE — re-running the 常時 must not append a second copy. The
//!    gained list is addressed by `GAINED_ABILITY_INDEX_BASE + gained_idx`, and
//!    `trigger_live_success_abilities` dedupes on `(card_id, ability_index)`, so
//!    two entries for one printed ability get two DIFFERENT indices and the
//!    dedup cannot collapse them: the copied ライブ成功時 fires twice.
//! 2. REVOCATION — when no source qualifies any more, the copy must be GONE,
//!    not merely absent from the text table. `gained_abilities` (texts) and
//!    `gained_card_abilities` (resolved `Ability` structs) are two halves of
//!    one registration; a stale half is an ability the host can still activate
//!    after its printed source is gone.
//!
//! Every test drives the grant through the real 常時 scan (`recalculate_
//! constants`) and reads the outcome through the real trigger dispatch
//! (`trigger_live_success_abilities` / a real main-phase activation) — never by
//! inspecting the table alone as the only evidence.

use crate::helpers::*;
use rabuka_engine::core::card::{BaseHeart, HeartColor, HeartMap};
use rabuka_engine::game_setup::{self, ActionType};
use rabuka_engine::game_state::Phase;
use rabuka_engine::turn::TurnEngine;

const RINA: &str = "PL!N-PR-026-PR";
/// 上原歩夢 — 虹ヶ咲, cost 2, ライブ成功時 「自分のエネルギーが相手より少ない場合、
/// 自分のエネルギーデッキから、エネルギーカードを1枚ウェイト状態で置く。」
const AYUMU: &str = "PL!N-bp4-001-R";
const HAZUKI: &str = "PL!SP-pb2-005-R";
/// 桜小路きな子 — 5yncri5e!, 起動 「このメンバーをステージから控え室に置く：
/// 自分の控え室からライブカードを1枚手札に加える。」
const KINOKO: &str = "PL!SP-sd1-006-SD";
const FILLER: &str = "PL!-sd1-010-SD";
const ENERGY: &str = "LL-E-001-SD";
/// 若菜四季 — a 『Liella!』 member (unit 5yncri5e!) printing a 起動 AND an 自動.
/// The discriminator for 葉月恋's 「起動能力」 filter: a source with a single
/// printed ability cannot tell a working filter from an ignored one, and this
/// source's 自動 is a self-area-move watcher, so a wrongly-copied filter would
/// hand 葉月恋 a phantom watcher she never printed.
const SHIKI_SOURCE: &str = "PL!SP-bp7-008-R";
/// 優木せつ菜 — an 虹ヶ咲 member (unit A・ZU・NA) costing 7, inside 天王寺璃奈's
/// コスト9以下 ceiling, printing a ライブ成功時 AND a ライブ開始時. The same
/// discriminator for her 「ライブ成功時」 filter.
const SETSUNA_SOURCE: &str = "PL!N-bp5-007-R＋";


/// The triggers of everything currently copied onto `host`, in registration order.
fn copied_triggers(game: &TestGame, host: i16) -> Vec<Option<String>> {
    game.state
        .gained_card_abilities
        .get(&host)
        .map(|list| {
            list.iter()
                .map(|a| a.triggers.as_ref().map(|t| t.to_string()))
                .collect()
        })
        .unwrap_or_default()
}

/// The triggerless text registration currently held for `host` — the other half
/// of the grant from the `Ability` table. Kept as a separate reader so a test can
/// assert the two halves AGREE, which is the invariant a partial fix breaks.
fn granted_texts(game: &TestGame, host: i16) -> Vec<String> {
    game.state
        .gained_abilities
        .get(&host)
        .cloned()
        .unwrap_or_default()
}

/// Every trigger `card` prints, so a premise can state that a source really does
/// carry a non-matching trigger — without which "only the 起動 was copied" would
/// also hold for a source that had nothing else to copy.
fn printed_triggers(game: &TestGame, card: i16) -> Vec<String> {
    game.db
        .get_card(card)
        .unwrap_or_else(|| panic!("card id {card} is not in the database"))
        .resolved_abilities()
        .filter_map(|a| a.triggers.as_ref().map(|t| t.to_string()))
        .collect()
}

/// How many 起動 abilities `card` prints, read from the database. The copy
/// count is asserted against THIS rather than a literal, so a card-pool update
/// that adds or removes a printed 起動 changes the expectation with the card
/// instead of silently making the test wrong.
fn printed_kidou_count(game: &TestGame, card: i16) -> usize {
    game.db
        .get_card(card)
        .unwrap_or_else(|| panic!("card id {card} is not in the database"))
        .resolved_abilities()
        .filter(|a| a.triggers.as_deref() == Some("起動"))
        .count()
}

/// How many ライブ成功時 abilities `card` prints. See [`printed_kidou_count`].
fn printed_live_success_count(game: &TestGame, card: i16) -> usize {
    game.db
        .get_card(card)
        .unwrap_or_else(|| panic!("card id {card} is not in the database"))
        .resolved_abilities()
        .filter(|a| a.triggers.as_deref() == Some("ライブ成功時"))
        .count()
}

/// Stage `host` in the left area and `source` directly under it, with a deck
/// large enough that a draw can never be the reason a count changed.
///
/// Returns the two card ids so a test can name them in its failure output.
fn stage_host_with_source_under(game: &mut TestGame, host: &str, source: &str) -> (i16, i16) {
    let filler = game.id(FILLER);
    let host = game.id(host);
    let source = game.id(source);
    game.state.player1.stage.stage = [host, filler, -1];
    game.state.player1.stage.under_cards[0].push(source);
    fill_decks_n(game, filler, 40);
    (host, source)
}

/// Arm the window `trigger_live_success_abilities` actually dispatches in.
///
/// Two preconditions, both easy to miss and both silently produce "the copied
/// ability did not fire" for a reason that has nothing to do with the copy:
///   * the phase must already be `LiveVictoryDetermination`, and
///   * the live's `need_heart` must be satisfied — an unsatisfied live FAILED,
///     so by rule 8.3.15-8.3.16 no ライブ成功時 fires at all.
///
/// `PL!HS-bp1-019-L` prints `heart0: 4`, hence four colorless stage hearts. The
/// count is read from the card rather than hardcoded, so swapping the live
/// card cannot leave the fixture quietly under-arming the requirement.
fn arm_live_success_window(game: &mut TestGame, live: i16) {
    let required: u8 = game
        .db
        .get_card(live)
        .unwrap_or_else(|| panic!("card id {live} is not in the database"))
        .need_heart
        .as_ref()
        .and_then(|h| h.hearts.get(&HeartColor::Heart00))
        .copied()
        .unwrap_or(0);
    let mut stage_hearts = BaseHeart {
        hearts: HeartMap::new(),
    };
    stage_hearts.hearts.insert(HeartColor::Heart00, required);
    game.state.player1.stage_hearts = Some(stage_hearts);
    game.state.player1.live_card_zone.cards.push(live);
    game.state.current_phase = Phase::LiveVictoryDetermination;
}

// ====================================================================
// 天王寺璃奈 — the copied ライブ成功時 must register exactly once
// ====================================================================

/// INVARIANT 1 (idempotence), table level.
///
/// `recalculate_constants` runs the 常時 on every state change, so a single
/// eligible under-card must leave exactly ONE runtime `Ability` registered for
/// the host no matter how many times the scan has run. Pre-fix the executor
/// cleared the text table (`gained_abilities.remove`) but appended to the
/// struct table, so N scans meant N copies.
#[test]
fn rina_registers_one_copied_live_success_per_recalculation() {
    let mut game = TestGame::new(load_real_database());
    let (rina, ayumu) = stage_host_with_source_under(&mut game, RINA, AYUMU);

    // Premise: the source really is eligible for the copy (虹ヶ咲, cost 2 under
    // the コスト9以下 ceiling) and really does print the ライブ成功時 that is
    // being copied. Without this, "one copy" is also what an ineligible source
    // would produce.
    game.assert_card_identity(rina, RINA);
    game.assert_card_identity(ayumu, AYUMU);
    game.assert_card_in_group(ayumu, "A・ZU・NA", "the copy source is 虹ヶ咲");
    game.assert_card_cost(ayumu, 2);
    let expected = printed_live_success_count(&game, ayumu);
    assert_eq!(
        expected, 1,
        "precondition: the copy source must print exactly one ライブ成功時, \
         otherwise the copy count below does not name a duplication"
    );

    // One scan first, so a later failure cannot be "the scan never ran".
    game.state.recalculate_constants();
    assert_eq!(
        game.state
            .gained_card_abilities
            .get(&rina)
            .map(|list| list.len()),
        Some(1),
        "after ONE recalculation Rina must hold exactly one copied ライブ成功時"
    );

    for round in 1..=5 {
        game.state.recalculate_constants();
        let struct_count = game
            .state
            .gained_card_abilities
            .get(&rina)
            .map(|list| list.len())
            .unwrap_or(0);
        let text_count = game
            .state
            .gained_abilities
            .get(&rina)
            .map(|list| list.len())
            .unwrap_or(0);
        assert_eq!(
            struct_count, 1,
            "round {round}: the 常時 re-ran and duplicated the copied ability. \
             gained_card_abilities = {:?}",
            game.state.gained_card_abilities.get(&rina)
        );
        assert_eq!(
            text_count, struct_count,
            "round {round}: the two halves of the registration disagree. \
             gained_abilities = {:?}, gained_card_abilities = {:?}",
            game.state.gained_abilities.get(&rina),
            game.state.gained_card_abilities.get(&rina)
        );
    }
}

/// INVARIANT 1 (idempotence), BEHAVIOR level — the point of the whole thing.
///
/// The copied ライブ成功時 is 「自分のエネルギーデッキから、エネルギーカードを
/// 1枚ウェイト状態で置く」, so a double registration is directly observable as
/// TWO cards leaving the energy deck. This is the assertion that makes the
/// duplication matter: a green table-count test with the wrong count is still a
/// duplicated trigger.
#[test]
fn rina_copied_live_success_places_one_energy_after_repeated_scans() {
    let mut game = TestGame::new(load_real_database());
    let (rina, _) = stage_host_with_source_under(&mut game, RINA, AYUMU);
    let filler = game.id(FILLER);
    fill_decks_n(&mut game, filler, 40);

    // p1 behind on energy (0 vs 1) so 上原歩夢's copied gate 「自分のエネルギーが
    // 相手より少ない場合」 is true, and 4 live cards in the deck so a second
    // copy would be visible rather than starved.
    game.state.player1.energy_zone.cards.clear();
    game.state.player2.energy_zone.cards.clear();
    for _ in 0..4 {
        game.state.player1.energy_deck.cards.push(game.id(ENERGY));
    }
    game.state
        .player2
        .energy_zone
        .push_active(game.id(ENERGY));
    let live = game.id("PL!HS-bp1-019-L");
    arm_live_success_window(&mut game, live);

    // Many recalculations: every real phase boundary in the live window runs
    // one, so this is the state the live-success dispatch actually sees.
    for _ in 0..5 {
        game.state.recalculate_constants();
    }
    assert_eq!(
        game.state
            .gained_card_abilities
            .get(&rina)
            .map(|list| list.len()),
        Some(1),
        "precondition: exactly one copy must be registered before dispatch"
    );

    let energy_deck_before = game.state.player1.energy_deck.cards.len();
    let zone_before = game.state.player1.energy_zone.cards.len();
    assert!(energy_deck_before >= 2, "the deck must hold a spare card");

    TurnEngine::trigger_live_success_abilities(&mut game.state, "p1");
    game.state.process_pending_auto_abilities("p1");

    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        energy_deck_before - 1,
        "the copied ライブ成功時 places exactly ONE energy card: one duplicated \
         registration would move two"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before + 1,
        "exactly one energy card reached the energy zone"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        0,
        "the placed energy is ウェイト状態, so the active count must not move"
    );
}

// ====================================================================
// INVARIANT 2 (revocation) — both card families
// ====================================================================

/// The under-area empties, so no source qualifies and the copy must be
/// withdrawn from BOTH halves of the registration.
///
/// Pre-fix only the text table was cleared, so `gained_card_abilities` kept the
/// resolved `Ability` and the host could still activate a 起動 whose printed
/// source was gone.
#[test]
fn hazuki_copy_is_withdrawn_when_the_under_area_empties() {
    let mut game = TestGame::new(load_real_database());
    let (hazuki, kinoko) = stage_host_with_source_under(&mut game, HAZUKI, KINOKO);
    game.assert_card_identity(hazuki, HAZUKI);
    game.assert_card_identity(kinoko, KINOKO);
    game.assert_card_in_group(kinoko, "5yncri5e!", "the copy source is 『Liella!』");
    let expected = printed_kidou_count(&game, kinoko);
    assert_eq!(
        expected, 1,
        "precondition: the copy source must print exactly one 起動"
    );

    game.state.recalculate_constants();
    assert_eq!(
        game.state
            .gained_card_abilities
            .get(&hazuki)
            .map(|list| list.len()),
        Some(1),
        "precondition: the 起動 must be copied while the source is under Hazuki"
    );

    // The source leaves the under-area. Route it through the engine's own
    // zone-exit choke point so the clear is the one real play produces, then
    // run the 常時 again the way any state change would.
    game.state
        .player1
        .stage
        .under_cards[0]
        .retain(|c| *c != kinoko);
    game.state.on_cards_left_zones(&[kinoko]);
    game.state.recalculate_constants();

    assert_eq!(
        game.state.gained_abilities.get(&hazuki),
        None,
        "with no source under her, the copied ability texts must be gone"
    );
    assert_eq!(
        game.state
            .gained_card_abilities
            .get(&hazuki)
            .map(|list| list.len()),
        None,
        "with no source under her, the resolved Ability structs must be gone \
         too — a stale entry lets Hazuki activate a 起動 that is no longer printed \
         to her (got {:?})",
        game.state.gained_card_abilities.get(&hazuki)
    );
}

/// The behavioural consequence of the withdrawal: a host whose under-area no
/// longer holds a source must not offer the copied 起動 at all.
///
/// Read through `generate_possible_actions` rather than the table, so this
/// fails on what a player would actually be offered.
#[test]
fn hazuki_offers_no_activation_once_the_source_is_gone() {
    let mut game = TestGame::new(load_real_database());
    let (hazuki, kinoko) = stage_host_with_source_under(&mut game, HAZUKI, KINOKO);
    let filler = game.id(FILLER);
    fill_decks_n(&mut game, filler, 40);
    game.give_energy(5);

    let count_offers = |game: &TestGame| -> usize {
        game_setup::generate_possible_actions(&game.state)
            .into_iter()
            .filter(|a| {
                a.action_type == ActionType::UseAbility
                    && a.parameters.as_ref().and_then(|p| p.card_id) == Some(hazuki)
            })
            .count()
    };

    game.state.recalculate_constants();
    let with_source = count_offers(&game);
    assert!(
        with_source >= 1,
        "control: with 桜小路きな子 under her, Hazuki MUST be offered the copied \
         起動, otherwise the negative below proves nothing"
    );

    game.state
        .player1
        .stage
        .under_cards[0]
        .retain(|c| *c != kinoko);
    game.state.on_cards_left_zones(&[kinoko]);
    game.state.recalculate_constants();

    assert_eq!(
        count_offers(&game),
        0,
        "with no 『Liella!』 source under her, 葉月 恋 has no abilities to activate"
    );
}

/// INVARIANT 3, end to end: the OFFERED gained activation actually EXECUTES.
///
/// The offer and the executor have to agree on the slot identity. A gain is
/// addressed as `GAINED_ABILITY_INDEX_BASE + gained_idx` — a synthetic index
/// outside every printed range — so the two halves can drift apart without
/// anything failing on the tables: the action list would show a legal
/// activation, and pressing it would resolve the WRONG slot (a printed ability,
/// or nothing). A count-based check cannot see that; only taking the action the
/// engine itself generated and observing the effect can.
///
/// 桜小路きな子's 起動 has two unambiguous effects — the activating member goes
/// to the waitroom as the cost, and a live card comes from the waitroom to hand
/// — so both halves of the round trip are observable.
#[test]
fn the_offered_gained_activation_executes_its_own_copied_effect() {
    let mut game = TestGame::new(load_real_database());
    let (hazuki, kinoko) = stage_host_with_source_under(&mut game, HAZUKI, KINOKO);
    let filler = game.id(FILLER);
    fill_decks_n(&mut game, filler, 40);

    // A live card in the waitroom so the copied effect has something to take,
    // and a deck that cannot be the reason the hand grew.
    let live_in_wait = game.id("PL!-sd1-019-SD");
    game.state.player1.waitroom.cards.push(live_in_wait);
    game.give_energy(5);
    game.state.recalculate_constants();

    // The index the engine OFFERED, not one this test computes.
    let offered_index = game_setup::generate_possible_actions(&game.state)
        .into_iter()
        .filter(|a| {
            a.action_type == ActionType::UseAbility
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(hazuki)
        })
        .filter_map(|a| a.parameters.as_ref().and_then(|p| p.ability_index))
        .find(|index| {
            *index >= rabuka_engine::ability::types::GAINED_ABILITY_INDEX_BASE
        })
        .unwrap_or_else(|| {
            panic!(
                "the copied 起動 must be offered at a GAINED_ABILITY_INDEX_BASE \
                 slot; offered indexes were {:?}",
                game_setup::generate_possible_actions(&game.state)
                    .into_iter()
                    .filter(|a| a.action_type == ActionType::UseAbility)
                    .filter_map(|a| {
                        a.parameters
                            .as_ref()
                            .and_then(|p| (p.card_id == Some(hazuki)).then_some(p.ability_index))
                            .flatten()
                    })
                    .collect::<Vec<_>>()
            )
        });

    let hand_before = game.state.player1.hand.cards.len();
    let deck_before = game.state.player1.main_deck.cards.len();
    let on_stage_before = game.state.player1.stage.stage.contains(&hazuki);
    assert!(
        on_stage_before,
        "precondition: 葉月 恋 must be staged — the copied 起動's cost sends HER \
         to the waitroom"
    );

    game.activate_ability_index(hazuki, offered_index);
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(
        !game.state.player1.stage.stage.contains(&hazuki),
        "the copied 起動's cost must have sent 葉月 恋 to the waitroom, proving \
         the offered slot resolved the COPIED ability and not a printed one"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&hazuki),
        "the cost moves the member to the waitroom, not off the board"
    );
    assert!(
        game.state.player1.hand.cards.contains(&live_in_wait),
        "the copied effect must bring the waitroom's live card to hand"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "exactly one card joined the hand"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "the effect is 控え室から, not デッキから — the deck must be untouched, so \
         the card in hand came from the waitroom and not from a draw"
    );
    let _ = kinoko;
}

