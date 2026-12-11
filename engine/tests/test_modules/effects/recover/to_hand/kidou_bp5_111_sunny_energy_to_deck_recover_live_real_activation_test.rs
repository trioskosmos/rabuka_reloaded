//! `PL!SP-bp5-111-P＋` 柊摩央 ab#1 (起動, idx 605), driven through a REAL
//! activation:
//!
//!   起動 [ターン1回] エネルギー2枚をエネルギーデッキに置く：
//!   自分の控え室にあるライブカードを1枚手札に加える。
//!
//! The baseline listed this trigger as covered-but-undriven: the existing
//! tests mention the card as fodder or assert its 常時 arm, so no test hands
//! the 起動 arm to the resolver from a real `UseAbility` action.

//! @covers PL!SP-bp5-111 trigger = 起動
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;

const SUNNY: &str = "PL!SP-bp5-111-P＋";
const LIVE_A: &str = "PL!-sd1-019-SD";
const LIVE_B: &str = "PL!-sd1-020-SD";
const MEMBER: &str = "PL!-sd1-010-SD";

struct Fixture {
    game: TestGame,
    sunny: i16,
    live_a: i16,
    live_b: i16,
}

fn setup() -> Fixture {
    let mut game = TestGame::new(load_real_database());
    let sunny = game.id(SUNNY);
    game.assert_card_identity(sunny, SUNNY);
    game.state.player1.stage.stage = [sunny, -1, -1];

    // Energy deck starts with three cards; the cost puts two back.
    fill_energy_deck(&mut game, 0, 3);
    game.give_energy(4);

    let live_a = game.id(LIVE_A);
    let live_b = game.id(LIVE_B);
    game.state.player1.waitroom.cards.push(live_a);
    game.state.player1.waitroom.cards.push(live_b);
    // A member in the waitroom must not be offered by the live-card filter.
    game.state.player1.waitroom.cards.push(game.id(MEMBER));
    Fixture {
        game,
        sunny,
        live_a,
        live_b,
    }
}

/// Resolve the mandatory energy-to-deck cost and the waitroom recovery by
/// prompt identity. Returns the names of the prompt kinds seen.
fn resolve_chain(game: &mut TestGame) -> Vec<String> {
    let mut seen = Vec::new();
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(
            guard < 12,
            "activation prompts did not terminate:\n{}",
            game.pending_choice_summary()
        );
        match game.get_pending_choice() {
            Choice::SelectCard { zone, count, .. } if zone == "energy" || zone == "energy_zone" => {
                seen.push(format!("energy:{count}"));
                game.select_indices(&[0, 1]);
            }
            Choice::SelectCard { zone, .. } if zone == "discard" || zone == "waitroom" => {
                let available = game.pending_choice_option_count().unwrap_or(0);
                assert_eq!(
                    available, 2,
                    "only the two live cards in the waitroom are candidates"
                );
                seen.push("discard".to_string());
                game.select_indices(&[0]);
            }
            other => panic!(
                "unexpected prompt from 柊摩央's 起動: {other:?}\n{}",
                game.pending_choice_summary()
            ),
        }
    }
    seen
}

#[test]
fn real_activation_pays_two_energy_to_deck_and_recovers_one_live() {
    let mut f = setup();
    let zone_before = f.game.state.player1.energy_zone.cards.len();
    let deck_before = f.game.state.player1.energy_deck.cards.len();
    let hand_before = f.game.state.player1.hand.cards.len();

    f.game.activate_ability(f.sunny);
    let seen = resolve_chain(&mut f.game);
    assert!(
        seen.iter().any(|s| s == "discard"),
        "the waitroom recovery prompt must be offered, saw {seen:?}"
    );
    // The mandatory energy cost may be auto-paid by the engine when the
    // selection is unambiguous; the zone deltas below are the binding claim.

    assert_eq!(
        f.game.state.player1.energy_zone.cards.len(),
        zone_before - 2,
        "the two paid energy cards leave the energy zone for the energy deck"
    );
    assert_eq!(
        f.game.state.player1.energy_deck.cards.len(),
        deck_before + 2,
        "they arrive in the energy deck"
    );
    assert_eq!(
        f.game.state.player1.hand.cards.len(),
        hand_before + 1,
        "exactly one live card is recovered to hand"
    );
    let recovered = f.game.state.player1.hand.cards[hand_before];
    assert_eq!(
        recovered, f.live_a,
        "resolve_chain picks option 0 — the FIRST candidate (live_a, earliest in waitroom order)"
    );
    assert_eq!(
        f.game.state.player1.waitroom.cards.len(),
        2,
        "the other live card and the member stay in the waitroom"
    );
}

#[test]
fn real_activation_is_once_per_turn() {
    let mut f = setup();
    f.game.activate_ability(f.sunny);
    resolve_chain(&mut f.game);

    let second = f.game.try_activate_ability(f.sunny);
    assert!(
        second.is_err(),
        "ターン1回 — the second activation must be refused, got {second:?}"
    );
    assert!(
        !f.game.has_pending_choice(),
        "a refused activation raises no prompt:\n{}",
        f.game.pending_choice_summary()
    );
}

/// Insufficient energy (idx 605): with only 1 energy card in the
/// zone the mandatory move-2 cost cannot be paid — activation is
/// refused and nothing moves.
#[test]
fn real_activation_refused_with_fewer_than_two_energy_in_zone() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let sunny = game.id(SUNNY);
    game.assert_card_identity(sunny, SUNNY);
    game.state.player1.stage.stage = [sunny, -1, -1];
    fill_energy_deck(&mut game, 0, 3);
    game.give_energy(1);
    let live = game.id(LIVE_A);
    game.state.player1.waitroom.cards.push(live);

    let zone_before = game.state.player1.energy_zone.cards.len();
    let deck_before = game.state.player1.energy_deck.cards.len();

    let result = game.try_activate_ability(sunny);
    assert!(
        result.is_err(),
        "move-2 cost with 1 zone card: activation refused, got {result:?}"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before,
        "zone untouched on refusal"
    );
    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        deck_before,
        "energy deck untouched on refusal"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&live),
        "nothing recovered on refusal"
    );
}
