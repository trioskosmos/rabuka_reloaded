//! Q301 — 西木野真姫 `PL!-sd1-006-SD` 登場 × 錯覚CROSSROADS `PL!-bp6-024-L` 常時.
//!
//! Maki's 登場 reveals a live from hand, takes one success-zone card to hand,
//! then places the revealed card into the success zone. When the revealed card
//! is CROSSROADS, its 常時 offers to put a waitroom 『μ's』 live there instead.
//! Q301 answers はい and adds: 「錯覚CROSSROADSは非公開状態に戻り、手札に残る形に
//! なります。」 — so the replacement card goes to the success zone while
//! CROSSROADS itself returns to the hand in a CONCEALED state.
//!
//! Both cards' final zones are pinned, and the revealed-card buffers are checked
//! empty so "concealed" is an observable fact rather than a comment.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::game_setup::ActionType;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

const MAKI: &str = "PL!-sd1-006-SD";
const CROSSROADS: &str = "PL!-bp6-024-L";
/// A μ's live in the waitroom — the replacement target.
const MUSE_LIVE: &str = "PL!-bp3-019-L";
/// The card already in the success zone that Maki's effect takes to hand.
const SUCCESS_CARD: &str = "PL!SP-sd1-023-SD";

fn setup(game: &mut TestGame) -> (i16, i16, i16, i16) {
    let maki = game.id(MAKI);
    let crossroads = game.id(CROSSROADS);
    game.assert_card_identity(maki, MAKI);
    game.assert_card_identity(crossroads, CROSSROADS);
    game.assert_card_type(crossroads, "live_card", "CROSSROADS is a live card");

    let muse = game.id(MUSE_LIVE);
    let success = game.id(SUCCESS_CARD);
    game.assert_card_in_group(muse, "μ's", "the replacement must be a μ's live");
    game.assert_card_type(muse, "live_card", "the replacement is a live card");

    game.add_to_hand(maki);
    game.add_to_hand(crossroads);
    game.add_to_discard(muse);
    game.state.player1.success_live_card_zone.cards.push(success);
    game.give_energy(9);

    (maki, crossroads, muse, success)
}

/// Reveal exactly `card_id` from the optional hand-live choice, answering by
/// generated action identity rather than by ordinal.
fn reveal_from_hand(game: &mut TestGame, card_id: i16) {
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            card_type,
            count,
            allow_skip,
            ..
        } => {
            assert_eq!(zone, "hand", "Maki reveals from hand");
            assert_eq!(card_type.as_deref(), Some("live_card"));
            assert_eq!(*count, 1);
            assert!(*allow_skip, "the reveal is optional");
        }
        other => panic!("Q301: expected Maki's hand-live reveal, got {other:?}"),
    }
    let action = game
        .generated_actions()
        .into_iter()
        .find(|a| {
            a.action_type == ActionType::ChoiceSelect
                && a.parameters.as_ref().and_then(|p| p.card_id) == Some(card_id)
                && a.parameters.as_ref().and_then(|p| p.disabled) != Some(true)
        })
        .expect("generated action for the revealed live");
    let idx = action
        .parameters
        .as_ref()
        .and_then(|p| p.card_index)
        .expect("physical hand index");
    TurnEngine::resume_with_choice(&mut game.state, None, Some(vec![idx].into()))
        .expect("reveal the live card");
}

/// Count every zone a card could occupy. A card in exactly one zone means no
/// duplicate/stranded copy was left behind by the replacement.
fn zone_occurrences(game: &TestGame, card_id: i16) -> usize {
    let zones: [&[i16]; 7] = [
        game.state.player1.hand.cards.as_slice(),
        game.state.player1.waitroom.cards.as_slice(),
        game.state.player1.live_card_zone.cards.as_slice(),
        game.state.player1.success_live_card_zone.cards.as_slice(),
        game.state.player1.stage.stage.as_slice(),
        game.state.revealed_cards.as_slice(),
        game.state.revealed_cost_cards.as_slice(),
    ];
    zones
        .into_iter()
        .flat_map(|cards| cards.iter().filter(|candidate| **candidate == card_id))
        .count()
}

/// Q301 — accepting CROSSROADS' replacement: the waitroom μ's live goes to the
/// success zone, the old success card comes to hand, and CROSSROADS returns
/// concealed to hand (not to the waitroom).
#[test]
fn q301_crossroads_replacement_returns_crossroads_concealed_to_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (maki, crossroads, muse, success) = setup(&mut game);

    game.play_to_stage(maki, MemberArea::Center);
    reveal_from_hand(&mut game, crossroads);

    // The 常時 replacement prompt must exist and filter to the μ's live.
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            card_type,
            count,
            group,
            ..
        } => {
            assert_eq!(zone, "discard", "the replacement source is the waitroom");
            assert_eq!(card_type.as_deref(), Some("live_card"));
            assert_eq!(*count, 1);
            assert_eq!(group.as_deref(), Some("μ's"));
        }
        other => panic!("Q301: expected the CROSSROADS replacement choice, got {other:?}"),
    }
    game.select_indices(&[0]); // accept the replacement

    assert_eq!(
        game.pending_choice_type(),
        None,
        "the effect must fully resolve: {}",
        game.pending_choice_summary()
    );

    // The two moved cards: old success → hand, μ's live → success zone.
    assert!(
        game.state.player1.hand.cards.contains(&success),
        "the old success-zone card must be taken into hand"
    );
    assert!(
        !game.state.player1.success_live_card_zone.cards.contains(&success),
        "the old card must have left the success zone"
    );
    assert!(
        game.state.player1.success_live_card_zone.cards.contains(&muse),
        "the waitroom μ's live must have gone to the success zone"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&muse),
        "the replacement card must have left the waitroom"
    );

    // Q301's decisive claims: CROSSROADS is back in hand, concealed, exactly once.
    assert!(
        game.state.player1.hand.cards.contains(&crossroads),
        "Q301: CROSSROADS returns to the hand — found zones: hand={:?} wait={:?} \
         success={:?} live={:?} revealed={:?} revealed_cost={:?}",
        game.state.player1.hand.cards,
        game.state.player1.waitroom.cards,
        game.state.player1.success_live_card_zone.cards,
        game.state.player1.live_card_zone.cards,
        game.state.revealed_cards,
        game.state.revealed_cost_cards
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&crossroads),
        "Q301: CROSSROADS must NOT be in the waitroom"
    );
    assert!(
        !game.state.player1.success_live_card_zone.cards.contains(&crossroads),
        "Q301: the replacement replaced the success-zone placement"
    );
    assert!(
        !game.state.revealed_cards.contains(&crossroads)
            && !game.state.revealed_cost_cards.contains(&crossroads),
        "Q301: CROSSROADS must be concealed again"
    );
    for card_id in [maki, crossroads, muse, success] {
        assert_eq!(
            zone_occurrences(&game, card_id),
            1,
            "Q301: card {card_id} must exist in exactly one zone after the replacement"
        );
    }
}

/// Q301 control — declining the replacement still places CROSSROADS in the
/// success zone. This is the branch Q301 is contrasted against, and it proves
/// the prompt in the main test is genuinely the CROSSROADS 常時 replacement.
#[test]
fn q301_declining_replacement_places_crossroads_in_success_zone() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let (maki, crossroads, muse, success) = setup(&mut game);

    game.play_to_stage(maki, MemberArea::Center);
    reveal_from_hand(&mut game, crossroads);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "the replacement prompt must be offered before declining"
    );
    game.select_indices(&[]); // decline

    assert_eq!(game.pending_choice_type(), None, "control must fully resolve");
    assert!(
        game.state.player1.success_live_card_zone.cards.contains(&crossroads),
        "without the replacement, CROSSROADS goes to the success zone"
    );
    assert!(
        game.state.player1.hand.cards.contains(&success),
        "Maki's take-to-hand still happens"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&muse),
        "the μ's live stays in the waitroom when the replacement is declined"
    );
    assert_eq!(zone_occurrences(&game, crossroads), 1, "no duplicate CROSSROADS");
}
