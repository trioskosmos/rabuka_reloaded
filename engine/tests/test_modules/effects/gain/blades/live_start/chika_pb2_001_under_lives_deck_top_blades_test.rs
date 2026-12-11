//! 高海千歌 `PL!S-pb2-001-PP` ab#1 (ライブ開始時, idx 589 — PBLS02 QA):
//! place ALL 『Aqours』 live cards under this member on the deck top in
//! any order; gain 1 blade per card placed until live end.
//!
//! The under-member source used to parse source-less and this clause
//! silently no-opped (diag-proven). The blade leg counts the moved
//! batch (per_unit_source previous_moved_cards), so the counts below
//! pin both halves: placement AND exactly-once counting.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_state::Phase;
use rabuka_engine::zones::MemberArea;

const CHIKA: &str = "PL!S-pb2-001-PP";
const AQ_LIVE_A: &str = "PL!S-sd1-020-SD";
const AQ_LIVE_B: &str = "PL!S-sd1-021-SD";
const MUS_LIVE: &str = "PL!-sd1-020-SD";
const AQ_MEMBER: &str = "PL!S-sd1-001-SD"; // Aqours MEMBER decoy (card_type leg)
const SET_LIVE: &str = "PL!-bp4-026-L"; // ability-free live for the set

struct Staged {
    chika: i16,
    aq_lives: Vec<i16>,
    decoy: i16,
    member_decoy: i16,
}

/// Stage Chika with `aq_count` Aqours lives plus one μ's decoy live
/// under her, then walk to LiveStart answering the order prompt
/// (first option each time). Returns whether an order prompt appeared.
fn setup_walk(game: &mut TestGame, aq_count: usize) -> (Staged, bool) {
    fill_decks_default(game);
    let chika = game.id(CHIKA);
    game.assert_card_identity(chika, CHIKA);
    game.add_to_stage(MemberArea::Center, chika);

    let mut aq_lives = Vec::new();
    for no in [AQ_LIVE_A, AQ_LIVE_B].iter().take(aq_count) {
        let id = game.new_id(no);
        game.assert_card_identity(id, no);
        game.assert_card_in_group(id, "Aqours", "under seed");
        game.state
            .player1
            .stage
            .place_under_card(MemberArea::Center, id);
        aq_lives.push(id);
    }
    let decoy = game.new_id(MUS_LIVE);
    game.assert_card_identity(decoy, MUS_LIVE);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(&game.db, decoy, Some("Aqours")),
        "precondition: decoy live is not Aqours"
    );
    game.state
        .player1
        .stage
        .place_under_card(MemberArea::Center, decoy);
    // Aqours MEMBER decoy: proves the live_card leg of the filter, not
    // just the group leg (a μ's live alone cannot discriminate them).
    let member_decoy = game.new_id(AQ_MEMBER);
    game.assert_card_identity(member_decoy, AQ_MEMBER);
    game.assert_card_in_group(member_decoy, "Aqours", "member decoy");
    assert!(
        game.db
            .get_card(member_decoy)
            .is_some_and(|c| c.is_member()),
        "precondition: member decoy really is a member card"
    );
    game.state
        .player1
        .stage
        .place_under_card(MemberArea::Center, member_decoy);

    let live = game.id(SET_LIVE);
    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);

    let mut saw_order = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "LiveStart chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectTarget { target, .. } if target == "order" => {
                saw_order = true;
                game.select_option(0);
            }
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectPosition { .. } => game.select_option(0),
            other => panic!("unexpected prompt in Chika LiveStart chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (
        Staged {
            chika,
            aq_lives,
            decoy,
            member_decoy,
        },
        saw_order,
    )
}

#[test]
fn chika_pb2_001_two_under_aqours_lives_to_deck_top_two_blades() {
    let mut game = TestGame::new(load_real_database());
    let (s, saw_order) = setup_walk(&mut game, 2);

    assert!(saw_order, "any-order prompt for two placed lives");
    let deck = &game.state.player1.main_deck.cards;
    assert_eq!(
        &deck[..2],
        s.aq_lives.as_slice(),
        "both under Aqours lives on the deck top in prompt order"
    );
    assert_eq!(
        game.state.player1.stage.under_cards[1].as_slice(),
        &[s.decoy, s.member_decoy][..],
        "only the μ's decoy remains under Chika (group filter)"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(s.chika),
        2,
        "1 blade per card placed (ライブ終了時まで、これによりデッキに置かれたカード1枚につき)"
    );
}

#[test]
fn chika_pb2_001_one_under_aqours_live_to_deck_top_one_blade() {
    let mut game = TestGame::new(load_real_database());
    let (s, _saw_order) = setup_walk(&mut game, 1);

    let deck = &game.state.player1.main_deck.cards;
    assert_eq!(
        *deck.first().unwrap(),
        s.aq_lives[0],
        "the single under Aqours live is on the deck top"
    );
    assert_eq!(
        game.state.player1.stage.under_cards[1].as_slice(),
        &[s.decoy, s.member_decoy][..],
        "decoy remains under Chika"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(s.chika),
        1,
        "exactly one blade for one placed card"
    );
}

#[test]
fn chika_pb2_001_no_under_aqours_lives_moves_nothing() {
    let mut game = TestGame::new(load_real_database());
    fill_decks_default(&mut game);
    let chika = game.id(CHIKA);
    game.assert_card_identity(chika, CHIKA);
    game.add_to_stage(MemberArea::Center, chika);
    let decoy = game.new_id(MUS_LIVE);
    game.assert_card_identity(decoy, MUS_LIVE);
    game.state
        .player1
        .stage
        .place_under_card(MemberArea::Center, decoy);
    let member_decoy = game.new_id(AQ_MEMBER);
    game.assert_card_identity(member_decoy, AQ_MEMBER);
    game.assert_card_in_group(member_decoy, "Aqours", "member decoy");
    game.state
        .player1
        .stage
        .place_under_card(MemberArea::Center, member_decoy);
    let deck_top_before = game.state.player1.main_deck.cards[0];

    let live = game.id(SET_LIVE);
    game.add_to_hand(live);
    game.advance_to_phase(Phase::LiveCardSetFirstAttacker);
    game.set_live_card(live);
    game.advance_to_phase(Phase::FirstAttackerPerformance);
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 16, "LiveStart chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectTarget { .. } => game.select_option(0),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectPosition { .. } => game.select_option(0),
            other => panic!("unexpected prompt in Chika LiveStart chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.stage.under_cards[1].as_slice(),
        &[decoy, member_decoy][..],
        "non-Aqours live AND Aqours member stay (group + live_card legs on 『すべての『Aqours』のライブカード』)"
    );
    assert_eq!(
        game.state.mods.get_blade_modifier(chika),
        0,
        "zero placed -> zero blades (per-unit count, not a flat grant)"
    );
    assert_eq!(
        game.state.player1.main_deck.cards[0], deck_top_before,
        "deck top unchanged"
    );
    assert!(
        !game.state.player1.main_deck.cards.contains(&decoy),
        "decoy never reached the deck"
    );
}
