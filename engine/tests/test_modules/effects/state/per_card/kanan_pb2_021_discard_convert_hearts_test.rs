//! 松浦果南 `PL!S-pb2-021-N` ab#1 (起動 ターン1回, idx 1037 — PBLS02 QA):
//! discard 1 card from hand: until end of live, this member's
//! ORIGINAL hearts all become heart04.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const KANAN: &str = "PL!S-pb2-021-N"; // hearts 02/04/05 x1
const SEED: &str = "PL!-sd1-013-SD";

struct Staged {
    kanan: i16,
    seed: i16,
}

/// Stage Kanan, seed one hand card, activate ab#1 asserting the Ok,
/// answer the discard prompt by picking the seed. Returns ids +
/// whether the discard prompt appeared.
fn setup_activate(game: &mut TestGame) -> (Staged, bool) {
    fill_decks_default(game);
    let kanan = game.id(KANAN);
    game.assert_card_identity(kanan, KANAN);
    let printed = game
        .db
        .get_card(kanan)
        .and_then(|c| c.base_heart.as_ref())
        .cloned();
    assert!(
        printed.as_ref().is_some_and(|h| {
            h.hearts.get(&HeartColor::Heart02) == Some(&1)
                && h.hearts.get(&HeartColor::Heart04) == Some(&1)
                && h.hearts.get(&HeartColor::Heart05) == Some(&1)
        }),
        "precondition: Kanan prints heart02+heart04+heart05 x1 to convert (got {printed:?})"
    );
    game.add_to_stage(MemberArea::Center, kanan);
    let seed = game.new_id(SEED);
    game.state.player1.hand.cards.push(seed);

    game.try_activate_ability_index(kanan, 1)
        .expect("activation must be offered (positive path)");

    let mut saw = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "activation chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "hand" => {
                saw = true;
                let hand = game.state.player1.hand.cards.clone();
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&hi| hand.get(hi) == Some(&seed))
                        .expect("seed must be among discard options"),
                    None => hand
                        .iter()
                        .position(|&c| c == seed)
                        .expect("seed in hand"),
                };
                game.select_indices(&[pos]);
            }
            other => panic!("unexpected prompt in Kanan activation chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (Staged { kanan, seed }, saw)
}

#[test]
fn kanan_pb2_021_discard_converts_original_hearts_to_heart04() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw) = setup_activate(&mut game);

    assert!(saw, "discard cost prompt must appear");
    assert!(
        game.state.player1.waitroom.cards.contains(&s.seed),
        "cost card discarded to waitroom"
    );
    assert_eq!(
        game.state
            .mods
            .heart_color_multiplier
            .get(&s.kanan)
            .copied(),
        Some(HeartColor::Heart04),
        "all original hearts become heart04 until live end"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(s.kanan, HeartColor::Heart04),
        0,
        "conversion is a colour override, not an additive heart gain"
    );
}

#[test]
fn kanan_pb2_021_turn_limit_blocks_second_activation() {
    let mut game = TestGame::new(load_real_database());
    let (s, _saw) = setup_activate(&mut game);

    let seed2 = game.new_id(SEED);
    game.state.player1.hand.cards.push(seed2);
    let res = game.try_activate_ability_index(s.kanan, 1);
    assert!(
        res.is_err(),
        "ターン1回: second activation same turn refused ({res:?})"
    );
    assert!(
        game.state.player1.hand.cards.contains(&seed2)
            && !game.state.player1.waitroom.cards.contains(&seed2),
        "refused activation discards nothing"
    );
}
