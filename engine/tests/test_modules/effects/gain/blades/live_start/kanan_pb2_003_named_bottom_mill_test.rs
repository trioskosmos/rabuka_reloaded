//! 松浦果南 `PL!S-pb2-003-PP` ab#0 (ライブ開始時, idx 591 — PBLS02 QA):
//! choose one Aqours member name; mill the deck-bottom card; if the
//! milled member carries the chosen name, add it to hand and gain
//! 3 blades until live end. The mill happens regardless of the match.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const KANAN: &str = "PL!S-pb2-003-PP"; // cost 13
const LIVE: &str = "PL!-bp4-026-L"; // ability-free live
const BOTTOM_AQOURS: &str = "PL!S-sd1-001-SD"; // 高海千歌 (Aqours, CYaRon！)
const NAME_OTHER: &str = "PL!S-pb2-002-PP"; // 桜内梨子 (Aqours) — the mismatched name choice
const BOTTOM_OTHER: &str = "PL!-sd1-001-SD"; // 高坂穂乃果 (μ's, not Aqours)

struct Staged {
    kanan: i16,
    bottom: i16,
    name_pick: i16,
}

/// Stage Kanan, seed the deck with `name_pick` (name-choice fodder,
/// Aqours) plus `bottom` at the very bottom, walk to LiveStart.
fn setup_walk(game: &mut TestGame, bottom_no: &str, name_pick_no: &str) -> Staged {
    fill_decks_default(game);
    let kanan = game.id(KANAN);
    game.assert_card_identity(kanan, KANAN);
    game.add_to_stage(MemberArea::Center, kanan);

    let name_pick = game.id(name_pick_no);
    game.assert_card_identity(name_pick, name_pick_no);
    let bottom = game.id(bottom_no);
    game.assert_card_identity(bottom, bottom_no);
    // Deck bottom = last index (draw takes index 0). The name-choice
    // fodder sits just above the bottom seed when distinct.
    if name_pick != bottom {
        game.state.player1.main_deck.cards.push(name_pick);
    }
    game.state.player1.main_deck.cards.push(bottom);

    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    Staged {
        kanan,
        bottom,
        name_pick,
    }
}

/// Answer every prompt; deck-zone picks choose `name_pick` by
/// identity. Returns whether a name-choice prompt appeared and the
/// first such prompt's option count (the distinct-name pool size).
fn answer_chain(game: &mut TestGame, name_pick: i16) -> (bool, Option<usize>) {
    let mut saw_name_choice = false;
    let mut options: Option<usize> = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "LiveStart chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard {
                zone,
                filtered_indices,
                ..
            } if zone == "deck" || zone == "deck_bottom" => {
                saw_name_choice = true;
                if options.is_none() {
                    options = game.pending_choice_option_count();
                }
                let pos = match &filtered_indices {
                    Some(fi) => fi
                        .iter()
                        .position(|&di| {
                            game.state.player1.main_deck.cards.get(di) == Some(&name_pick)
                        })
                        .expect("name-choice fodder must be among offered options"),
                    None => game
                        .state
                        .player1
                        .main_deck
                        .cards
                        .iter()
                        .position(|&c| c == name_pick)
                        .expect("name-choice fodder in deck"),
                };
                game.select_indices(&[pos]);
            }
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Kanan LiveStart chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (saw_name_choice, options)
}

#[test]
fn kanan_pb2_003_named_bottom_member_to_hand_plus_three_blades() {
    let mut game = TestGame::new(load_real_database());
    // Bottom card IS the chosen name (Chika, the only Aqours deck member).
    let s = setup_walk(&mut game, BOTTOM_AQOURS, BOTTOM_AQOURS);
    let deck_before = game.state.player1.main_deck.cards.len();

    let (saw, options) = answer_chain(&mut game, s.name_pick);

    assert!(saw, "the name-choice prompt must appear");
    assert_eq!(
        options,
        Some(1),
        "only Chika's name offered (μ's filler names excluded by the 『Aqours』 pool)"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.bottom),
        "named bottom card added to hand"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(s.kanan),
        3,
        "ライブ終了時までブレード×3"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "exactly the bottom card left the deck (Draw-phase draw already accounted in deck_before)"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&s.bottom),
        "matched card does not stay in the waitroom"
    );
}

#[test]
fn kanan_pb2_003_name_mismatch_mills_without_followup() {
    let mut game = TestGame::new(load_real_database());
    // Choose Riko's name; bottom card is Chika — mill happens, no followup.
    let s = setup_walk(&mut game, BOTTOM_AQOURS, NAME_OTHER);
    let deck_before = game.state.player1.main_deck.cards.len();

    let (saw, options) = answer_chain(&mut game, s.name_pick);

    assert!(saw, "name-choice prompt appears");
    assert_eq!(
        options,
        Some(2),
        "exactly the two Aqours names in deck offered (Riko + Chika; μ's fillers excluded)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.bottom),
        "bottom card milled to waitroom regardless of the name match"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&s.bottom),
        "mismatched name: milled card NOT added to hand"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(s.kanan),
        0,
        "no blades on a name mismatch"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before - 1,
        "bottom card still milled"
    );
    assert!(
        game.state.player1.main_deck.cards.contains(&s.name_pick),
        "the named (unmilled) member stays in the deck"
    );
}

#[test]
fn kanan_pb2_003_non_aqours_bottom_mills_without_followup() {
    let mut game = TestGame::new(load_real_database());
    // Bottom card is not even an Aqours member: mill, no followup.
    let s = setup_walk(&mut game, BOTTOM_OTHER, NAME_OTHER);

    let (saw, options) = answer_chain(&mut game, s.name_pick);

    assert!(saw, "name-choice prompt appears (Aqours fodder in deck)");
    assert_eq!(
        options,
        Some(1),
        "only Riko's Aqours name offered (μ's bottom/fillers excluded)"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.bottom),
        "non-Aqours bottom card still milled to waitroom"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&s.bottom),
        "not added to hand"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(s.kanan),
        0,
        "no blades"
    );
}
