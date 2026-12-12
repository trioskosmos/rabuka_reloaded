//! Q359 — 松浦果南 `PL!S-pb2-003-R` (ライブ開始時): choose ONE Aqours
//! member name, mill the deck-bottom card; if the milled member card
//! carries the chosen name, add it to hand and gain 3 blades.
//!
//! Official ruling: the name pool is the nine individual Aqours member
//! names — a multi-name card's composite name (e.g.
//! `LL-bp2-001-R＋` 渡辺曜＆鬼塚夏美＆大沢瑠璃乃) is NOT itself choosable.
//! But choosing 「渡辺曜」 DOES match that LL card when it is milled: it
//! goes to hand and the blades are gained. Idiom copied from
//! `kanan_pb2_003_named_bottom_mill_test.rs`.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const KANAN: &str = "PL!S-pb2-003-PP";
const LIVE: &str = "PL!-bp4-026-L";
/// 渡辺曜 single-name Aqours member (name fodder / pick).
const SINGLE_YOU: &str = "PL!S-pb2-005-R";
/// 桜内梨子 Aqours — the mismatch pick.
const RIKO: &str = "PL!S-pb2-002-PP";
/// Multi-name member card containing 渡辺曜 among three names.
const LL_CARD: &str = "LL-bp2-001-R＋";
/// 鬼塚夏美 single-name member (Liella!) — the LL card's non-Aqours constituent.
const NATSUMI: &str = "PL!SP-bp1-020-N";
/// 松浦果南＆小原鞠莉 DUO — the corpus's only multi-name card with TWO
/// Aqours-owned constituents (pool entries 0 and 1 are the same instance).
const DUO_CARD: &str = "PL!S-pb2-000-DUO";
/// Single-name 松浦果南 print for the occurrence mismatch leg.
const SINGLE_KANAN: &str = "PL!S-PR-037-PR";

struct Staged {
    kanan: i16,
    bottom: i16,
    name_pick: i16,
}

fn setup_walk(game: &mut TestGame, bottom_no: &str, name_pick_no: &str) -> Staged {
    fill_decks_default(game);
    let kanan = game.id(KANAN);
    game.assert_card_identity(kanan, KANAN);
    game.add_to_stage(MemberArea::Center, kanan);

    let name_pick = game.id(name_pick_no);
    game.assert_card_identity(name_pick, name_pick_no);
    let bottom = game.id(bottom_no);
    game.assert_card_identity(bottom, bottom_no);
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
    Staged { kanan, bottom, name_pick }
}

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

/// Q359 ruling, second sentence — choose 「渡辺曜」 (the single-name You
/// card in deck), mill the LL multi-name card from the bottom: the LL
/// card carries 渡辺曜 among its names, so it goes to hand and Kanan
/// gains 3 blades.
#[test]
fn q359_choosing_you_matches_the_milled_ll_card() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_walk(&mut game, LL_CARD, SINGLE_YOU);

    let (saw, options) = answer_chain(&mut game, s.name_pick);

    assert!(saw, "the name-choice prompt must appear");
    assert_eq!(
        options,
        Some(1),
        "premise: the constituent pool offers 渡辺曜 once — the single-You \
         card and the LL card represent the SAME constituent, deduplicated"
    );
    assert!(
        game.state.player1.hand.cards.contains(&s.bottom),
        "Q359: choosing 渡辺曜 matches the milled LL card — it goes to hand"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(s.kanan),
        3,
        "Q359: the name match grants Kanan 3 blades until live end"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&s.bottom),
        "Q359: the matched LL card does not stay in the waitroom"
    );
}

/// Q359 LL-only deck — the deck's only Aqours candidate is the LL card
/// itself (which is also the bottom mill). The pool offers its one
/// Aqours-owned constituent, 渡辺曜 (representative instance = the LL
/// card), and choosing it matches the milled LL card: hand + blades,
/// exactly as choosing 「渡辺曜」 from the nine-name pool would.
#[test]
fn q359_ll_only_deck_still_matches_and_grants() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_walk(&mut game, LL_CARD, LL_CARD);

    let (saw, options) = answer_chain(&mut game, s.name_pick);

    assert!(saw, "the name-choice prompt must appear");
    assert_eq!(options, Some(1), "premise: only the LL card is offered");
    assert!(
        game.state.player1.hand.cards.contains(&s.bottom),
        "Q359: the LL card (bottom = pick) is added to hand"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(s.kanan),
        3,
        "Q359: name match grants the 3 blades"
    );
}

/// Q359 mismatch leg — choose 桜内梨子 (also in deck) while the LL card
/// is milled: 梨子 is not among the LL card's names, so no followup.
#[test]
fn q359_choosing_riko_does_not_match_the_ll_card() {
    let mut game = TestGame::new(load_real_database());
    let s = setup_walk(&mut game, LL_CARD, RIKO);

    let (saw, options) = answer_chain(&mut game, s.name_pick);

    assert!(saw, "the name-choice prompt must appear");
    assert_eq!(options, Some(2), "premise: Riko and LL offered");
    assert!(
        game.state.player1.waitroom.cards.contains(&s.bottom),
        "Q359: mismatched name — the LL card stays in the waitroom"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&s.bottom),
        "Q359: no hand add on a mismatch"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(s.kanan),
        0,
        "Q359: no blades on a mismatch"
    );
}

/// Q359 first-sentence leg — the LL card is the ONLY Aqours candidate in
/// deck, so the pool offers its Aqours constituent 渡辺曜 (via the LL
/// instance). The bottom card is a single-name 鬼塚夏美: choosing 渡辺曜
/// must NOT match it. This is the shape the intersection-only shortcut
/// got wrong (LL instance ∩ {鬼塚夏美} ≠ ∅ via the unchosen constituent)
/// and the reason the chosen constituent is recorded explicitly.
#[test]
fn q359_you_pick_via_ll_representative_does_not_match_single_natsumi() {
    let mut game = TestGame::new(load_real_database());
    let natsumi_probe = game.id(NATSUMI);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            natsumi_probe,
            Some("Aqours")
        ),
        "premise: the bottom card is not an Aqours member"
    );
    let s = setup_walk(&mut game, NATSUMI, LL_CARD);

    let (saw, options) = answer_chain(&mut game, s.name_pick);

    assert!(saw, "the name-choice prompt must appear");
    assert_eq!(
        options,
        Some(1),
        "premise: only 渡辺曜 (via the LL representative) is offered"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&s.bottom),
        "Q359: choosing 渡辺曜 does not match a milled 鬼塚夏美 — stays in waitroom"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&s.bottom),
        "Q359: no hand add"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(s.kanan),
        0,
        "Q359: no blades — the chosen constituent is not among the milled \
         card's names"
    );
}

/// Stage Kanan, seed deck with DUO representative `duo_a` above `bottom`
/// (deck bottom), walk to LiveStart. Returns (kanan, bottom).
fn setup_duo_walk(game: &mut TestGame, bottom_no: &str) -> (i16, i16, i16) {
    fill_decks_default(game);
    let kanan = game.id(KANAN);
    game.assert_card_identity(kanan, KANAN);
    game.add_to_stage(MemberArea::Center, kanan);
    let duo_a = game.new_id(DUO_CARD);
    game.assert_card_identity(duo_a, DUO_CARD);
    let bottom = game.new_id(bottom_no);
    game.assert_card_identity(bottom, bottom_no);
    game.state.player1.main_deck.cards.push(duo_a);
    game.state.player1.main_deck.cards.push(bottom);
    let live = game.id(LIVE);
    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    (kanan, duo_a, bottom)
}

/// Answer the chain picking prompt ORDINAL `pick_ordinal` at the deck
/// name-choice prompt. Returns the option count seen there.
fn answer_chain_by_ordinal(game: &mut TestGame, pick_ordinal: usize) -> Option<usize> {
    let mut options: Option<usize> = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "LiveStart chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, .. } if zone == "deck" || zone == "deck_bottom" => {
                if options.is_none() {
                    options = game.pending_choice_option_count();
                }
                game.select_indices(&[pick_ordinal]);
            }
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Kanan LiveStart chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    options
}

/// Q359 occurrence leg (match) — the DUO representative offers TWO pool
/// entries for the same instance (松浦果南, then 小原鞠莉). Picking entry
/// 1 records 小原鞠莉; milling the second DUO copy matches it.
#[test]
fn q359_second_constituent_pick_matches_duo_bottom() {
    let mut game = TestGame::new(load_real_database());
    let (kanan, _duo_a, bottom) = setup_duo_walk(&mut game, DUO_CARD);

    let options = answer_chain_by_ordinal(&mut game, 1);

    assert_eq!(
        options,
        Some(2),
        "premise: two constituent entries (果南, 鞠莉) for the DUO representative"
    );
    assert!(
        game.state.player1.hand.cards.contains(&bottom),
        "Q359: choosing 小原鞠莉 (entry 1) matches the milled DUO copy"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(kanan),
        3,
        "Q359: name match grants the 3 blades"
    );
}

/// Q359 occurrence leg (mismatch) — same entry-1 pick (小原鞠莉), but the
/// bottom card is a single-name 松浦果南: no match. An occurrence-index
/// bug recording entry 0's constituent (松浦果南) would wrongly grant.
#[test]
fn q359_second_constituent_pick_does_not_match_single_kanan_bottom() {
    let mut game = TestGame::new(load_real_database());
    let (kanan, _duo_a, bottom) = setup_duo_walk(&mut game, SINGLE_KANAN);

    let options = answer_chain_by_ordinal(&mut game, 1);

    assert_eq!(options, Some(2), "premise: two constituent entries offered");
    assert!(
        game.state.player1.waitroom.cards.contains(&bottom),
        "Q359: choosing 小原鞠莉 does not match a milled single 松浦果南"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&bottom),
        "Q359: no hand add"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(kanan),
        0,
        "Q359: no blades — occurrence 1 recorded 鞠莉, not 果南"
    );
}
