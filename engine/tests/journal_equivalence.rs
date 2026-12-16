//! D134: `EnergyZoneUndo` equivalence harness — the proof obligations for
//! undo-journal search state, scoped to one zone type.
//!
//! The journal's contract (bot/solver/journal.rs): checkpoint → mutate
//! arbitrarily → rollback_to(mark) restores the zone *exactly* (cards
//! and active count), repeatedly for sibling branches; undo() unwinds
//! one checkpoint; out-of-range marks fail without changing anything.
//! These tests drive randomized nested checkpoint/mutate/rollback
//! walks plus a GameState-level apply/rollback, asserting zone equality
//! against test-side mirror snapshots after every rollback. Any future
//! zone added to the journal must pass the same harness shape before
//! it can be trusted inside search.

// X11: extracted from the run_all crate (was
// unit_tests/journal_equivalence_tests.rs) into its own test root;
// the shared harness code rides along via #[path] (helpers has no
// run_all-specific references — it resolves at crate::helpers here
// exactly as it did under run_all).
#[allow(dead_code, unused_imports)] // helpers shared with run_all; this root uses a subset
#[path = "helpers/mod.rs"]
mod helpers;

use rabuka_engine::ability::queue::{AbilityQueue, AbilityQueueEntry, QueueState};
use rabuka_engine::ability::types::Choice;
use rabuka_engine::bot::solver::journal::{
    AbilityQueueUndo, ActivatingStateUndo, EnergyDeckUndo, EnergyZoneUndo, ExclusionZoneUndo,
    GameModifiersUndo, GameStateMiscUndo, HandUndo, LiveCardZoneUndo, LoopProtocolUndo,
    MainDeckUndo, MovementLogUndo, PlayerMiscUndo, ResolutionZoneUndo, RngUndo, StageUndo,
    SuccessLiveCardZoneUndo, WaitroomUndo,
};
use crate::helpers::{load_real_database, Side, TestGame};
use rabuka_engine::game_setup::{execute_action, generate_possible_actions};
use rabuka_engine::game_setup::ActionType;
use rabuka_engine::game_state::PermanentLoopProtocol;
use rabuka_engine::card::Ability;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::core::types::{MovementEvent, MovedCard, PositionChangeEvent, ZoneId};
use rabuka_engine::card::{CardDatabase, HeartColor};
use rabuka_engine::core::game_modifiers::{GameModifiers, ModifierEntry};
use rabuka_engine::game_state::GameState;
use rabuka_engine::player::Player;
use rabuka_engine::zones::{
    EnergyDeck, EnergyZone, ExclusionZone, Hand, LiveCardZone, MainDeck, ResolutionZone, Stage,
    SuccessLiveCardZone, Waitroom,
};
use rabuka_engine::zones::MemberArea;

fn assert_zone_eq(actual: &EnergyZone, expected: &EnergyZone, ctx: &str) {
    assert_eq!(
        actual.active_energy_count, expected.active_energy_count,
        "{ctx}: active count"
    );
    assert_eq!(actual.cards, expected.cards, "{ctx}: cards");
}

/// Deterministic LCG (no rand dependency, no flakiness).
struct Lcg(u64);

impl Lcg {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n as u64) as usize
    }
}

/// One random EnergyZone mutation, covering every mutator the zone
/// exposes (push waited/active, pay, positional set-indices both ways,
/// remove, activate-all, count nudges). Ids are distinct so positional
/// identity is observable.
fn apply_random_op(zone: &mut EnergyZone, rng: &mut Lcg, next_id: &mut i16) {
    match rng.below(8) {
        0 => {
            *next_id += 1;
            zone.add_card_wait(*next_id);
        }
        1 => {
            *next_id += 1;
            zone.push_active(*next_id);
        }
        2 => {
            let _ = zone.pay_energy((rng.below(3) + 1) as u8);
        }
        3 => {
            if !zone.cards.is_empty() {
                let at = rng.below(zone.cards.len());
                zone.remove_at(at);
            }
        }
        4 => {
            let idx: Vec<usize> = (0..zone.cards.len())
                .filter(|_| rng.below(3) == 0)
                .collect();
            zone.set_indices_active(&idx);
        }
        5 => {
            let idx: Vec<usize> = (0..zone.cards.len())
                .filter(|_| rng.below(3) == 0)
                .collect();
            zone.set_indices_waited(&idx);
        }
        6 => zone.activate_all(),
        _ => {
            if rng.below(2) == 0 {
                zone.add_active(1);
            } else {
                zone.sub_active(1);
            }
        }
    }
}

fn seeded_zone() -> (EnergyZone, i16) {
    let mut zone = EnergyZone::new();
    let mut next_id = 100;
    for _ in 0..5 {
        zone.push_active(next_id);
        next_id += 1;
    }
    for _ in 0..3 {
        zone.add_card_wait(next_id);
        next_id += 1;
    }
    (zone, next_id)
}

#[test]
fn energy_zone_journal_random_walk_restores_every_mark() {
    let (mut zone, mut next_id) = seeded_zone();
    let mut journal = EnergyZoneUndo::new();
    // Mirror of the journal stack: (mark, expected snapshot).
    let mut marks: Vec<(usize, EnergyZone)> = Vec::new();
    let mut rng = Lcg(0x853c_49e6_748f_ea9b);

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_op(&mut zone, &mut rng, &mut next_id),
            6 => {
                let mark = journal.checkpoint(&zone);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, zone.clone()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut zone, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_zone_eq(&zone, &expected, &format!("step {step} rollback_to({mark})"));
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut zone), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_zone_eq(&zone, &expected, &format!("step {step} undo"));
                }
            }
            _ => {
                let before = zone.clone();
                assert!(
                    !journal.rollback_to(&mut zone, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_zone_eq(&zone, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut zone, *mark));
        assert_zone_eq(&zone, expected, "final rollback to first mark");
    }
}

#[test]
fn energy_zone_journal_sibling_branches_restore_same_mark() {
    let (mut zone, mut next_id) = seeded_zone();
    let mut journal = EnergyZoneUndo::new();
    let parent_snapshot = zone.clone();
    let parent = journal.checkpoint(&zone);

    for _branch in 0..3 {
        // Diverge differently per sibling, then roll back to the SAME mark.
        let _ = zone.pay_energy(2);
        apply_random_op(&mut zone, &mut Lcg(0xB529_7A4D_2B9C_1D00 + _branch as u64), &mut next_id);
        apply_random_op(&mut zone, &mut Lcg(0x2545_F491_4F6C_DD1D + _branch as u64), &mut next_id);
        assert!(
            journal.rollback_to(&mut zone, parent),
            "sibling rollback to retained parent mark"
        );
        assert_zone_eq(&zone, &parent_snapshot, "sibling rollback");
        assert_eq!(journal.depth(), parent + 1, "mark retained for siblings");
    }

    // undo() unwinds the parent checkpoint itself, then reports empty.
    assert!(journal.undo(&mut zone));
    assert_zone_eq(&zone, &parent_snapshot, "undo of parent");
    assert_eq!(journal.depth(), 0);
    assert!(!journal.undo(&mut zone));
}

#[test]
fn energy_zone_journal_inside_game_state_restores_only_the_zone() {
    let p1 = Player::new("p1".into(), "Player 1".into(), true);
    let p2 = Player::new("p2".into(), "Player 2".into(), false);
    let mut gs = GameState::new(p1, p2, rabuka_engine::Arc::new(CardDatabase::default()));
    for id in 201..204 {
        gs.player1.energy_zone.push_active(id);
    }
    for id in 211..213 {
        gs.player1.energy_zone.add_card_wait(id);
    }
    gs.player2.energy_zone.push_active(301);
    let opp_before = gs.player2.energy_zone.clone();

    let mut journal = EnergyZoneUndo::new();
    let mark = journal.checkpoint(&gs.player1.energy_zone);
    let expected = gs.player1.energy_zone.clone();

    // Simulate a search branch mutating the zone in place.
    gs.player1.energy_zone.pay_energy(2).unwrap();
    gs.player1.energy_zone.push_active(999);
    gs.player1.energy_zone.set_indices_waited(&[0]);
    assert!(
        journal.rollback_to(&mut gs.player1.energy_zone, mark),
        "game-state rollback"
    );
    assert_zone_eq(&gs.player1.energy_zone, &expected, "game-state rollback");
    assert_zone_eq(&gs.player2.energy_zone, &opp_before, "opponent zone untouched");
}

// ── Hand (D135): same harness shape over the shared ZoneUndo core ────

fn assert_hand_eq(actual: &Hand, expected: &Hand, ctx: &str) {
    assert_eq!(actual.cards, expected.cards, "{ctx}: hand cards");
}

/// One random Hand mutation. Mixes the API (`add_card`/`remove_card`)
/// with the direct field writes real engine code performs (push,
/// insert, retain, swap, reverse, clear) — snapshot restore must cover
/// all of them indiscriminately.
fn apply_random_hand_op(hand: &mut Hand, rng: &mut Lcg, next_id: &mut i16) {
    match rng.below(9) {
        0 => {
            *next_id += 1;
            hand.add_card(*next_id);
        }
        1 => {
            *next_id += 1;
            hand.cards.push(*next_id);
        }
        2 => {
            if !hand.cards.is_empty() {
                let at = rng.below(hand.cards.len());
                hand.remove_card(at);
            }
        }
        3 => {
            if !hand.cards.is_empty() {
                let at = rng.below(hand.cards.len());
                hand.cards.remove(at);
            }
        }
        4 => {
            *next_id += 1;
            let at = rng.below(hand.cards.len() + 1);
            hand.cards.insert(at, *next_id);
        }
        5 => {
            if !hand.cards.is_empty() {
                let victim = hand.cards[rng.below(hand.cards.len())];
                hand.cards.retain(|c| *c != victim);
            }
        }
        6 => {
            if hand.cards.len() >= 2 {
                let i = rng.below(hand.cards.len());
                let j = rng.below(hand.cards.len());
                hand.cards.swap(i, j);
            }
        }
        7 => hand.cards.reverse(),
        _ => hand.cards.clear(),
    }
}

#[test]
fn hand_journal_random_walk_restores_every_mark() {
    let mut hand = Hand::new();
    let mut next_id = 500i16;
    for _ in 0..4 {
        hand.add_card(next_id);
        next_id += 1;
    }
    let mut journal = HandUndo::new();
    let mut marks: Vec<(usize, Hand)> = Vec::new();
    let mut rng = Lcg(0x9E37_79B9_7F4A_7C15);

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_hand_op(&mut hand, &mut rng, &mut next_id),
            6 => {
                let mark = journal.checkpoint(&hand);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, hand.clone()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut hand, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_hand_eq(&hand, &expected, &format!("step {step} rollback_to({mark})"));
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut hand), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_hand_eq(&hand, &expected, &format!("step {step} undo"));
                }
            }
            _ => {
                let before = hand.clone();
                assert!(
                    !journal.rollback_to(&mut hand, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_hand_eq(&hand, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut hand, *mark));
        assert_hand_eq(&hand, expected, "final rollback to first mark");
    }
}

#[test]
fn hand_journal_inside_game_state_restores_only_the_hand() {
    let p1 = Player::new("p1".into(), "Player 1".into(), true);
    let p2 = Player::new("p2".into(), "Player 2".into(), false);
    let mut gs = GameState::new(p1, p2, rabuka_engine::Arc::new(CardDatabase::default()));
    for id in 601..605 {
        gs.player1.hand.add_card(id);
    }
    gs.player2.hand.add_card(701);
    gs.player1.energy_zone.push_active(801);
    let opp_hand_before = gs.player2.hand.clone();
    let energy_before = gs.player1.energy_zone.clone();
    gs.turn_number = 7;

    let mut journal = HandUndo::new();
    let mark = journal.checkpoint(&gs.player1.hand);
    let expected = gs.player1.hand.clone();

    // Simulate a search branch discarding/drawing in place.
    gs.player1.hand.remove_card(0);
    gs.player1.hand.cards.push(999);
    gs.player1.hand.cards.reverse();
    assert!(
        journal.rollback_to(&mut gs.player1.hand, mark),
        "game-state rollback"
    );
    assert_hand_eq(&gs.player1.hand, &expected, "game-state rollback");
    assert_hand_eq(&gs.player2.hand, &opp_hand_before, "opponent hand untouched");
    assert_zone_eq(&gs.player1.energy_zone, &energy_before, "energy zone untouched");
    assert_eq!(gs.turn_number, 7, "non-zone state untouched");
}

// ── Waitroom (D136): same harness, plus the RNG-stream contract ──────

fn assert_waitroom_eq(actual: &Waitroom, expected: &Waitroom, ctx: &str) {
    assert_eq!(actual.cards, expected.cards, "{ctx}: waitroom cards");
}

/// One random Waitroom mutation over the real API surface (`add_card`,
/// `take_all`, `remove_card` retain-all, `shuffle`) plus direct field
/// writes. Duplicates arise from op 1 so `remove_card`'s retain-all
/// semantics are exercised against snapshot restore.
fn apply_random_waitroom_op(zone: &mut Waitroom, rng: &mut Lcg, next_id: &mut i16) {
    match rng.below(10) {
        0 => {
            *next_id += 1;
            zone.add_card(*next_id);
        }
        1 => {
            if zone.cards.is_empty() {
                *next_id += 1;
                zone.add_card(*next_id);
            } else {
                let dup = zone.cards[rng.below(zone.cards.len())];
                zone.add_card(dup);
            }
        }
        2 => {
            zone.take_all();
        }
        3 => {
            if !zone.cards.is_empty() {
                let victim = zone.cards[rng.below(zone.cards.len())];
                zone.remove_card(victim);
            }
        }
        4 => zone.shuffle(),
        5 => {
            *next_id += 1;
            zone.cards.push(*next_id);
        }
        6 => {
            if !zone.cards.is_empty() {
                let at = rng.below(zone.cards.len());
                zone.cards.remove(at);
            }
        }
        7 => {
            if !zone.cards.is_empty() {
                let victim = zone.cards[rng.below(zone.cards.len())];
                zone.cards.retain(|c| *c != victim);
            }
        }
        8 => {
            if zone.cards.len() >= 2 {
                let i = rng.below(zone.cards.len());
                let j = rng.below(zone.cards.len());
                zone.cards.swap(i, j);
            } else {
                zone.cards.reverse();
            }
        }
        _ => zone.cards.clear(),
    }
}

#[test]
fn waitroom_journal_random_walk_restores_every_mark() {
    let mut zone = Waitroom::new();
    let mut next_id = 900i16;
    for _ in 0..6 {
        zone.add_card(next_id);
        next_id += 1;
    }
    let mut journal = WaitroomUndo::new();
    let mut marks: Vec<(usize, Waitroom)> = Vec::new();
    let mut rng = Lcg(0xD1B5_4A32_D192_ED03);

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_waitroom_op(&mut zone, &mut rng, &mut next_id),
            6 => {
                let mark = journal.checkpoint(&zone);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, zone.clone()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut zone, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_waitroom_eq(
                        &zone,
                        &expected,
                        &format!("step {step} rollback_to({mark})"),
                    );
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut zone), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_waitroom_eq(&zone, &expected, &format!("step {step} undo"));
                }
            }
            _ => {
                let before = zone.clone();
                assert!(
                    !journal.rollback_to(&mut zone, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_waitroom_eq(&zone, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut zone, *mark));
        assert_waitroom_eq(&zone, expected, "final rollback to first mark");
    }
}

/// The RNG-stream contract (D136): rollback restores the shuffled
/// ORDER, but the thread-local RNG stream stays advanced — zone
/// rollback is not stream rewind. Callers combine it with an explicit
/// `rng::checkpoint`/`restore` (the existing RngGuard pattern) when a
/// branch must be replay-reproducible.
#[test]
fn waitroom_journal_restores_shuffle_order_but_not_rng_stream() {
    let seeded = || {
        let mut zone = Waitroom::new();
        for id in 701..709 {
            zone.add_card(id);
        }
        zone
    };

    // Baseline stream after seed(4242): three draws with no shuffle.
    rabuka_engine::rng::seed(4242);
    let baseline: Vec<usize> = (0..3).map(|_| rabuka_engine::rng::rand_range(1_000_000)).collect();

    // Branch: same seed, checkpoint, shuffle (consumes the stream), rollback.
    rabuka_engine::rng::seed(4242);
    let mut zone = seeded();
    let before = zone.clone();
    let mut journal = WaitroomUndo::new();
    let mark = journal.checkpoint(&zone);
    zone.shuffle();
    assert!(journal.rollback_to(&mut zone, mark));
    assert_waitroom_eq(&zone, &before, "shuffle order restored by rollback");
    let after_rollback: Vec<usize> =
        (0..3).map(|_| rabuka_engine::rng::rand_range(1_000_000)).collect();
    assert_ne!(
        baseline, after_rollback,
        "journal rollback must NOT rewind the RNG stream (shuffle consumed it)"
    );

    // With the caller-side RNG checkpoint/restore (RngGuard pattern),
    // the same branch replays the baseline stream exactly.
    rabuka_engine::rng::seed(4242);
    let rng_mark = rabuka_engine::rng::checkpoint();
    let mut zone = seeded();
    let mut journal = WaitroomUndo::new();
    let mark = journal.checkpoint(&zone);
    zone.shuffle();
    assert!(journal.rollback_to(&mut zone, mark));
    rabuka_engine::rng::restore(rng_mark);
    let rewound: Vec<usize> =
        (0..3).map(|_| rabuka_engine::rng::rand_range(1_000_000)).collect();
    assert_eq!(baseline, rewound, "explicit RNG restore rewinds the stream");
}

#[test]
fn waitroom_journal_inside_game_state_restores_only_the_waitroom() {
    let p1 = Player::new("p1".into(), "Player 1".into(), true);
    let p2 = Player::new("p2".into(), "Player 2".into(), false);
    let mut gs = GameState::new(p1, p2, rabuka_engine::Arc::new(CardDatabase::default()));
    for id in 901..905 {
        gs.player1.waitroom.add_card(id);
    }
    gs.player2.waitroom.add_card(991);
    gs.player1.hand.add_card(801);
    let opp_before = gs.player2.waitroom.clone();
    let hand_before = gs.player1.hand.clone();

    let mut journal = WaitroomUndo::new();
    let mark = journal.checkpoint(&gs.player1.waitroom);
    let expected = gs.player1.waitroom.clone();

    gs.player1.waitroom.shuffle();
    gs.player1.waitroom.take_all();
    gs.player1.waitroom.add_card(999);
    assert!(
        journal.rollback_to(&mut gs.player1.waitroom, mark),
        "game-state rollback"
    );
    assert_waitroom_eq(&gs.player1.waitroom, &expected, "game-state rollback");
    assert_waitroom_eq(&gs.player2.waitroom, &opp_before, "opponent waitroom untouched");
    assert_hand_eq(&gs.player1.hand, &hand_before, "hand untouched");
}

// ── Decks (D137): MainDeck + EnergyDeck, same harness shape ──────────

fn assert_main_deck_eq(actual: &MainDeck, expected: &MainDeck, ctx: &str) {
    assert_eq!(actual.cards, expected.cards, "{ctx}: main deck cards");
}

fn assert_energy_deck_eq(actual: &EnergyDeck, expected: &EnergyDeck, ctx: &str) {
    assert_eq!(actual.cards, expected.cards, "{ctx}: energy deck cards");
}

/// One random MainDeck mutation over the real surface (`draw`,
/// `draw_bottom`, `draw_multiple`, `add_to_bottom`, `shuffle`) plus
/// the direct field writes engine code performs (top/mid inserts,
/// removals, swaps in determinization).
fn apply_random_main_deck_op(deck: &mut MainDeck, rng: &mut Lcg, next_id: &mut i16) {
    match rng.below(11) {
        0 => {
            deck.draw();
        }
        1 => {
            deck.draw_bottom();
        }
        2 => {
            deck.draw_multiple(2);
        }
        3 => {
            *next_id += 1;
            deck.add_to_bottom(*next_id);
        }
        4 => {
            *next_id += 1;
            deck.cards.insert(0, *next_id);
        }
        5 => {
            *next_id += 1;
            let at = rng.below(deck.cards.len() + 1);
            deck.cards.insert(at, *next_id);
        }
        6 => {
            if !deck.cards.is_empty() {
                let at = rng.below(deck.cards.len());
                deck.cards.remove(at);
            }
        }
        7 => {
            if !deck.cards.is_empty() {
                let victim = deck.cards[rng.below(deck.cards.len())];
                deck.cards.retain(|c| *c != victim);
            }
        }
        8 => {
            if deck.cards.len() >= 2 {
                let i = rng.below(deck.cards.len());
                let j = rng.below(deck.cards.len());
                deck.cards.swap(i, j);
            } else {
                deck.cards.reverse();
            }
        }
        9 => deck.shuffle(),
        _ => deck.cards.clear(),
    }
}

/// One random EnergyDeck mutation (`draw`/`add_card` API plus direct
/// field writes; duplicates arise from op 1).
fn apply_random_energy_deck_op(deck: &mut EnergyDeck, rng: &mut Lcg, next_id: &mut i16) {
    match rng.below(9) {
        0 => {
            deck.draw();
        }
        1 => {
            if deck.cards.is_empty() {
                *next_id += 1;
                deck.add_card(*next_id);
            } else {
                let dup = deck.cards[rng.below(deck.cards.len())];
                deck.add_card(dup);
            }
        }
        2 => {
            *next_id += 1;
            deck.add_card(*next_id);
        }
        3 => {
            if !deck.cards.is_empty() {
                let at = rng.below(deck.cards.len());
                deck.cards.remove(at);
            }
        }
        4 => {
            *next_id += 1;
            let at = rng.below(deck.cards.len() + 1);
            deck.cards.insert(at, *next_id);
        }
        5 => {
            if !deck.cards.is_empty() {
                let victim = deck.cards[rng.below(deck.cards.len())];
                deck.cards.retain(|c| *c != victim);
            }
        }
        6 => {
            if deck.cards.len() >= 2 {
                let i = rng.below(deck.cards.len());
                let j = rng.below(deck.cards.len());
                deck.cards.swap(i, j);
            } else {
                deck.cards.reverse();
            }
        }
        7 => {
            *next_id += 1;
            deck.cards.push(*next_id);
        }
        _ => deck.cards.clear(),
    }
}

#[test]
fn main_deck_journal_random_walk_restores_every_mark() {
    let mut deck = MainDeck::new();
    let mut next_id = 1100i16;
    for _ in 0..8 {
        deck.add_to_bottom(next_id);
        next_id += 1;
    }
    let mut journal = MainDeckUndo::new();
    let mut marks: Vec<(usize, MainDeck)> = Vec::new();
    let mut rng = Lcg(0xA076_1D64_78BD_642F);

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_main_deck_op(&mut deck, &mut rng, &mut next_id),
            6 => {
                let mark = journal.checkpoint(&deck);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, deck.clone()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut deck, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_main_deck_eq(
                        &deck,
                        &expected,
                        &format!("step {step} rollback_to({mark})"),
                    );
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut deck), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_main_deck_eq(&deck, &expected, &format!("step {step} undo"));
                }
            }
            _ => {
                let before = deck.clone();
                assert!(
                    !journal.rollback_to(&mut deck, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_main_deck_eq(&deck, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut deck, *mark));
        assert_main_deck_eq(&deck, expected, "final rollback to first mark");
    }
}

#[test]
fn energy_deck_journal_random_walk_restores_every_mark() {
    let mut deck = EnergyDeck::new();
    let mut next_id = 1300i16;
    for _ in 0..6 {
        deck.add_card(next_id);
        next_id += 1;
    }
    let mut journal = EnergyDeckUndo::new();
    let mut marks: Vec<(usize, EnergyDeck)> = Vec::new();
    let mut rng = Lcg(0xE703_7ED1_A0B4_28DB);

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_energy_deck_op(&mut deck, &mut rng, &mut next_id),
            6 => {
                let mark = journal.checkpoint(&deck);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, deck.clone()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut deck, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_energy_deck_eq(
                        &deck,
                        &expected,
                        &format!("step {step} rollback_to({mark})"),
                    );
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut deck), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_energy_deck_eq(&deck, &expected, &format!("step {step} undo"));
                }
            }
            _ => {
                let before = deck.clone();
                assert!(
                    !journal.rollback_to(&mut deck, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_energy_deck_eq(&deck, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut deck, *mark));
        assert_energy_deck_eq(&deck, expected, "final rollback to first mark");
    }
}

#[test]
fn main_deck_journal_inside_game_state_restores_only_the_deck() {
    let p1 = Player::new("p1".into(), "Player 1".into(), true);
    let p2 = Player::new("p2".into(), "Player 2".into(), false);
    let mut gs = GameState::new(p1, p2, rabuka_engine::Arc::new(CardDatabase::default()));
    for id in 1501..1509 {
        gs.player1.main_deck.add_to_bottom(id);
    }
    gs.player2.main_deck.add_to_bottom(1591);
    gs.player1.hand.add_card(1601);
    let opp_before = gs.player2.main_deck.clone();
    let hand_before = gs.player1.hand.clone();

    let mut journal = MainDeckUndo::new();
    let mark = journal.checkpoint(&gs.player1.main_deck);
    let expected = gs.player1.main_deck.clone();

    // Simulate a search branch drawing/shuffling/returning in place.
    gs.player1.main_deck.draw_multiple(2);
    gs.player1.main_deck.shuffle();
    gs.player1.main_deck.add_to_bottom(1999);
    assert!(
        journal.rollback_to(&mut gs.player1.main_deck, mark),
        "game-state rollback"
    );
    assert_main_deck_eq(&gs.player1.main_deck, &expected, "game-state rollback");
    assert_main_deck_eq(&gs.player2.main_deck, &opp_before, "opponent deck untouched");
    assert_hand_eq(&gs.player1.hand, &hand_before, "hand untouched");
}

// ── Live pair (D138): LiveCardZone (incl. face_up) + SuccessLiveCardZone ──

fn assert_live_zone_eq(actual: &LiveCardZone, expected: &LiveCardZone, ctx: &str) {
    assert_eq!(actual.cards, expected.cards, "{ctx}: live zone cards");
    assert_eq!(actual.face_up, expected.face_up, "{ctx}: face_up");
}

fn assert_success_zone_eq(actual: &SuccessLiveCardZone, expected: &SuccessLiveCardZone, ctx: &str) {
    assert_eq!(actual.cards, expected.cards, "{ctx}: success zone cards");
}

/// One random LiveCardZone mutation: API (`add_card`, `clear`) plus
/// direct field writes, including `face_up` flips (real code sets it
/// at live start — snapshot restore must cover the bool too).
fn apply_random_live_zone_op(zone: &mut LiveCardZone, rng: &mut Lcg, next_id: &mut i16) {
    match rng.below(10) {
        0 => {
            *next_id += 1;
            zone.add_card(*next_id);
        }
        1 => {
            if zone.cards.is_empty() {
                *next_id += 1;
                zone.add_card(*next_id);
            } else {
                let dup = zone.cards[rng.below(zone.cards.len())];
                zone.add_card(dup);
            }
        }
        2 => {
            zone.clear();
        }
        3 => {
            *next_id += 1;
            zone.cards.push(*next_id);
        }
        4 => {
            if !zone.cards.is_empty() {
                let at = rng.below(zone.cards.len());
                zone.cards.remove(at);
            }
        }
        5 => {
            *next_id += 1;
            let at = rng.below(zone.cards.len() + 1);
            zone.cards.insert(at, *next_id);
        }
        6 => {
            if !zone.cards.is_empty() {
                let victim = zone.cards[rng.below(zone.cards.len())];
                zone.cards.retain(|c| *c != victim);
            }
        }
        7 => {
            if zone.cards.len() >= 2 {
                let i = rng.below(zone.cards.len());
                let j = rng.below(zone.cards.len());
                zone.cards.swap(i, j);
            } else {
                zone.cards.reverse();
            }
        }
        8 => {
            zone.face_up = rng.below(2) == 0;
        }
        _ => zone.cards.clear(),
    }
}

/// One random SuccessLiveCardZone mutation (`add_card` API plus
/// direct field writes; duplicates via op 1).
fn apply_random_success_zone_op(zone: &mut SuccessLiveCardZone, rng: &mut Lcg, next_id: &mut i16) {
    match rng.below(9) {
        0 => {
            *next_id += 1;
            zone.add_card(*next_id);
        }
        1 => {
            if zone.cards.is_empty() {
                *next_id += 1;
                zone.add_card(*next_id);
            } else {
                let dup = zone.cards[rng.below(zone.cards.len())];
                zone.add_card(dup);
            }
        }
        2 => {
            *next_id += 1;
            zone.cards.push(*next_id);
        }
        3 => {
            if !zone.cards.is_empty() {
                let at = rng.below(zone.cards.len());
                zone.cards.remove(at);
            }
        }
        4 => {
            *next_id += 1;
            let at = rng.below(zone.cards.len() + 1);
            zone.cards.insert(at, *next_id);
        }
        5 => {
            if !zone.cards.is_empty() {
                let victim = zone.cards[rng.below(zone.cards.len())];
                zone.cards.retain(|c| *c != victim);
            }
        }
        6 => {
            if zone.cards.len() >= 2 {
                let i = rng.below(zone.cards.len());
                let j = rng.below(zone.cards.len());
                zone.cards.swap(i, j);
            } else {
                zone.cards.reverse();
            }
        }
        7 => {
            *next_id += 1;
            zone.cards.push(*next_id);
        }
        _ => zone.cards.clear(),
    }
}

#[test]
fn live_card_zone_journal_random_walk_restores_every_mark() {
    let mut zone = LiveCardZone::new();
    let mut next_id = 1700i16;
    for _ in 0..3 {
        zone.add_card(next_id);
        next_id += 1;
    }
    let mut journal = LiveCardZoneUndo::new();
    let mut marks: Vec<(usize, LiveCardZone)> = Vec::new();
    let mut rng = Lcg(0x5915_9476_71CF_17B7);

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_live_zone_op(&mut zone, &mut rng, &mut next_id),
            6 => {
                let mark = journal.checkpoint(&zone);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, zone.clone()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut zone, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_live_zone_eq(
                        &zone,
                        &expected,
                        &format!("step {step} rollback_to({mark})"),
                    );
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut zone), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_live_zone_eq(&zone, &expected, &format!("step {step} undo"));
                }
            }
            _ => {
                let before = zone.clone();
                assert!(
                    !journal.rollback_to(&mut zone, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_live_zone_eq(&zone, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut zone, *mark));
        assert_live_zone_eq(&zone, expected, "final rollback to first mark");
    }
}

#[test]
fn success_live_zone_journal_random_walk_restores_every_mark() {
    let mut zone = SuccessLiveCardZone::new();
    let mut next_id = 1900i16;
    for _ in 0..3 {
        zone.add_card(next_id);
        next_id += 1;
    }
    let mut journal = SuccessLiveCardZoneUndo::new();
    let mut marks: Vec<(usize, SuccessLiveCardZone)> = Vec::new();
    let mut rng = Lcg(0xA310_90E4_5B7A_3C19);

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_success_zone_op(&mut zone, &mut rng, &mut next_id),
            6 => {
                let mark = journal.checkpoint(&zone);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, zone.clone()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut zone, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_success_zone_eq(
                        &zone,
                        &expected,
                        &format!("step {step} rollback_to({mark})"),
                    );
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut zone), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_success_zone_eq(&zone, &expected, &format!("step {step} undo"));
                }
            }
            _ => {
                let before = zone.clone();
                assert!(
                    !journal.rollback_to(&mut zone, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_success_zone_eq(&zone, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut zone, *mark));
        assert_success_zone_eq(&zone, expected, "final rollback to first mark");
    }
}

#[test]
fn live_zone_journal_inside_game_state_restores_only_the_live_zone() {
    let p1 = Player::new("p1".into(), "Player 1".into(), true);
    let p2 = Player::new("p2".into(), "Player 2".into(), false);
    let mut gs = GameState::new(p1, p2, rabuka_engine::Arc::new(CardDatabase::default()));
    gs.player1.live_card_zone.add_card(2101);
    gs.player1.live_card_zone.add_card(2102);
    gs.player2.live_card_zone.add_card(2191);
    gs.player1.success_live_card_zone.add_card(2201);
    let opp_before = gs.player2.live_card_zone.clone();
    let success_before = gs.player1.success_live_card_zone.clone();

    let mut journal = LiveCardZoneUndo::new();
    let mark = journal.checkpoint(&gs.player1.live_card_zone);
    let expected = gs.player1.live_card_zone.clone();
    assert!(!expected.face_up, "precondition: zone starts face-down");

    // Simulate a search branch returning/clearing/flipping in place.
    gs.player1.live_card_zone.clear();
    gs.player1.live_card_zone.add_card(2999);
    gs.player1.live_card_zone.face_up = true;
    assert!(
        journal.rollback_to(&mut gs.player1.live_card_zone, mark),
        "game-state rollback"
    );
    assert_live_zone_eq(&gs.player1.live_card_zone, &expected, "game-state rollback");
    assert_live_zone_eq(&gs.player2.live_card_zone, &opp_before, "opponent live zone untouched");
    assert_success_zone_eq(
        &gs.player1.success_live_card_zone,
        &success_before,
        "success zone untouched",
    );
}

// ── ExclusionZone + Stage (D139) ─────────────────────────────────────

fn assert_exclusion_eq(actual: &ExclusionZone, expected: &ExclusionZone, ctx: &str) {
    assert_eq!(actual.cards, expected.cards, "{ctx}: exclusion cards");
}

fn assert_stage_eq(actual: &Stage, expected: &Stage, ctx: &str) {
    assert_eq!(actual.stage, expected.stage, "{ctx}: stage slots");
    for slot in 0..3 {
        assert_eq!(
            actual.under_cards[slot], expected.under_cards[slot],
            "{ctx}: under stack {slot}"
        );
        assert_eq!(
            actual.pending_duplicate_members[slot],
            expected.pending_duplicate_members[slot],
            "{ctx}: pending duplicates {slot}"
        );
    }
}

/// One random ExclusionZone mutation (`add_card` API — face_up arg is
/// currently ignored by the impl — plus direct field writes).
fn apply_random_exclusion_op(zone: &mut ExclusionZone, rng: &mut Lcg, next_id: &mut i16) {
    match rng.below(9) {
        0 => {
            *next_id += 1;
            zone.add_card(*next_id, rng.below(2) == 0);
        }
        1 => {
            if zone.cards.is_empty() {
                *next_id += 1;
                zone.add_card(*next_id, true);
            } else {
                let dup = zone.cards[rng.below(zone.cards.len())];
                zone.add_card(dup, false);
            }
        }
        2 => {
            *next_id += 1;
            zone.cards.push(*next_id);
        }
        3 => {
            if !zone.cards.is_empty() {
                let at = rng.below(zone.cards.len());
                zone.cards.remove(at);
            }
        }
        4 => {
            *next_id += 1;
            let at = rng.below(zone.cards.len() + 1);
            zone.cards.insert(at, *next_id);
        }
        5 => {
            if !zone.cards.is_empty() {
                let victim = zone.cards[rng.below(zone.cards.len())];
                zone.cards.retain(|c| *c != victim);
            }
        }
        6 => {
            if zone.cards.len() >= 2 {
                let i = rng.below(zone.cards.len());
                let j = rng.below(zone.cards.len());
                zone.cards.swap(i, j);
            } else {
                zone.cards.reverse();
            }
        }
        7 => {
            *next_id += 1;
            zone.cards.push(*next_id);
        }
        _ => zone.cards.clear(),
    }
}

fn random_area(rng: &mut Lcg) -> MemberArea {
    match rng.below(3) {
        0 => MemberArea::LeftSide,
        1 => MemberArea::Center,
        _ => MemberArea::RightSide,
    }
}

/// One random Stage mutation over the real surface (`set_area`,
/// `stage_member_for_check_timing` incl. its pending-duplicate push,
/// `place_under_card`, `take_pending_duplicate_members`) plus direct
/// slot/under-stack writes.
fn apply_random_stage_op(stage: &mut Stage, rng: &mut Lcg, next_id: &mut i16) {
    match rng.below(10) {
        0 => {
            *next_id += 1;
            stage.set_area(random_area(rng), *next_id);
        }
        1 => {
            // Clearing a slot (EMPTY_SLOT = -1) is a real mutation shape.
            stage.set_area(random_area(rng), -1);
        }
        2 => {
            *next_id += 1;
            stage.stage_member_for_check_timing(random_area(rng), *next_id);
        }
        3 => {
            *next_id += 1;
            stage.place_under_card(random_area(rng), *next_id);
        }
        4 => {
            stage.take_pending_duplicate_members(random_area(rng));
        }
        5 => {
            *next_id += 1;
            let slot = rng.below(3);
            stage.under_cards[slot].push(*next_id);
        }
        6 => {
            let slot = rng.below(3);
            if !stage.under_cards[slot].is_empty() {
                let at = rng.below(stage.under_cards[slot].len());
                stage.under_cards[slot].remove(at);
            }
        }
        7 => {
            let slot = rng.below(3);
            *next_id += 1;
            let at = rng.below(stage.under_cards[slot].len() + 1);
            stage.under_cards[slot].insert(at, *next_id);
        }
        8 => {
            let slot = rng.below(3);
            if !stage.under_cards[slot].is_empty() {
                let victim = stage.under_cards[slot][rng.below(stage.under_cards[slot].len())];
                stage.under_cards[slot].retain(|c| *c != victim);
            }
        }
        _ => {
            // Direct slot write or under-stack clear.
            if rng.below(2) == 0 {
                let slot = rng.below(3);
                *next_id += 1;
                stage.stage[slot] = *next_id;
            } else {
                let slot = rng.below(3);
                stage.under_cards[slot].clear();
            }
        }
    }
}

#[test]
fn exclusion_zone_journal_random_walk_restores_every_mark() {
    let mut zone = ExclusionZone::new();
    let mut next_id = 2300i16;
    for _ in 0..4 {
        zone.add_card(next_id, true);
        next_id += 1;
    }
    let mut journal = ExclusionZoneUndo::new();
    let mut marks: Vec<(usize, ExclusionZone)> = Vec::new();
    let mut rng = Lcg(0xC2B2_AE3D_27D4_EB4F);

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_exclusion_op(&mut zone, &mut rng, &mut next_id),
            6 => {
                let mark = journal.checkpoint(&zone);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, zone.clone()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut zone, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_exclusion_eq(
                        &zone,
                        &expected,
                        &format!("step {step} rollback_to({mark})"),
                    );
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut zone), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_exclusion_eq(&zone, &expected, &format!("step {step} undo"));
                }
            }
            _ => {
                let before = zone.clone();
                assert!(
                    !journal.rollback_to(&mut zone, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_exclusion_eq(&zone, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut zone, *mark));
        assert_exclusion_eq(&zone, expected, "final rollback to first mark");
    }
}

#[test]
fn stage_journal_random_walk_restores_every_mark() {
    let mut stage = Stage::new();
    let mut next_id = 2500i16;
    stage.set_area(MemberArea::Center, next_id);
    next_id += 1;
    stage.place_under_card(MemberArea::Center, next_id);
    next_id += 1;
    let mut journal = StageUndo::new();
    let mut marks: Vec<(usize, Stage)> = Vec::new();
    let mut rng = Lcg(0x1656_67BA_19E3_77DE);

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_stage_op(&mut stage, &mut rng, &mut next_id),
            6 => {
                let mark = journal.checkpoint(&stage);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, stage.clone()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut stage, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_stage_eq(
                        &stage,
                        &expected,
                        &format!("step {step} rollback_to({mark})"),
                    );
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut stage), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_stage_eq(&stage, &expected, &format!("step {step} undo"));
                }
            }
            _ => {
                let before = stage.clone();
                assert!(
                    !journal.rollback_to(&mut stage, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_stage_eq(&stage, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut stage, *mark));
        assert_stage_eq(&stage, expected, "final rollback to first mark");
    }
}

#[test]
fn stage_journal_inside_game_state_restores_only_the_stage() {
    let p1 = Player::new("p1".into(), "Player 1".into(), true);
    let p2 = Player::new("p2".into(), "Player 2".into(), false);
    let mut gs = GameState::new(p1, p2, rabuka_engine::Arc::new(CardDatabase::default()));
    gs.player1.stage.set_area(MemberArea::Center, 2701);
    gs.player1.stage.place_under_card(MemberArea::Center, 2702);
    gs.player2.stage.set_area(MemberArea::LeftSide, 2791);
    let opp_before = gs.player2.stage.clone();
    let hand_before = gs.player1.hand.clone();

    let mut journal = StageUndo::new();
    let mark = journal.checkpoint(&gs.player1.stage);
    let expected = gs.player1.stage.clone();

    // Simulate a search branch: baton replacement (pending-duplicate
    // push) + under-stack growth + slot clear, in place.
    gs.player1.stage.stage_member_for_check_timing(MemberArea::Center, 2999);
    gs.player1.stage.place_under_card(MemberArea::Center, 2998);
    gs.player1.stage.set_area(MemberArea::LeftSide, -1);
    assert!(
        journal.rollback_to(&mut gs.player1.stage, mark),
        "game-state rollback"
    );
    assert_stage_eq(&gs.player1.stage, &expected, "game-state rollback");
    assert_stage_eq(&gs.player2.stage, &opp_before, "opponent stage untouched");
    assert_hand_eq(&gs.player1.hand, &hand_before, "hand untouched");
}

// ── ResolutionZone (D140): shared zone, cards+owners parallel vecs ───

fn assert_resolution_eq(actual: &ResolutionZone, expected: &ResolutionZone, ctx: &str) {
    assert_eq!(actual.cards, expected.cards, "{ctx}: resolution cards");
    assert_eq!(actual.owners, expected.owners, "{ctx}: resolution owners");
}

/// One random ResolutionZone mutation over the real API (`add_card`,
/// `add_card_for_owner`, paired `swap_slots`, `clear`) plus direct
/// writes to either parallel vec — including the desync shapes real
/// code can produce (card pushed without owner tag and vice versa),
/// which snapshot restore must still undo exactly, pairing included.
fn apply_random_resolution_op(zone: &mut ResolutionZone, rng: &mut Lcg, next_id: &mut i16) {
    match rng.below(11) {
        0 => {
            *next_id += 1;
            zone.add_card(*next_id);
        }
        1 => {
            *next_id += 1;
            let owner = rng.below(2) as u8;
            zone.add_card_for_owner(*next_id, owner);
        }
        2 => {
            if zone.cards.len() >= 2 {
                let i = rng.below(zone.cards.len());
                let j = rng.below(zone.cards.len());
                let _ = zone.swap_slots(i, j);
            }
        }
        3 => {
            zone.clear();
        }
        4 => {
            *next_id += 1;
            let owner = rng.below(2) as u8;
            zone.cards.push(*next_id);
            zone.owners.push(owner);
        }
        5 => {
            // Desync: card without an owner tag.
            *next_id += 1;
            zone.cards.push(*next_id);
        }
        6 => {
            // Desync: owner tag without a card.
            zone.owners.push(rng.below(2) as u8);
        }
        7 => {
            if !zone.cards.is_empty() && !zone.owners.is_empty() {
                let at = rng.below(zone.cards.len().min(zone.owners.len()));
                zone.cards.remove(at);
                zone.owners.remove(at);
            }
        }
        8 => {
            if !zone.cards.is_empty() {
                let victim = zone.cards[rng.below(zone.cards.len())];
                zone.cards.retain(|c| *c != victim);
            }
        }
        9 => {
            if zone.cards.len() >= 2 {
                let i = rng.below(zone.cards.len());
                let j = rng.below(zone.cards.len());
                zone.cards.swap(i, j);
                if i < zone.owners.len() && j < zone.owners.len() {
                    zone.owners.swap(i, j);
                }
            }
        }
        _ => {
            zone.cards.clear();
            zone.owners.clear();
        }
    }
}

#[test]
fn resolution_zone_journal_random_walk_restores_every_mark() {
    let mut zone = ResolutionZone::new();
    let mut next_id = 3100i16;
    zone.add_card_for_owner(next_id, 0);
    next_id += 1;
    zone.add_card_for_owner(next_id, 1);
    next_id += 1;
    zone.add_card(next_id);
    next_id += 1;
    let mut journal = ResolutionZoneUndo::new();
    let mut marks: Vec<(usize, ResolutionZone)> = Vec::new();
    let mut rng = Lcg(0x8EBC_6AF0_9C6D_2F41);

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_resolution_op(&mut zone, &mut rng, &mut next_id),
            6 => {
                let mark = journal.checkpoint(&zone);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, zone.clone()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut zone, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_resolution_eq(
                        &zone,
                        &expected,
                        &format!("step {step} rollback_to({mark})"),
                    );
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut zone), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_resolution_eq(&zone, &expected, &format!("step {step} undo"));
                }
            }
            _ => {
                let before = zone.clone();
                assert!(
                    !journal.rollback_to(&mut zone, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_resolution_eq(&zone, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut zone, *mark));
        assert_resolution_eq(&zone, expected, "final rollback to first mark");
        assert_eq!(
            zone.cards.len(),
            zone.owners.len(),
            "seeded marks are paired; final restore keeps the pairing"
        );
    }
}

#[test]
fn resolution_zone_journal_inside_game_state_restores_only_the_zone() {
    let p1 = Player::new("p1".into(), "Player 1".into(), true);
    let p2 = Player::new("p2".into(), "Player 2".into(), false);
    let mut gs = GameState::new(p1, p2, rabuka_engine::Arc::new(CardDatabase::default()));
    gs.resolution_zone.add_card_for_owner(3201, 0);
    gs.resolution_zone.add_card_for_owner(3202, 1);
    gs.player1.hand.add_card(3301);
    gs.player2.hand.add_card(3391);
    let p1_hand = gs.player1.hand.clone();
    let p2_hand = gs.player2.hand.clone();

    let mut journal = ResolutionZoneUndo::new();
    let mark = journal.checkpoint(&gs.resolution_zone);
    let expected = gs.resolution_zone.clone();

    // Simulate a search branch swapping/clearing/re-tagging in place.
    gs.resolution_zone.swap_slots(0, 1).unwrap();
    gs.resolution_zone.add_card_for_owner(3999, 0);
    gs.resolution_zone.clear();
    gs.resolution_zone.add_card(3998);
    assert!(
        journal.rollback_to(&mut gs.resolution_zone, mark),
        "game-state rollback"
    );
    assert_resolution_eq(&gs.resolution_zone, &expected, "game-state rollback");
    assert_hand_eq(&gs.player1.hand, &p1_hand, "p1 hand untouched");
    assert_hand_eq(&gs.player2.hand, &p2_hand, "p2 hand untouched");
}

// ── GameModifiers maps (D141): first non-zone state area ─────────────

fn assert_mods_eq(actual: &GameModifiers, expected: &GameModifiers, ctx: &str) {
    assert_eq!(actual.blade_modifiers, expected.blade_modifiers, "{ctx}: blade");
    assert_eq!(actual.score_modifiers, expected.score_modifiers, "{ctx}: score");
    assert_eq!(actual.heart_modifiers, expected.heart_modifiers, "{ctx}: heart");
    assert_eq!(
        actual.need_heart_modifiers, expected.need_heart_modifiers,
        "{ctx}: need-heart"
    );
    assert_eq!(actual.cost_modifiers, expected.cost_modifiers, "{ctx}: cost");
    assert_eq!(
        actual.orientation_modifiers, expected.orientation_modifiers,
        "{ctx}: orientation"
    );
    assert_eq!(
        actual.p1_constant_total_score_bonus, expected.p1_constant_total_score_bonus,
        "{ctx}: p1 constant score bonus"
    );
    assert_eq!(
        actual.p2_constant_total_score_bonus, expected.p2_constant_total_score_bonus,
        "{ctx}: p2 constant score bonus"
    );
}

fn random_color(rng: &mut Lcg) -> HeartColor {
    [HeartColor::Heart01, HeartColor::Heart02, HeartColor::Heart04, HeartColor::BAll]
        [rng.below(4)]
}

fn random_delta(rng: &mut Lcg) -> i16 {
    rng.below(7) as i16 - 3
}

/// One random GameModifiers mutation over the public helper surface
/// (blade/score/heart/need-heart/orientation/cost + constant score
/// bonuses + clear-all-for-card) plus direct map writes.
fn apply_random_mods_op(mods: &mut GameModifiers, rng: &mut Lcg, next_id: &mut i16) {
    let cid = 4100 + rng.below(8) as i16;
    match rng.below(13) {
        0 => mods.add_blade_modifier(cid, random_delta(rng)),
        1 => mods.remove_blade_modifier(cid, random_delta(rng)),
        2 => {
            if rng.below(2) == 0 {
                mods.set_blade_modifier(cid, random_delta(rng));
            } else {
                mods.clear_blade_set_modifier(cid);
            }
        }
        3 => mods.add_score_modifier(cid, random_delta(rng)),
        4 => mods.remove_score_modifier(cid, random_delta(rng)),
        5 => {
            if rng.below(2) == 0 {
                mods.set_score_modifier(cid, random_delta(rng));
            } else {
                mods.clear_score_set_modifier(cid);
            }
        }
        6 => {
            let color = random_color(rng);
            mods.add_heart_modifier(cid, color, random_delta(rng));
        }
        7 => {
            let color = random_color(rng);
            mods.remove_heart_modifier(cid, color, random_delta(rng));
        }
        8 => {
            let color = random_color(rng);
            if rng.below(2) == 0 {
                mods.add_need_heart_modifier(cid, color, random_delta(rng));
            } else {
                mods.set_need_heart_modifier(cid, color, random_delta(rng));
            }
        }
        9 => {
            let orientation = if rng.below(2) == 0 { "wait" } else { "active" };
            mods.add_orientation_modifier(cid, orientation);
        }
        10 => match rng.below(3) {
            0 => mods.add_cost_modifier(cid, random_delta(rng)),
            1 => mods.remove_cost_modifier(cid, random_delta(rng)),
            _ => mods.set_cost_modifier(cid, random_delta(rng)),
        },
        11 => {
            // Direct map writes (recalc internals poke these too).
            if rng.below(2) == 0 {
                mods.blade_modifiers.insert(
                    cid,
                    ModifierEntry {
                        additive: random_delta(rng),
                        set: random_delta(rng),
                    },
                );
            } else {
                mods.score_modifiers.remove(&cid);
            }
            *next_id += 1;
            let _ = next_id;
        }
        _ => {
            if rng.below(2) == 0 {
                mods.set_constant_total_score_bonuses(random_delta(rng), random_delta(rng));
            } else {
                mods.add_constant_total_score_bonus(rng.below(2) == 0, random_delta(rng));
            }
        }
    }
}

#[test]
fn game_modifiers_journal_random_walk_restores_every_mark() {
    let mut mods = GameModifiers::default();
    mods.add_blade_modifier(4100, 2);
    mods.add_score_modifier(4101, 3);
    mods.add_heart_modifier(4102, HeartColor::Heart04, 1);
    let mut journal = GameModifiersUndo::new();
    let mut marks: Vec<(usize, GameModifiers)> = Vec::new();
    let mut rng = Lcg(0x171C_4421_0DA5_1F03);
    let mut next_id = 4200i16;

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_mods_op(&mut mods, &mut rng, &mut next_id),
            6 => {
                let mark = journal.checkpoint(&mods);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, mods.clone()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut mods, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_mods_eq(&mods, &expected, &format!("step {step} rollback_to({mark})"));
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut mods), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_mods_eq(&mods, &expected, &format!("step {step} undo"));
                }
            }
            _ => {
                let before = mods.clone();
                assert!(
                    !journal.rollback_to(&mut mods, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_mods_eq(&mods, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut mods, *mark));
        assert_mods_eq(&mods, expected, "final rollback to first mark");
    }
}

#[test]
fn game_modifiers_journal_inside_game_state_restores_only_the_mods() {
    let p1 = Player::new("p1".into(), "Player 1".into(), true);
    let p2 = Player::new("p2".into(), "Player 2".into(), false);
    let mut gs = GameState::new(p1, p2, rabuka_engine::Arc::new(CardDatabase::default()));
    gs.mods.add_blade_modifier(4301, 2);
    gs.mods.add_score_modifier(4302, 5);
    gs.player1.hand.add_card(4401);
    let hand_before = gs.player1.hand.clone();
    gs.turn_number = 4;

    let mut journal = GameModifiersUndo::new();
    let mark = journal.checkpoint(&gs.mods);
    let expected = gs.mods.clone();

    // Simulate a search branch applying constant-style mods in place.
    gs.mods.add_blade_modifier(4301, 3);
    gs.mods.set_constant_total_score_bonuses(7, 0);
    gs.mods.add_orientation_modifier(4302, "wait");
    gs.mods.set_heart_color_multiplier(4301, HeartColor::Heart04);
    assert!(
        journal.rollback_to(&mut gs.mods, mark),
        "game-state rollback"
    );
    assert_mods_eq(&gs.mods, &expected, "game-state rollback");
    assert_eq!(
        gs.mods.heart_color_multiplier,
        expected.heart_color_multiplier,
        "heart colour multipliers restored too"
    );
    assert_hand_eq(&gs.player1.hand, &hand_before, "hand untouched");
    assert_eq!(gs.turn_number, 4, "turn counter untouched");
}

// ── Movement logs (D142): truncation journal over GameState logs ─────

struct LogSnapshot {
    turn: Vec<MovementEvent>,
    batch: Vec<MovementEvent>,
    position: Vec<PositionChangeEvent>,
    counter: u16,
    typed: Option<Vec<MovedCard>>,
    from_zone: Option<String>,
    publicly_seen: [Vec<i16>; 2],
    recently_appeared: Vec<i16>,
}

fn snapshot_logs(gs: &GameState) -> LogSnapshot {
    LogSnapshot {
        turn: gs.turn_movements.iter().cloned().collect(),
        batch: gs.batch_movements.iter().cloned().collect(),
        position: gs.position_change_events.iter().cloned().collect(),
        counter: gs.movement_event_counter,
        typed: gs
            .recently_moved_typed()
            .map(|v| v.iter().copied().collect()),
        from_zone: gs.recently_moved_from_zone.clone(),
        publicly_seen: [
            gs.publicly_seen_hand_cards_for(0).to_vec(),
            gs.publicly_seen_hand_cards_for(1).to_vec(),
        ],
        recently_appeared: gs.recently_appeared_cards.iter().copied().collect(),
    }
}

fn assert_events_eq(actual: &[MovementEvent], expected: &[MovementEvent], ctx: &str) {
    assert_eq!(actual.len(), expected.len(), "{ctx}: len");
    for (i, (x, y)) in actual.iter().zip(expected).enumerate() {
        assert_eq!(x.moved_card_id, y.moved_card_id, "{ctx}[{i}] card");
        assert_eq!(x.source_zone, y.source_zone, "{ctx}[{i}] source");
        assert_eq!(x.dest_zone, y.dest_zone, "{ctx}[{i}] dest");
        assert_eq!(x.owner_seat, y.owner_seat, "{ctx}[{i}] owner");
        assert_eq!(x.cause_card_id, y.cause_card_id, "{ctx}[{i}] cause card");
        assert_eq!(&*x.cause_player_id, &*y.cause_player_id, "{ctx}[{i}] cause player");
        assert_eq!(x.effect_only, y.effect_only, "{ctx}[{i}] effect_only");
        assert_eq!(x.timestamp, y.timestamp, "{ctx}[{i}] timestamp");
    }
}

fn assert_position_events_eq(
    actual: &[PositionChangeEvent],
    expected: &[PositionChangeEvent],
    ctx: &str,
) {
    assert_eq!(actual.len(), expected.len(), "{ctx}: len");
    for (i, (x, y)) in actual.iter().zip(expected).enumerate() {
        assert_eq!(x.moved_card_id, y.moved_card_id, "{ctx}[{i}] card");
        assert_eq!(x.old_position, y.old_position, "{ctx}[{i}] old pos");
        assert_eq!(x.new_position, y.new_position, "{ctx}[{i}] new pos");
        assert_eq!(x.cause_card_id, y.cause_card_id, "{ctx}[{i}] cause card");
        assert_eq!(&*x.cause_player_id, &*y.cause_player_id, "{ctx}[{i}] cause player");
        assert_eq!(x.effect_only, y.effect_only, "{ctx}[{i}] effect_only");
    }
}

fn assert_logs_eq(gs: &GameState, expected: &LogSnapshot, ctx: &str) {
    assert_events_eq(&gs.turn_movements, &expected.turn, &format!("{ctx} turn"));
    assert_events_eq(&gs.batch_movements, &expected.batch, &format!("{ctx} batch"));
    assert_position_events_eq(
        &gs.position_change_events,
        &expected.position,
        &format!("{ctx} position"),
    );
    assert_eq!(gs.movement_event_counter, expected.counter, "{ctx}: counter");
    let typed_now: Option<Vec<MovedCard>> =
        gs.recently_moved_typed().map(|v| v.iter().copied().collect());
    assert_eq!(typed_now, expected.typed, "{ctx}: typed batch");
    assert_eq!(gs.recently_moved_from_zone, expected.from_zone, "{ctx}: from_zone");
    assert_eq!(
        gs.publicly_seen_hand_cards_for(0),
        expected.publicly_seen[0].as_slice(),
        "{ctx}: publicly seen seat 0"
    );
    assert_eq!(
        gs.publicly_seen_hand_cards_for(1),
        expected.publicly_seen[1].as_slice(),
        "{ctx}: publicly seen seat 1"
    );
    assert_eq!(
        gs.recently_appeared_cards.iter().copied().collect::<Vec<_>>(),
        expected.recently_appeared,
        "{ctx}: recently appeared"
    );
}

fn seeded_log_state() -> GameState {
    let p1 = Player::new("p1".into(), "Player 1".into(), true);
    let p2 = Player::new("p2".into(), "Player 2".into(), false);
    let mut gs = GameState::new(p1, p2, rabuka_engine::Arc::new(CardDatabase::default()));
    for id in 5001..5005 {
        gs.player1.waitroom.add_card(id);
    }
    for id in 5101..5103 {
        gs.player2.hand.add_card(id);
    }
    gs.player1.hand.add_card(5201);
    gs.push_movement_event(5001, "waitroom", "hand", None, "p1", true);
    gs.push_movement_event(5101, "hand", "waitroom", Some(5201), "p2", false);
    gs
}

/// One random movement-log mutation over the real surfaces
/// (`push_movement_event[_typed]`, `set_recently_moved_batch`,
/// clear-effect-tracking) plus direct log writes.
fn apply_random_log_op(gs: &mut GameState, rng: &mut Lcg, next_id: &mut i16) {
    const ZONES: [&str; 6] = ["hand", "stage", "waitroom", "deck", "success_live_card_zone", "live_card_zone"];
    match rng.below(10) {
        0 | 1 => {
            *next_id += 1;
            let src = ZONES[rng.below(ZONES.len())];
            let dst = ZONES[rng.below(ZONES.len())];
            let cause_pid = ["p1", "p2", ""][rng.below(3)];
            gs.push_movement_event(*next_id, src, dst, None, cause_pid, rng.below(2) == 0);
        }
        2 => {
            *next_id += 1;
            let src = [ZoneId::Waitroom, ZoneId::Hand, ZoneId::Stage][rng.below(3)];
            let dst = [ZoneId::Hand, ZoneId::Waitroom, ZoneId::Stage][rng.below(3)];
            gs.push_movement_event_typed(*next_id, src, dst, Some(5201), "p1", true);
        }
        3 => {
            let mut ids = gs.recently_moved_cards().unwrap_or_default();
            *next_id += 1;
            ids.push(*next_id);
            let from = ["hand", "waitroom", "stage"][rng.below(3)];
            gs.set_recently_moved_batch(ids, Some(from));
        }
        4 => {
            *next_id += 1;
            gs.turn_movements.push(MovementEvent {
                moved_card_id: *next_id,
                source_zone: ZoneId::Hand,
                dest_zone: ZoneId::Waitroom,
                owner_seat: Some(0),
                cause_card_id: None,
                cause_player_id: "p1".into(),
                effect_only: true,
                timestamp: gs.movement_event_counter,
            });
        }
        5 => {
            *next_id += 1;
            gs.batch_movements.push(MovementEvent {
                moved_card_id: *next_id,
                source_zone: ZoneId::Stage,
                dest_zone: ZoneId::Hand,
                owner_seat: Some(1),
                cause_card_id: Some(5201),
                cause_player_id: "p2".into(),
                effect_only: false,
                timestamp: gs.movement_event_counter,
            });
        }
        6 => {
            *next_id += 1;
            gs.position_change_events.push(PositionChangeEvent {
                moved_card_id: *next_id,
                old_position: rng.below(3) as u8,
                new_position: rng.below(3) as u8,
                cause_card_id: None,
                cause_player_id: "p1".into(),
                effect_only: true,
            });
        }
        7 => {
            *next_id += 1;
            gs.recently_appeared_cards.push(*next_id);
        }
        8 => {
            // Batch turnover (also clears last-cost tracking in mods,
            // which this journal deliberately does not cover).
            gs.clear_effect_tracking();
        }
        _ => {
            gs.movement_event_counter =
                gs.movement_event_counter.wrapping_add(rng.below(5) as u16);
        }
    }
}

/// Whether a mark snapshot is currently reachable — the journal's
/// guard condition mirrored test-side: all log lengths still at
/// least the marked lengths AND each marked prefix still ends with
/// the mark-time event (timestamp fingerprint; position events by
/// identity tuple), so a clear+regrow reads as unreachable.
fn mark_reachable(gs: &GameState, snap: &LogSnapshot) -> bool {
    if gs.turn_movements.len() < snap.turn.len()
        || gs.batch_movements.len() < snap.batch.len()
        || gs.position_change_events.len() < snap.position.len()
    {
        return false;
    }
    if let (Some(first), Some(last)) = (snap.turn.first(), snap.turn.last()) {
        let head = &gs.turn_movements[0];
        let tail = &gs.turn_movements[snap.turn.len() - 1];
        if (head.moved_card_id, head.timestamp) != (first.moved_card_id, first.timestamp)
            || (tail.moved_card_id, tail.timestamp) != (last.moved_card_id, last.timestamp)
        {
            return false;
        }
    }
    if let (Some(first), Some(last)) = (snap.batch.first(), snap.batch.last()) {
        let head = &gs.batch_movements[0];
        let tail = &gs.batch_movements[snap.batch.len() - 1];
        if (head.moved_card_id, head.timestamp) != (first.moved_card_id, first.timestamp)
            || (tail.moved_card_id, tail.timestamp) != (last.moved_card_id, last.timestamp)
        {
            return false;
        }
    }
    if let (Some(first), Some(last)) = (snap.position.first(), snap.position.last()) {
        let head = &gs.position_change_events[0];
        let tail = &gs.position_change_events[snap.position.len() - 1];
        if (head.moved_card_id, head.old_position, head.new_position, head.cause_card_id)
            != (first.moved_card_id, first.old_position, first.new_position, first.cause_card_id)
            || (tail.moved_card_id, tail.old_position, tail.new_position, tail.cause_card_id)
                != (last.moved_card_id, last.old_position, last.new_position, last.cause_card_id)
        {
            return false;
        }
    }
    true
}

#[test]
fn movement_log_journal_random_walk_restores_every_mark() {
    let mut gs = seeded_log_state();
    let mut journal = MovementLogUndo::new();
    let mut marks: Vec<(usize, LogSnapshot)> = Vec::new();
    let mut rng = Lcg(0x27D4_EB2F_1656_67BA);
    let mut next_id = 5300i16;

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_log_op(&mut gs, &mut rng, &mut next_id),
            6 => {
                let mark = journal.checkpoint(&gs);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, snapshot_logs(&gs)));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = (&marks[pick].0, &marks[pick].1);
                    let mark = *mark;
                    let reachable = mark_reachable(&gs, expected);
                    let before = snapshot_logs(&gs);
                    let ok = journal.rollback_to(&mut gs, mark);
                    assert_eq!(ok, reachable, "step {step}: rollback reachability");
                    if reachable {
                        assert_logs_eq(&gs, expected, &format!("step {step} rollback_to({mark})"));
                        let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                        marks.truncate(pos + 1);
                    } else {
                        assert_logs_eq(&gs, &before, &format!("step {step} refused rollback"));
                    }
                }
            }
            8 => {
                let had = !marks.is_empty();
                let reachable = had && mark_reachable(&gs, &marks.last().unwrap().1);
                let before = snapshot_logs(&gs);
                assert_eq!(journal.undo(&mut gs), reachable, "step {step}");
                if reachable {
                    let (_, expected) = marks.pop().unwrap();
                    assert_logs_eq(&gs, &expected, &format!("step {step} undo"));
                } else {
                    assert_logs_eq(&gs, &before, &format!("step {step} refused undo"));
                }
            }
            _ => {
                let before = snapshot_logs(&gs);
                assert!(
                    !journal.rollback_to(&mut gs, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_logs_eq(&gs, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        if mark_reachable(&gs, expected) {
            assert!(journal.rollback_to(&mut gs, *mark));
            assert_logs_eq(&gs, expected, "final rollback to first mark");
        }
    }
}

/// The length guard: after a log clear, older marks refuse cleanly
/// (nothing changes, mark retained), while a fresh checkpoint at the
/// cleared state rolls back normally.
#[test]
fn movement_log_journal_refuses_rollback_after_log_clear() {
    let mut gs = seeded_log_state();
    let mut journal = MovementLogUndo::new();
    let mark = journal.checkpoint(&gs);
    gs.push_movement_event(5999, "waitroom", "hand", None, "p1", true);

    gs.turn_movements.clear();
    gs.batch_movements.clear();
    gs.position_change_events.clear();
    let cleared = snapshot_logs(&gs);
    assert!(
        !journal.rollback_to(&mut gs, mark),
        "pre-clear mark must refuse after logs were cleared below it"
    );
    assert_logs_eq(&gs, &cleared, "refused rollback changes nothing");
    assert_eq!(journal.depth(), 1, "mark retained after refusal");

    let mark2 = journal.checkpoint(&gs);
    let cleared_expected = snapshot_logs(&gs);
    gs.push_movement_event(5998, "stage", "waitroom", None, "p2", false);
    assert!(journal.rollback_to(&mut gs, mark2));
    assert_logs_eq(&gs, &cleared_expected, "fresh mark at cleared state rolls back");
}

#[test]
fn movement_log_journal_inside_game_state_restores_only_the_logs() {
    let mut gs = seeded_log_state();
    gs.turn_number = 3;
    let hand_before = gs.player1.hand.clone();

    let mut journal = MovementLogUndo::new();
    let mark = journal.checkpoint(&gs);
    let expected = snapshot_logs(&gs);

    // Simulate a search branch recording movements in place.
    gs.push_movement_event(6999, "waitroom", "hand", None, "p1", true);
    gs.push_movement_event(6998, "hand", "waitroom", Some(5201), "p1", false);
    gs.set_recently_moved_batch(
        gs.recently_moved_cards().unwrap_or_default(),
        Some("waitroom"),
    );
    assert!(
        journal.rollback_to(&mut gs, mark),
        "game-state rollback"
    );
    assert_logs_eq(&gs, &expected, "game-state rollback");
    assert_hand_eq(&gs.player1.hand, &hand_before, "hand untouched");
    assert_eq!(gs.turn_number, 3, "turn counter untouched");
}

// ── AbilityQueue (D143): snapshot journal over queue+choice state ────

fn make_queue_entry(tag: i16) -> AbilityQueueEntry {
    AbilityQueueEntry {
        card_no: format!("TEST-{tag}").into(),
        player_id: "p1".into(),
        ability: rabuka_engine::Arc::new(Ability::default()),
        ability_index: tag.rem_euclid(3) as usize,
        card_id: Some(tag),
        trigger_type: AbilityTrigger::Auto,
        completed: false,
        cost_paid: false,
        cost_waived: false,
        cost_paid_index: 0,
        choice_card_no: None,
        conditional_choice: None,
        effect_started: false,
        use_limit_recorded: false,
        optional_cost_result: None,
        optional_moves_all_moved: None,
        choice_player_id: None,
        trigger_moved_cards: None,
        trigger_moved_typed: None,
        trigger_appeared_cards: Default::default(),
        snapshot_movements: Default::default(),
        pending_actions: Vec::new(),
        resolver: None,
        triggering_member_id: None,
        choice_effect_text: None,
        choice_repeats_remaining: 0,
        condition_cache: Default::default(),
    }
}

fn sample_choice() -> Choice {
    Choice::SelectPosition {
        position: "center".into(),
        description: "pick a position".into(),
        description_en: None,
        description_ja: None,
        allow_skip: true,
    }
}

/// Whole-queue equality via Debug: AbilityQueue has no PartialEq, and
/// Debug prints every field (entries, state incl. waiting choice,
/// indices, constant-context stack) — the strictest cheap equality.
fn assert_queue_eq(actual: &AbilityQueue, expected: &AbilityQueue, ctx: &str) {
    assert_eq!(format!("{actual:?}"), format!("{expected:?}"), "{ctx}: queue");
}

/// One random queue mutation over the real API surface.
fn apply_random_queue_op(queue: &mut AbilityQueue, rng: &mut Lcg, next_tag: &mut i16) {
    match rng.below(11) {
        0 => {
            *next_tag += 1;
            queue.enqueue(make_queue_entry(*next_tag));
        }
        1 => {
            queue.start_next();
        }
        2 => queue.pause_for_choice(sample_choice()),
        3 => {
            queue.take_waiting_choice();
        }
        4 => queue.restore_waiting_choice(sample_choice()),
        5 => {
            if let Some(entry) = queue.current_entry_mut() {
                match rng.below(4) {
                    0 => entry.completed = true,
                    1 => entry.effect_started = true,
                    2 => entry.optional_cost_result = Some(rng.below(2) == 0),
                    _ => entry.choice_repeats_remaining = rng.below(3) as u8,
                }
            }
        }
        6 => {
            if rng.below(2) == 0 {
                queue.mark_cost_paid();
            } else {
                queue.mark_last_cost_waived();
            }
        }
        7 => {
            queue.state = match rng.below(4) {
                0 => QueueState::Idle,
                1 => QueueState::WaitingForAutoAbilityChoice {
                    choice: Some(sample_choice()),
                },
                2 => QueueState::WaitingForAutoAbilityChoice { choice: None },
                _ => QueueState::PayingCost { entry_index: 0 },
            };
        }
        8 => {
            queue.snapshot_requested = !queue.snapshot_requested;
        }
        9 => {
            if rng.below(2) == 0 {
                queue.push_constant_context("p1".into());
            } else {
                queue.pop_constant_context();
            }
        }
        _ => queue.clear(),
    }
}

#[test]
fn ability_queue_journal_random_walk_restores_every_mark() {
    let mut queue = AbilityQueue::new();
    queue.enqueue(make_queue_entry(7001));
    queue.enqueue(make_queue_entry(7002));
    let mut journal = AbilityQueueUndo::new();
    let mut marks: Vec<(usize, AbilityQueue)> = Vec::new();
    let mut rng = Lcg(0x1435_7A9E_2C8D_91B6);
    let mut next_tag = 7100i16;

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_queue_op(&mut queue, &mut rng, &mut next_tag),
            6 => {
                let mark = journal.checkpoint(&queue);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, queue.clone()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut queue, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_queue_eq(
                        &queue,
                        &expected,
                        &format!("step {step} rollback_to({mark})"),
                    );
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut queue), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_queue_eq(&queue, &expected, &format!("step {step} undo"));
                }
            }
            _ => {
                let before = queue.clone();
                assert!(
                    !journal.rollback_to(&mut queue, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_queue_eq(&queue, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut queue, *mark));
        assert_queue_eq(&queue, expected, "final rollback to first mark");
    }
}

#[test]
fn ability_queue_journal_inside_game_state_restores_pending_choice() {
    let p1 = Player::new("p1".into(), "Player 1".into(), true);
    let p2 = Player::new("p2".into(), "Player 2".into(), false);
    let mut gs = GameState::new(p1, p2, rabuka_engine::Arc::new(CardDatabase::default()));
    gs.player1.hand.add_card(8001);
    let hand_before = gs.player1.hand.clone();
    assert!(gs.get_pending_choice().is_none(), "precondition: no prompt parked");

    let mut journal = AbilityQueueUndo::new();
    let mark = journal.checkpoint(&gs.ability_queue);
    let expected = gs.ability_queue.clone();

    // Simulate a search branch: enqueue, start, pause on a prompt.
    gs.ability_queue.enqueue(make_queue_entry(8002));
    assert!(gs.ability_queue.start_next(), "entry starts paying cost");
    gs.ability_queue.pause_for_choice(sample_choice());
    assert!(
        gs.get_pending_choice().is_some(),
        "precondition: branch parked a pending choice"
    );

    assert!(
        journal.rollback_to(&mut gs.ability_queue, mark),
        "game-state rollback"
    );
    assert_queue_eq(&gs.ability_queue, &expected, "game-state rollback");
    assert!(
        gs.get_pending_choice().is_none(),
        "pending choice rolled back with the queue"
    );
    assert_hand_eq(&gs.player1.hand, &hand_before, "hand untouched");
}

// ── Pending loop protocol (D144): ZoneUndo over the Option field ─────

fn assert_protocol_eq(
    actual: &Option<PermanentLoopProtocol>,
    expected: &Option<PermanentLoopProtocol>,
    ctx: &str,
) {
    assert_eq!(
        format!("{actual:?}"),
        format!("{expected:?}"),
        "{ctx}: pending loop protocol"
    );
}

/// One random loop-protocol mutation: direct field assignment plus
/// the real writers (`record_action_boundary` repetition detection,
/// `resolve_loop_protocol`, `reset_loop_detection`).
fn apply_random_protocol_op(gs: &mut GameState, rng: &mut Lcg) {
    match rng.below(6) {
        0 => {
            gs.pending_loop_protocol = Some(PermanentLoopProtocol {
                choice: sample_choice(),
            });
        }
        1 => {
            gs.pending_loop_protocol = None;
        }
        2 => {
            let action = [ActionType::Pass, ActionType::PlayMemberToStage, ActionType::UseAbility]
                [rng.below(3)];
            gs.record_action_boundary(action);
        }
        3 => {
            let action = [ActionType::Pass, ActionType::PlayMemberToStage, ActionType::UseAbility]
                [rng.below(3)];
            gs.record_action_boundary(action);
        }
        4 => {
            gs.resolve_loop_protocol(rng.below(2) == 0);
        }
        _ => {
            gs.reset_loop_detection();
        }
    }
}

#[test]
fn loop_protocol_journal_random_walk_restores_every_mark() {
    let mut gs = seeded_log_state();
    let mut journal = LoopProtocolUndo::new();
    let mut marks: Vec<(usize, Option<PermanentLoopProtocol>)> = Vec::new();
    let mut rng = Lcg(0x7F4A_7C15_9E37_79B9);

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_protocol_op(&mut gs, &mut rng),
            6 => {
                let mark = journal.checkpoint(&gs.pending_loop_protocol);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, gs.pending_loop_protocol.clone()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut gs.pending_loop_protocol, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_protocol_eq(
                        &gs.pending_loop_protocol,
                        &expected,
                        &format!("step {step} rollback_to({mark})"),
                    );
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut gs.pending_loop_protocol), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_protocol_eq(
                        &gs.pending_loop_protocol,
                        &expected,
                        &format!("step {step} undo"),
                    );
                }
            }
            _ => {
                let before = gs.pending_loop_protocol.clone();
                assert!(
                    !journal.rollback_to(&mut gs.pending_loop_protocol, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_protocol_eq(
                    &gs.pending_loop_protocol,
                    &before,
                    &format!("step {step} bogus mark"),
                );
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut gs.pending_loop_protocol, *mark));
        assert_protocol_eq(&gs.pending_loop_protocol, expected, "final rollback to first mark");
    }
}

#[test]
fn loop_protocol_journal_inside_game_state_restores_pending_choice() {
    let mut gs = seeded_log_state();
    let hand_before = gs.player1.hand.clone();
    assert!(
        gs.get_pending_choice().is_none(),
        "precondition: no prompt parked"
    );

    let mut journal = LoopProtocolUndo::new();
    let mark = journal.checkpoint(&gs.pending_loop_protocol);
    let expected = gs.pending_loop_protocol.clone();

    // Real writer path: the same action at the same state hash three
    // times arms the Rule 12-1 prompt.
    gs.record_action_boundary(ActionType::Pass);
    gs.record_action_boundary(ActionType::Pass);
    gs.record_action_boundary(ActionType::Pass);
    assert!(
        gs.pending_loop_protocol.is_some(),
        "precondition: repetition armed the loop protocol"
    );
    assert!(
        gs.get_pending_choice().is_some(),
        "precondition: loop prompt is the pending choice"
    );

    assert!(
        journal.rollback_to(&mut gs.pending_loop_protocol, mark),
        "game-state rollback"
    );
    assert_protocol_eq(&gs.pending_loop_protocol, &expected, "game-state rollback");
    assert!(
        gs.get_pending_choice().is_none(),
        "loop prompt rolled back with the protocol field"
    );
    assert_hand_eq(&gs.player1.hand, &hand_before, "hand untouched");
}

// ── Activating / loop state (D145): GameState-level snapshot journal ──

#[derive(Clone)]
struct ActivatingSnapshot {
    activating_card: Option<i16>,
    activating_ability_index: Option<usize>,
    just_completed_ability_key: Option<u32>,
    just_completed_moved: Vec<i16>,
    this_batch_triggered: Vec<u32>,
    loop_detected: bool,
    loop_last_action: Option<ActionType>,
    history: Vec<u64>,
}

fn snapshot_activating(gs: &GameState) -> ActivatingSnapshot {
    ActivatingSnapshot {
        activating_card: gs.activating_card,
        activating_ability_index: gs.activating_ability_index,
        just_completed_ability_key: gs.just_completed_ability_key,
        just_completed_moved: gs.just_completed_moved.iter().copied().collect(),
        this_batch_triggered: gs
            .this_batch_triggered_ability_ids
            .iter()
            .copied()
            .collect(),
        loop_detected: gs.loop_detected,
        loop_last_action: gs.loop_last_action,
        history: gs.game_state_history.clone(),
    }
}

fn assert_activating_eq(gs: &GameState, expected: &ActivatingSnapshot, ctx: &str) {
    assert_eq!(gs.activating_card, expected.activating_card, "{ctx}: activating card");
    assert_eq!(
        gs.activating_ability_index, expected.activating_ability_index,
        "{ctx}: activating ability index"
    );
    assert_eq!(
        gs.just_completed_ability_key, expected.just_completed_ability_key,
        "{ctx}: just completed key"
    );
    assert_eq!(
        gs.just_completed_moved.iter().copied().collect::<Vec<_>>(),
        expected.just_completed_moved,
        "{ctx}: just completed moved"
    );
    assert_eq!(
        gs.this_batch_triggered_ability_ids
            .iter()
            .copied()
            .collect::<Vec<_>>(),
        expected.this_batch_triggered,
        "{ctx}: this-batch triggered ids"
    );
    assert_eq!(gs.loop_detected, expected.loop_detected, "{ctx}: loop detected");
    assert_eq!(gs.loop_last_action, expected.loop_last_action, "{ctx}: loop last action");
    assert_eq!(gs.game_state_history, expected.history, "{ctx}: state history");
}

/// One random activating/loop mutation: direct field writes plus the
/// real loop-protocol writers (`record_action_boundary`,
/// `resolve_loop_protocol`, `reset_loop_detection`).
fn apply_random_activating_op(gs: &mut GameState, rng: &mut Lcg, next_id: &mut i16) {
    match rng.below(11) {
        0 => {
            *next_id += 1;
            gs.activating_card = Some(*next_id);
        }
        1 => {
            gs.activating_card = None;
        }
        2 => {
            gs.activating_ability_index =
                if rng.below(2) == 0 { Some(rng.below(5)) } else { None };
        }
        3 => {
            *next_id += 1;
            gs.just_completed_ability_key =
                if rng.below(2) == 0 {
                    Some((*next_id as u32) << 16 | rng.below(4) as u32)
                } else {
                    None
                };
        }
        4 => {
            *next_id += 1;
            gs.just_completed_moved.push(*next_id);
        }
        5 => {
            *next_id += 1;
            gs.this_batch_triggered_ability_ids
                .push((*next_id as u32) << 16 | rng.below(4) as u32);
        }
        6 | 7 => {
            let action = [ActionType::Pass, ActionType::PlayMemberToStage, ActionType::UseAbility]
                [rng.below(3)];
            gs.record_action_boundary(action);
        }
        8 => {
            gs.resolve_loop_protocol(rng.below(2) == 0);
        }
        9 => {
            gs.reset_loop_detection();
        }
        _ => {
            if rng.below(2) == 0 {
                gs.game_state_history.push(rng.below(1_000_000) as u64);
            } else {
                gs.game_state_history.clear();
            }
        }
    }
}

#[test]
fn activating_state_journal_random_walk_restores_every_mark() {
    let mut gs = seeded_log_state();
    gs.activating_card = Some(9501);
    gs.activating_ability_index = Some(1);
    let mut journal = ActivatingStateUndo::new();
    let mut marks: Vec<(usize, ActivatingSnapshot)> = Vec::new();
    let mut rng = Lcg(0x51A7_3F9E_2C8D_91B6);
    let mut next_id = 9600i16;

    for step in 0..4000 {
        match rng.below(10) {
            0..=5 => apply_random_activating_op(&mut gs, &mut rng, &mut next_id),
            6 => {
                let mark = journal.checkpoint(&gs);
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, snapshot_activating(&gs)));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected) = marks[pick].clone();
                    assert!(
                        journal.rollback_to(&mut gs, mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_activating_eq(
                        &gs,
                        &expected,
                        &format!("step {step} rollback_to({mark})"),
                    );
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(&mut gs), had, "step {step}");
                if had {
                    let (_, expected) = marks.pop().unwrap();
                    assert_activating_eq(&gs, &expected, &format!("step {step} undo"));
                }
            }
            _ => {
                let before = snapshot_activating(&gs);
                assert!(
                    !journal.rollback_to(&mut gs, journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_activating_eq(&gs, &before, &format!("step {step} bogus mark"));
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected)) = marks.first() {
        assert!(journal.rollback_to(&mut gs, *mark));
        assert_activating_eq(&gs, expected, "final rollback to first mark");
    }
}

#[test]
fn activating_state_journal_inside_game_state_restores_only_activating_fields() {
    let mut gs = seeded_log_state();
    gs.activating_card = Some(9701);
    gs.activating_ability_index = Some(2);
    let hand_before = gs.player1.hand.clone();

    let mut journal = ActivatingStateUndo::new();
    let mark = journal.checkpoint(&gs);
    let expected = snapshot_activating(&gs);
    assert!(!expected.loop_detected, "precondition: no loop detected yet");

    // Real writer path: same action ×3 arms detection (+ protocol,
    // which is the D144 journal's field, intentionally untouched here).
    gs.record_action_boundary(ActionType::Pass);
    gs.record_action_boundary(ActionType::Pass);
    gs.record_action_boundary(ActionType::Pass);
    assert!(gs.loop_detected, "precondition: repetition detected");
    gs.activating_card = None;
    gs.activating_ability_index = None;

    assert!(journal.rollback_to(&mut gs, mark), "game-state rollback");
    assert_activating_eq(&gs, &expected, "game-state rollback");
    assert_hand_eq(&gs.player1.hand, &hand_before, "hand untouched");
    assert!(
        gs.pending_loop_protocol.is_some(),
        "scope pin: loop-protocol field belongs to LoopProtocolUndo (D144), \
         not journalled here"
    );
}

// ── RNG stream (D146): checkpoint/restore journal over crate::rng ────

fn draw_seq(n: usize) -> Vec<usize> {
    (0..n).map(|_| rabuka_engine::rng::rand_range(1_000_000)).collect()
}

#[test]
fn rng_journal_random_walk_restores_every_mark() {
    rabuka_engine::rng::seed(12345);
    let mut journal = RngUndo::new();
    // Mirror stack: stream states captured independently via checkpoint().
    let mut marks: Vec<(usize, u32)> = Vec::new();
    let mut rng = Lcg(0x2545_F491_4F6C_DD1D);
    let mut scratch: Vec<i16> = (0..8).collect();

    for step in 0..4000 {
        match rng.below(10) {
            0 => {
                rabuka_engine::rng::rand_range(1000);
            }
            1 => {
                rabuka_engine::rng::shuffle_slice(&mut scratch);
            }
            2 => {
                rabuka_engine::rng::seed(rng.below(1_000_000) as u32 + 1);
            }
            3..=5 => {
                for _ in 0..rng.below(4) {
                    rabuka_engine::rng::rand_range(97);
                }
            }
            6 => {
                let mark = journal.checkpoint();
                assert_eq!(mark, journal.depth() - 1, "step {step}");
                marks.push((mark, rabuka_engine::rng::checkpoint()));
            }
            7 => {
                if !marks.is_empty() {
                    let pick = rng.below(marks.len());
                    let (mark, expected_state) = marks[pick];
                    assert!(
                        journal.rollback_to(mark),
                        "step {step}: rollback to live mark {mark}"
                    );
                    assert_eq!(
                        rabuka_engine::rng::checkpoint(),
                        expected_state,
                        "step {step} rollback_to({mark}): stream state"
                    );
                    let pos = marks.iter().position(|(m, _)| *m == mark).unwrap();
                    marks.truncate(pos + 1);
                }
            }
            8 => {
                let had = !marks.is_empty();
                assert_eq!(journal.undo(), had, "step {step}");
                if had {
                    let (_, expected_state) = marks.pop().unwrap();
                    assert_eq!(
                        rabuka_engine::rng::checkpoint(),
                        expected_state,
                        "step {step} undo: stream state"
                    );
                }
            }
            _ => {
                let before = rabuka_engine::rng::checkpoint();
                assert!(
                    !journal.rollback_to(journal.depth() + 5),
                    "step {step}: bogus mark must be refused"
                );
                assert_eq!(
                    rabuka_engine::rng::checkpoint(),
                    before,
                    "step {step} bogus mark: stream unchanged"
                );
            }
        }
        assert_eq!(journal.depth(), marks.len(), "step {step}: depth mirror");
    }

    if let Some((mark, expected_state)) = marks.first() {
        assert!(journal.rollback_to(*mark));
        assert_eq!(
            rabuka_engine::rng::checkpoint(),
            *expected_state,
            "final rollback to first mark"
        );
    }
}

/// The combined search-branch pattern the journals exist for: zone
/// mutation (shuffle consumes the stream) + RNG draws roll back
/// together, and replaying the branch reproduces the baseline
/// stream exactly.
#[test]
fn rng_journal_replays_shuffle_branch_deterministically() {
    let seeded_waitroom = || {
        let mut zone = Waitroom::new();
        for id in 701..709 {
            zone.add_card(id);
        }
        zone
    };

    rabuka_engine::rng::seed(777);
    let baseline = draw_seq(5);

    rabuka_engine::rng::seed(777);
    let mut zone = seeded_waitroom();
    let before = zone.clone();
    let mut zone_journal = WaitroomUndo::new();
    let zone_mark = zone_journal.checkpoint(&zone);
    let mut rng_journal = RngUndo::new();
    let rng_mark = rng_journal.checkpoint();

    zone.shuffle();
    let branch_draws = draw_seq(3);
    assert_ne!(branch_draws, baseline[..3].to_vec(), "branch consumed the stream");

    assert!(zone_journal.rollback_to(&mut zone, zone_mark));
    assert!(rng_journal.rollback_to(rng_mark));
    assert_waitroom_eq(&zone, &before, "shuffle order restored");
    assert_eq!(draw_seq(5), baseline, "stream replayed exactly after joint rollback");
}

// ============== GAMESTATE-LEVEL EQUIVALENCE (S3 Milestone 0, D161) ==============
//
// The per-area harnesses above prove each journal in isolation. This
// harness drives REAL legal action sequences on a staged game through
// EVERY journal at once: checkpoint-all → execute one generated action
// on the journaled state → rollback-all must reproduce the checkpoint
// state EXACTLY (full-state Debug minus the immutable card database —
// the omission detector for the misc snapshot field lists), and
// re-executing the same action on an untouched clone must land on the
// identical post-state (including RNG stream position). Sibling
// branches reuse the retained mark. The one designed refusal is
// MovementLogUndo's clear+regrow guard: a branch crossing a turn
// boundary clears `turn_movements`, so its mark stops applying — the
// harness asserts refusals happen only on turn change, then resyncs
// wholesale and resets the journal stacks (production search marks
// are within-turn by construction, cf. the D142 precondition).

/// Every journal area, checkpointed as one composite mark.
struct FullUndo {
    energy1: EnergyZoneUndo,
    energy2: EnergyZoneUndo,
    hand1: HandUndo,
    hand2: HandUndo,
    wait1: WaitroomUndo,
    wait2: WaitroomUndo,
    main_deck1: MainDeckUndo,
    main_deck2: MainDeckUndo,
    energy_deck1: EnergyDeckUndo,
    energy_deck2: EnergyDeckUndo,
    live1: LiveCardZoneUndo,
    live2: LiveCardZoneUndo,
    success1: SuccessLiveCardZoneUndo,
    success2: SuccessLiveCardZoneUndo,
    exclusion1: ExclusionZoneUndo,
    exclusion2: ExclusionZoneUndo,
    stage1: StageUndo,
    stage2: StageUndo,
    resolution: ResolutionZoneUndo,
    mods: GameModifiersUndo,
    queue: AbilityQueueUndo,
    loop_protocol: LoopProtocolUndo,
    movement: MovementLogUndo,
    activating: ActivatingStateUndo,
    player_misc: PlayerMiscUndo,
    gs_misc: GameStateMiscUndo,
    rng: RngUndo,
}

impl FullUndo {
    fn new() -> Self {
        Self {
            energy1: EnergyZoneUndo::new(),
            energy2: EnergyZoneUndo::new(),
            hand1: HandUndo::new(),
            hand2: HandUndo::new(),
            wait1: WaitroomUndo::new(),
            wait2: WaitroomUndo::new(),
            main_deck1: MainDeckUndo::new(),
            main_deck2: MainDeckUndo::new(),
            energy_deck1: EnergyDeckUndo::new(),
            energy_deck2: EnergyDeckUndo::new(),
            live1: LiveCardZoneUndo::new(),
            live2: LiveCardZoneUndo::new(),
            success1: SuccessLiveCardZoneUndo::new(),
            success2: SuccessLiveCardZoneUndo::new(),
            exclusion1: ExclusionZoneUndo::new(),
            exclusion2: ExclusionZoneUndo::new(),
            stage1: StageUndo::new(),
            stage2: StageUndo::new(),
            resolution: ResolutionZoneUndo::new(),
            mods: GameModifiersUndo::new(),
            queue: AbilityQueueUndo::new(),
            loop_protocol: LoopProtocolUndo::new(),
            movement: MovementLogUndo::new(),
            activating: ActivatingStateUndo::new(),
            player_misc: PlayerMiscUndo::new(),
            gs_misc: GameStateMiscUndo::new(),
            rng: RngUndo::new(),
        }
    }

    fn checkpoint_all(&mut self, gs: &GameState) -> usize {
        let mut marks = vec![
            self.energy1.checkpoint(&gs.player1.energy_zone),
            self.energy2.checkpoint(&gs.player2.energy_zone),
            self.hand1.checkpoint(&gs.player1.hand),
            self.hand2.checkpoint(&gs.player2.hand),
            self.wait1.checkpoint(&gs.player1.waitroom),
            self.wait2.checkpoint(&gs.player2.waitroom),
            self.main_deck1.checkpoint(&gs.player1.main_deck),
            self.main_deck2.checkpoint(&gs.player2.main_deck),
            self.energy_deck1.checkpoint(&gs.player1.energy_deck),
            self.energy_deck2.checkpoint(&gs.player2.energy_deck),
            self.live1.checkpoint(&gs.player1.live_card_zone),
            self.live2.checkpoint(&gs.player2.live_card_zone),
            self.success1.checkpoint(&gs.player1.success_live_card_zone),
            self.success2.checkpoint(&gs.player2.success_live_card_zone),
            self.exclusion1.checkpoint(&gs.player1.exclusion_zone),
            self.exclusion2.checkpoint(&gs.player2.exclusion_zone),
            self.stage1.checkpoint(&gs.player1.stage),
            self.stage2.checkpoint(&gs.player2.stage),
            self.resolution.checkpoint(&gs.resolution_zone),
            self.mods.checkpoint(&gs.mods),
            self.queue.checkpoint(&gs.ability_queue),
            self.loop_protocol.checkpoint(&gs.pending_loop_protocol),
            self.movement.checkpoint(gs),
            self.activating.checkpoint(gs),
            self.player_misc.checkpoint(gs),
            self.gs_misc.checkpoint(gs),
            self.rng.checkpoint(),
        ];
        let mark = marks.remove(0);
        assert!(
            marks.iter().all(|&m| m == mark),
            "composite marks diverged: {mark} vs {marks:?}"
        );
        mark
    }

    /// Roll back every area. RNG rewinds first (independent of state);
    /// the movement log rolls back next — its designed refusal
    /// (clear+regrow past the mark) aborts the composite with `false`
    /// before any other area is touched.
    fn rollback_all(&mut self, gs: &mut GameState, mark: usize) -> bool {
        assert!(self.rng.rollback_to(mark), "rng mark {mark} refused");
        if !self.movement.rollback_to(gs, mark) {
            return false;
        }
        let ok = [
            self.energy1.rollback_to(&mut gs.player1.energy_zone, mark),
            self.energy2.rollback_to(&mut gs.player2.energy_zone, mark),
            self.hand1.rollback_to(&mut gs.player1.hand, mark),
            self.hand2.rollback_to(&mut gs.player2.hand, mark),
            self.wait1.rollback_to(&mut gs.player1.waitroom, mark),
            self.wait2.rollback_to(&mut gs.player2.waitroom, mark),
            self.main_deck1.rollback_to(&mut gs.player1.main_deck, mark),
            self.main_deck2.rollback_to(&mut gs.player2.main_deck, mark),
            self.energy_deck1.rollback_to(&mut gs.player1.energy_deck, mark),
            self.energy_deck2.rollback_to(&mut gs.player2.energy_deck, mark),
            self.live1.rollback_to(&mut gs.player1.live_card_zone, mark),
            self.live2.rollback_to(&mut gs.player2.live_card_zone, mark),
            self.success1.rollback_to(&mut gs.player1.success_live_card_zone, mark),
            self.success2.rollback_to(&mut gs.player2.success_live_card_zone, mark),
            self.exclusion1.rollback_to(&mut gs.player1.exclusion_zone, mark),
            self.exclusion2.rollback_to(&mut gs.player2.exclusion_zone, mark),
            self.stage1.rollback_to(&mut gs.player1.stage, mark),
            self.stage2.rollback_to(&mut gs.player2.stage, mark),
            self.resolution.rollback_to(&mut gs.resolution_zone, mark),
            self.mods.rollback_to(&mut gs.mods, mark),
            self.queue.rollback_to(&mut gs.ability_queue, mark),
            self.loop_protocol.rollback_to(&mut gs.pending_loop_protocol, mark),
            self.activating.rollback_to(gs, mark),
            self.player_misc.rollback_to(gs, mark),
            self.gs_misc.rollback_to(gs, mark),
        ];
        assert!(ok.iter().all(|&r| r), "a snapshot journal refused mark {mark}");
        true
    }
}

/// Full-state identity minus the immutable card database (derived
/// `Debug` would otherwise dump the whole card pool per compare).
fn gs_debug_key(gs: &GameState) -> String {
    let mut probe = gs.clone();
    probe.card_database = rabuka_engine::Arc::new(CardDatabase::default());
    format!("{probe:?}")
}

fn assert_gs_eq(a: &GameState, b: &GameState, ctx: &str) {
    let (ka, kb) = (gs_debug_key(a), gs_debug_key(b));
    if ka != kb {
        let at = ka
            .bytes()
            .zip(kb.bytes())
            .position(|(x, y)| x != y)
            .unwrap_or(ka.len().min(kb.len()));
        let lo = at.saturating_sub(160);
        panic!(
            "{ctx}: states diverge at byte {at}\n  journaled: ...{}...\n  baseline:  ...{}...",
            &ka[lo..(at + 160).min(ka.len())],
            &kb[lo..(at + 160).min(kb.len())]
        );
    }
}

/// A staged mid-Main state with ability-bearing members on both
/// stages, lives set, stocked decks and active energy — rich enough
/// that generated-action walks exercise plays, activations, choices
/// and phase rollovers.
fn staged_journal_state() -> GameState {
    let mut game = TestGame::new(load_real_database());
    let filler = game.id("PL!-sd1-010-SD");
    let vanilla = game.id("PL!N-bp3-016-N");
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player1.main_deck.cards.push(vanilla);
        game.state.player2.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(vanilla);
    }
    game.give_energy(30);
    game.give_energy_for(Side::P2, 30);

    let m1 = game.id("PL!HS-bp1-009-P");
    let m2 = game.id("PL!HS-bp6-006-P");
    let live1 = game.id("PL!-sd1-020-SD");
    game.state.player1.hand.cards.extend([m1, m2, live1, vanilla]);
    // Distinct instances per physical card (same instance id in two
    // zones would make locate_card ambiguous).
    let m2_p2 = game.id("PL!HS-bp6-006-P");
    let live2_p2 = game.id("PL!-sd1-021-SD");
    let vanilla2 = game.id("PL!N-bp3-016-N");
    game.state.player2.hand.cards.extend([m2_p2, live2_p2, vanilla2]);
    game.play_to_stage(m1, MemberArea::LeftSide);
    game.drain_choices();
    game.try_play_to_stage_for(Side::P2, m2_p2, MemberArea::Center)
        .expect("p2 staging play");
    game.drain_choices();
    let live1_zone = game.id("PL!-sd1-020-SD");
    let live2_zone = game.id("PL!-sd1-021-SD");
    game.state.player1.live_card_zone.add_card(live1_zone);
    game.state.player1.live_card_zone.face_up = true;
    game.state.player2.live_card_zone.add_card(live2_zone);
    game.state.player2.live_card_zone.face_up = true;
    // TestGame implements Drop (RNG/db cleanup) — clone the state out.
    game.state.clone()
}

#[test]
fn gamestate_journal_rollback_equals_clone_baseline_under_random_play() {
    rabuka_engine::rng::seed(0x5EED_161);
    let mut rng = Lcg(0x1610_5EED);
    let mut cur = staged_journal_state();
    let mut undo = FullUndo::new();
    let mut resets = 0usize;

    for step in 0..4000 {
        if cur.game_ended || cur.game_result != rabuka_engine::game_state::GameResult::Ongoing {
            cur = staged_journal_state();
            undo = FullUndo::new();
            resets += 1;
            continue;
        }
        let acts = generate_possible_actions(&cur);
        if acts.is_empty() {
            cur = staged_journal_state();
            undo = FullUndo::new();
            resets += 1;
            continue;
        }
        let action = acts[rng.below(acts.len())].clone();
        let pre_turn = cur.turn_number;
        let pre = cur.clone();

        let mut journaled = cur.clone();
        let mark = undo.checkpoint_all(&journaled);
        let res_j = execute_action(&mut journaled, &action);
        let rng_after_j = rabuka_engine::rng::checkpoint();
        let post_turn_j = journaled.turn_number;
        let post_j = journaled.clone();

        if undo.rollback_all(&mut journaled, mark) {
            assert_gs_eq(&journaled, &pre, &format!("step {step}: rollback vs checkpoint"));

            // Sibling branch from the retained mark: a second action
            // must roll back cleanly too.
            let sib_acts = generate_possible_actions(&pre);
            if !sib_acts.is_empty() {
                let sib = sib_acts[rng.below(sib_acts.len())].clone();
                let mut sib_state = pre.clone();
                // Rewind RNG to the checkpoint stream first so the
                // sibling branch starts from the mark's stream state,
                // exactly as a search sibling would after rollback.
                assert!(undo.rng.rollback_to(mark), "sibling rng rewind");
                let _ = execute_action(&mut sib_state, &sib);
                if undo.rollback_all(&mut sib_state, mark) {
                    assert_gs_eq(&sib_state, &pre, &format!("step {step}: sibling rollback"));
                } else {
                    // Sibling crossed the turn boundary: same designed
                    // movement refusal as the main branch. The journal
                    // stacks are untouched (movement rolls back first),
                    // so no reset is needed.
                    assert_eq!(
                        sib_state.turn_number,
                        pre_turn + 1,
                        "step {step}: sibling movement refusal without a turn rollover"
                    );
                }
            }
        } else {
            assert_eq!(
                post_turn_j, pre_turn + 1,
                "step {step}: movement refusal without a turn rollover \
                 (pre_turn={pre_turn}, post_turn={post_turn_j})"
            );
            // Resync wholesale and reset the journal stacks; the
            // post-branch comparison below still proves the execute.
            undo = FullUndo::new();
        }

        let res_b = execute_action(&mut cur, &action);
        assert_eq!(
            res_j.is_ok(),
            res_b.is_ok(),
            "step {step}: execute verdict diverged ({res_j:?} vs {res_b:?})"
        );
        if let (Err(ej), Err(eb)) = (&res_j, &res_b) {
            assert_eq!(ej, eb, "step {step}: execute error text diverged");
        }
        assert_eq!(
            rng_after_j,
            rabuka_engine::rng::checkpoint(),
            "step {step}: RNG stream position diverged after identical execution"
        );
        assert_gs_eq(&post_j, &cur, &format!("step {step}: post-exec"));
    }
    assert!(resets >= 1, "walk never reset a finished game");
}
