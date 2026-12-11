//! 桜内梨子 `PL!S-pb2-002-PP` ab#0 (起動, idx 590 — PBLS02 QA):
//! cost: place up to 2 『Aqours』 live cards from the waitroom on the
//! deck bottom in any order; effect: activate 1 energy per card placed.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const RIKO: &str = "PL!S-pb2-002-PP"; // cost 7 (the PP print; P＋ requests resolve to it)

struct Staged {
    riko: i16,
    live_a: i16,
    live_b: i16,
    decoy: i16,
}

fn setup(game: &mut TestGame) -> Staged {
    fill_decks_default(game);
    let riko = game.id(RIKO);
    game.assert_card_identity(riko, RIKO);
    game.add_to_stage(MemberArea::Center, riko);

    let live_a = game.id("PL!S-sd1-020-SD"); // Aqours live, score 2
    game.assert_card_identity(live_a, "PL!S-sd1-020-SD");
    let live_b = game.id("PL!S-sd1-021-SD"); // Aqours live, score 4
    game.assert_card_identity(live_b, "PL!S-sd1-021-SD");
    let decoy = game.id("PL!-sd1-020-SD"); // μ's live — wrong group
    game.assert_card_identity(decoy, "PL!-sd1-020-SD");
    for id in [live_a, live_b] {
        assert!(
            rabuka_engine::ability::util::card_matches_group_str(&game.db, id, Some("Aqours")),
            "precondition: candidate really is an Aqours live"
        );
    }
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(&game.db, decoy, Some("Aqours")),
        "precondition: decoy really is not Aqours"
    );
    game.state.player1.waitroom.cards.push(live_a);
    game.state.player1.waitroom.cards.push(decoy);
    game.state.player1.waitroom.cards.push(live_b);
    game.give_energy(6);
    game.state.player1.energy_zone.set_active_count(1);
    Staged {
        riko,
        live_a,
        live_b,
        decoy,
    }
}

/// Answer every prompt; `place` = waitroom live ids to put on the
/// deck bottom (empty = place none). Returns whether the cost
/// prompt appeared, and its offered-option count.
fn answer_chain(game: &mut TestGame, place: &[i16]) -> (bool, Option<usize>) {
    let mut saw_cost = false;
    let mut options: Option<usize> = None;
    let mut remaining: Vec<i16> = place.to_vec();
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "activation chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "discard" || zone == "waitroom" => {
                saw_cost = true;
                if options.is_none() {
                    options = Some(game.pending_choice_option_count().unwrap_or(0));
                }
                // Any-number costs may re-prompt after a partial pick:
                // cards already placed simply drop out of the queue.
                let mut positions = Vec::new();
                let mut still = Vec::new();
                for &want in &remaining {
                    let found = match &filtered_indices {
                        Some(fi) => fi.iter().position(|&wi| {
                            game.state.player1.waitroom.cards.get(wi) == Some(&want)
                        }),
                        None => game
                            .state
                            .player1
                            .waitroom
                            .cards
                            .iter()
                            .position(|&c| c == want),
                    };
                    match found {
                        Some(pos) => positions.push(pos),
                        None => still.push(want),
                    }
                }
                remaining = still;
                game.select_indices(&positions);
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectTarget { .. } => game.select_option(0),
            other => panic!("unexpected prompt in Riko activation: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (saw_cost, options)
}

#[test]
fn riko_pb2_002_places_two_aqours_lives_on_deck_bottom_activates_two() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(&mut game);
    let deck_before = game.state.player1.main_deck.cards.len();

    game.activate_ability(s.riko);
    let (saw_cost, options) = answer_chain(&mut game, &[s.live_a, s.live_b]);

    assert!(saw_cost, "the deck-bottom placement cost must be offered");
    assert_eq!(
        options,
        Some(2),
        "exactly the two Aqours lives offered (μ's decoy excluded by group filter)"
    );
    let deck = &game.state.player1.main_deck.cards;
    assert_eq!(deck.len(), deck_before + 2, "two lives left the waitroom for the deck");
    assert_eq!(
        &deck[deck.len() - 2..],
        &[s.live_a, s.live_b],
        "both Aqours lives sit at the deck bottom in chosen order"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        3,
        "1 energy per placed card: 1 active before -> 3 after"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.decoy),
        "the μ's decoy live stays in the waitroom"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&s.live_a)
            && !game.state.player1.waitroom.cards.contains(&s.live_b),
        "placed lives left the waitroom"
    );
}

#[test]
fn riko_pb2_002_places_one_life_activates_one() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(&mut game);
    let deck_before = game.state.player1.main_deck.cards.len();

    game.activate_ability(s.riko);
    let (saw_cost, _options) = answer_chain(&mut game, &[s.live_b]);

    assert!(saw_cost, "cost offered");
    let deck = &game.state.player1.main_deck.cards;
    assert_eq!(deck.len(), deck_before + 1, "exactly one life placed");
    assert_eq!(
        *deck.last().unwrap(),
        s.live_b,
        "the CHOSEN life (second candidate) is at the deck bottom"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "exactly one energy activated for one placed card"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.live_a),
        "the unchosen Aqours life stays in the waitroom"
    );
}

#[test]
fn riko_pb2_002_places_none_activates_nothing() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(&mut game);
    let deck_before = game.state.player1.main_deck.cards.len();

    game.activate_ability(s.riko);
    let (saw_cost, _options) = answer_chain(&mut game, &[]);

    assert!(saw_cost, "cost offered (any-number may place zero)");
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "nothing placed"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        1,
        "zero placed -> zero activated (per-unit count, not a flat 2)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.live_a)
            && game.state.player1.waitroom.cards.contains(&s.live_b),
        "both Aqours lives stay in the waitroom"
    );
}

#[test]
fn riko_pb2_002_second_activation_same_turn_is_refused() {
    let mut game = TestGame::new(load_real_database());
    let s = setup(&mut game);

    // First activation consumes the turn-1 use limit.
    game.activate_ability(s.riko);
    let (saw_cost, _options) = answer_chain(&mut game, &[s.live_a]);
    assert!(saw_cost, "first activation offered");
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "first activation activated exactly one energy"
    );

    let energy_before = game.state.player1.energy_zone.active_count();
    let deck_len_before = game.state.player1.main_deck.cards.len();
    // Second attempt in the same turn. Discarding the try_* Result is
    // correct here ONLY because the observable state is the thing under
    // test and the refusal is pinned by the neighbouring assertions:
    // no placement prompt may appear and nothing may change.
    let refused = game.try_activate_ability(s.riko);
    assert!(
        !game.has_pending_choice(),
        "turn-1 refusal must not offer the placement cost again (result={refused:?})"
    );
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy_before,
        "no second activation (no energy activated)"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_len_before,
        "nothing else placed on the second attempt"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.live_b),
        "the remaining Aqours life is untouched"
    );
}
