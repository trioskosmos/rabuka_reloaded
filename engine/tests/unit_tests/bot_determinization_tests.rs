//! C8 pin: determinization must tag sampled resolution-zone cards
//! with their REAL owners (carried in parallel through
//! `PublicObservation::resolution_zone_owners`), not the old
//! hard-coded P1 default from `ResolutionZone::add_card`.

use rabuka_engine::bot::DeterminizationSampler;
use rabuka_engine::bot::observation::PublicObservation;
use rabuka_engine::card::CardDatabase;
use rabuka_engine::game_state::{GameState, Phase};
use rabuka_engine::player::Player;

#[test]
fn determinization_preserves_resolution_zone_owners() {
    let p1 = Player::new("p1".into(), "Player 1".into(), true);
    let p2 = Player::new("p2".into(), "Player 2".into(), false);
    let db = rabuka_engine::Arc::new(CardDatabase::default());
    let mut gs = GameState::new(p1, p2, db.clone());
    // Resolution zone is visible to every perspective here.
    gs.current_phase = Phase::LiveVictoryDetermination;
    gs.resolution_zone.add_card_for_owner(7701, 1);
    gs.resolution_zone.add_card_for_owner(7702, 0);
    gs.resolution_zone.add_card_for_owner(7703, 1);

    let obs = PublicObservation::from_state(&gs, 0);
    assert_eq!(obs.resolution_zone, vec![7701, 7702, 7703]);
    assert_eq!(
        obs.resolution_zone_owners,
        vec![1, 0, 1],
        "observation carries owners parallel to the cards"
    );

    let sampler = DeterminizationSampler::new_fair(db, &[]);
    let sampled = sampler.sample(&obs);
    assert_eq!(
        sampled.resolution_zone.cards.iter().copied().collect::<Vec<_>>(),
        vec![7701, 7702, 7703]
    );
    assert_eq!(
        sampled.resolution_zone.owners.iter().copied().collect::<Vec<_>>(),
        vec![1, 0, 1],
        "owners must survive determinization (C8: was hardcoded seat 0)"
    );
}

#[test]
fn fair_sampler_seed_sequence_is_pinned() {
    // S5 step-2 golden pin: locks the exact sampled worlds for a
    // seeded fair sampler. Identity vs the pre-rewrite String-pool
    // sampler rests on construction (same sorted remaining order,
    // same index-shuffle draws, same card_no_to_id resolutions —
    // ids now pre-resolved with a -1 sentinel for lookup failures);
    // this pin catches any future drift in that equivalence.
    //
    // Re-baselined 2026-12-18 after the C259 corpus pass (13 spliced
    // card_no keys renumbered/removed): the sampled pool is the whole card
    // multiset, so a corpus change legitimately moves every value here.
    use crate::helpers::load_real_database;
    let db = load_real_database();
    let p1 = Player::new("p1".into(), "Player 1".into(), true);
    let mut p2 = Player::new("p2".into(), "Player 2".into(), false);
    // Two known opp-hand cards + a 10-card visible deck slice: seen
    // subtraction against the fair pool is exercised.
    let known: Vec<i16> = db
        .iter_cards()
        .filter(|(_, c)| !c.is_energy())
        .take(12)
        .map(|(id, _)| id)
        .collect();
    p2.hand.cards.extend_from_slice(&known[..2]);
    p2.main_deck.cards.extend_from_slice(&known[2..]);
    let mut gs = GameState::new(p1, p2, db.clone());
    gs.current_phase = Phase::Main;
    let obs = PublicObservation::from_state(&gs, 0);

    rabuka_engine::rng::seed(4242);
    let sampler = DeterminizationSampler::new_fair(db, &[]);
    let w1 = sampler.sample(&obs);
    let w2 = sampler.sample(&obs);
    assert_eq!(
        w1.player2.hand.cards.iter().copied().collect::<Vec<_>>(),
        vec![426, 989],
        "golden fair-sample hand (world 1)"
    );
    assert_eq!(
        w2.player2.hand.cards.iter().copied().collect::<Vec<_>>(),
        vec![2400, 1485],
        "golden fair-sample hand (world 2)"
    );
    assert_eq!(
        w1.player2.main_deck.cards[..8].to_vec(),
        [1734, 355, 2292, 938, 513, 121, 108, 2067],
        "golden fair-sample deck head (world 1)"
    );
}
