//! 鐘 嵐珠 `PL!N-bp1-012-P` ab#1 (起動, idx 22):
//!
//! 「起動 ターン1回 E E E：自分の控え室からライブカードを1枚手札に加える。」
//!
//! The card's 常時 (ab#0) already has tests; this is the 起動. It is driven through
//! the real UseAbility action, and pins the exact 3-energy cost, the live-card
//! filter (a member in the waitroom is not offered) and ターン1回.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;

const KANZAKI: &str = "PL!N-bp1-012-P";
const LIVE_A: &str = "PL!-sd1-019-SD";
const LIVE_B: &str = "PL!-sd1-020-SD";
const MEMBER: &str = "PL!-sd1-010-SD";
const FILLER: &str = "PL!-sd1-010-SD";

const ACTIVATION_INDEX: usize = 0; // the card's only 起動 (parsed as ab#1; constants are not activation entries)

fn setup() -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(FILLER);
    fill_decks(&mut game, filler);
    let me = game.id(KANZAKI);
    game.assert_card_identity(me, KANZAKI);
    game.state.player1.stage.stage = [-1, me, -1];
    game.give_energy(5);
    (game, me)
}

#[test]
fn activation_pays_three_energy_and_recovers_exactly_one_live() {
    let (mut game, me) = setup();
    let live_a = game.new_id(LIVE_A);
    let live_b = game.new_id(LIVE_B);
    let member = game.new_id(MEMBER);
    game.state
        .player1
        .waitroom
        .cards
        .extend([live_a, member, live_b]);

    game.activate_ability_index(me, ACTIVATION_INDEX);

    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            count,
            card_type,
            filtered_indices,
            ..
        } => {
            assert_eq!(zone, "discard", "the source is the waitroom");
            assert_eq!(*count, 1, "ライブカードを1枚");
            assert_eq!(card_type.as_deref(), Some("live_card"));
            assert_eq!(
                filtered_indices.as_deref(),
                Some(&[0, 2][..]),
                "both lives are offered; the member at waitroom index 1 is not"
            );
        }
        other => panic!("expected the live-card recovery prompt, got {other:?}"),
    }
    game.select_indices(&[0]);

    assert!(
        game.state.player1.hand.cards.contains(&live_a),
        "the chosen live reached hand"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&live_b),
        "1枚 — the second live stays in the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&member),
        "a member card is never a legal pick"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "「E E E」 — exactly three of the five energy were paid"
    );
}

#[test]
fn activation_is_once_per_turn() {
    let (mut game, me) = setup();
    let live = game.new_id(LIVE_A);
    game.state.player1.waitroom.cards.push(live);

    game.activate_ability_index(me, ACTIVATION_INDEX);
    game.drain_choices_strict(&["SelectCard"], &[0]);

    // Three energy remain, so only ターン1回 can refuse the second use. The
    // engine reports a use-limited ability by skipping it during the search,
    // which ends in the generic "no activatable ability" error; the CONTROL is
    // the successful first activation above, with the same card and energy.
    let err = game
        .try_activate_ability_index(me, ACTIVATION_INDEX)
        .expect_err("ターン1回: the second use in one turn must be refused");
    assert!(
        err.contains("No activatable ability"),
        "the once-per-turn refusal leaves no offer, got {err:?}"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "the refused second use spent no energy"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        1,
        "and recovered nothing: only the first live is in hand"
    );
    assert!(
        !game.has_pending_choice(),
        "a refusal must not open a prompt"
    );
}
