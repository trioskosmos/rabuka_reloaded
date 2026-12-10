//! 松浦果南 `PL!S-bp3-003-R＋` 登場 (idx 132):
//! 「手札を1枚控え室に置いてもよい：カードを3枚引く。」— cost is a LIVE-card-only
//! optional hand discard (parsed `cost.card_type = live_card`).
//!
//! Driven by a REAL debut (`play_to_stage` in each test body). Branches:
//! pay (exact 3 drawn ids, live filtered-only), voluntary decline, no-live
//! colon-gate (no prompt at all), multi-live filtered-indices boundary,
//! and a staged-without-debut negative control.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const KANAN: &str = "PL!S-bp3-003-R＋";
const LIVE1: &str = "PL!-sd1-020-SD";
const LIVE2: &str = "PL!-sd1-019-SD";
const MEMBER_FODDER: &str = "PL!-sd1-010-SD";

struct Fixture {
    kanan: i16,
    deck_top3: Vec<i16>,
}

fn setup(game: &mut TestGame, hand_cards: &[&str]) -> Fixture {
    let filler = game.new_id(MEMBER_FODDER);
    fill_decks(game, filler);
    let kanan = game.new_id(KANAN);
    game.assert_card_identity(kanan, KANAN);
    assert_eq!(
        game.db.get_card(kanan).and_then(|c| c.cost),
        Some(11),
        "fixture: Kanan printed cost 11"
    );
    // Seed the top of P1's deck with three distinct known ids (draw order).
    let mut deck_top3 = Vec::new();
    for _ in 0..3 {
        let id = game.new_id(MEMBER_FODDER);
        deck_top3.push(id);
    }
    for (i, &id) in deck_top3.iter().enumerate() {
        game.state.player1.main_deck.cards.insert(i, id);
    }
    game.give_energy(20);
    game.add_to_hand(kanan);
    for no in hand_cards {
        let id = game.new_id(no);
        game.add_to_hand(id);
    }
    Fixture { kanan, deck_top3 }
}

fn hand_pos(game: &TestGame, card_no: &str) -> usize {
    game.state
        .player1
        .hand
        .cards
        .iter()
        .position(|&c| {
            game.db
                .get_card(c)
                .is_some_and(|card| card.card_no.as_ref() == card_no)
        })
        .unwrap_or_else(|| panic!("{card_no} must be in hand"))
}

/// Offered (card_id, card_indices) pairs on the pending SelectCard,
/// resolved through generated actions. The prompt carries a `live_card`
/// type filter, so members are hidden at generation. NOTE: generated
/// actions here carry COMPACTED indices (position among selectable
/// candidates), not raw hand slots — resolve picks by card_id.
fn offered_selects(game: &TestGame) -> Vec<(i16, Vec<usize>)> {
    use rabuka_engine::game_setup::generate_possible_actions;
    generate_possible_actions(&game.state)
        .iter()
        .filter(|a| a.action_type == rabuka_engine::game_setup::ActionType::ChoiceSelect)
        .filter_map(|a| {
            let p = a.parameters.as_ref()?;
            Some((
                p.card_id?,
                p.card_indices
                    .as_deref()
                    .map(|v| v.to_vec())
                    .unwrap_or_default(),
            ))
        })
        .collect()
}

fn pick_for(game: &TestGame, card_id: i16) -> Vec<usize> {
    offered_selects(game)
        .into_iter()
        .find(|(id, _)| *id == card_id)
        .map(|(_, idx)| idx)
        .unwrap_or_else(|| panic!("card {card_id} not offered"))
}

#[test]
fn debut_paying_live_discard_draws_three_seeded_cards() {
    let mut game = TestGame::new(load_real_database());
    let fx = setup(&mut game, &[LIVE1, MEMBER_FODDER]);
    let (deck_before, wait_before) = (
        game.state.player1.main_deck.cards.len(),
        game.state.player1.waitroom.cards.len(),
    );
    let live_id = game.state.player1.hand.cards[1];
    let live_pos = hand_pos(&game, LIVE1);

    game.play_to_stage(fx.kanan, MemberArea::Center);
    game.assert_select_card("hand", 1, true);
    let offered = offered_selects(&mut game);
    assert_eq!(
        offered.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        vec![live_id],
        "live-only cost: only the live is offered (member hidden by type filter)"
    );
    let _ = live_pos;
    let pick = pick_for(&game, live_id);
    game.select_indices(&pick);

    assert!(!game.has_pending_choice());
    assert_eq!(game.state.player1.stage.stage[MemberArea::Center as usize], fx.kanan);
    assert!(
        game.state.player1.waitroom.cards.contains(&live_id),
        "paid live is in the waitroom"
    );
    for id in &fx.deck_top3 {
        assert!(
            game.state.player1.hand.cards.contains(id),
            "seeded deck-top card drawn to hand"
        );
    }
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before - 3);
    assert_eq!(game.state.player1.waitroom.cards.len(), wait_before + 1);
}

#[test]
fn debut_declining_live_discard_draws_nothing() {
    let mut game = TestGame::new(load_real_database());
    let fx = setup(&mut game, &[LIVE1, MEMBER_FODDER]);
    let (deck_before, hand_before, wait_before) = (
        game.state.player1.main_deck.cards.len(),
        game.state.player1.hand.cards.clone(),
        game.state.player1.waitroom.cards.len(),
    );

    game.play_to_stage(fx.kanan, MemberArea::Center);
    game.assert_select_card("hand", 1, true);
    game.select_indices(&[]); // decline 「してもよい」

    game.drain_choices_strict(&[], &[]);
    // Kanan herself left hand for the stage; everything else is unchanged.
    let mut want_hand = hand_before.clone();
    want_hand.retain(|c| *c != fx.kanan);
    assert_eq!(game.state.player1.hand.cards, want_hand, "hand unchanged on decline (minus the played Kanan)");
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before);
    assert_eq!(game.state.player1.waitroom.cards.len(), wait_before);
}

#[test]
fn debut_with_no_live_in_hand_offeres_no_prompt() {
    let mut game = TestGame::new(load_real_database());
    let fx = setup(&mut game, &[MEMBER_FODDER, MEMBER_FODDER]);
    let (deck_before, wait_before) = (
        game.state.player1.main_deck.cards.len(),
        game.state.player1.waitroom.cards.len(),
    );

    game.play_to_stage(fx.kanan, MemberArea::Center);

    // Colon-gate: a live-only cost with no live in hand must not prompt.
    game.drain_choices_strict(&[], &[]);
    assert_eq!(game.state.player1.main_deck.cards.len(), deck_before, "nothing drawn");
    assert_eq!(game.state.player1.waitroom.cards.len(), wait_before, "nothing discarded");
    assert_eq!(game.state.player1.stage.stage[MemberArea::Center as usize], fx.kanan);
}

#[test]
fn debut_multi_live_filtered_indices_include_only_lives() {
    let mut game = TestGame::new(load_real_database());
    let fx = setup(&mut game, &[LIVE1, MEMBER_FODDER, LIVE2]);
    let live1_pos = hand_pos(&game, LIVE1);
    let live2_pos = hand_pos(&game, LIVE2);
    let live1_id = game.state.player1.hand.cards[live1_pos];
    let live2_id = game.state.player1.hand.cards[live2_pos];

    game.play_to_stage(fx.kanan, MemberArea::Center);
    game.assert_select_card("hand", 1, true);
    let mut got_ids: Vec<i16> = offered_selects(&mut game).into_iter().map(|(id, _)| id).collect();
    got_ids.sort_unstable();
    let mut want_ids = vec![live1_id, live2_id];
    want_ids.sort_unstable();
    assert_eq!(got_ids, want_ids, "both lives offered, member fodder excluded");

    let pick = pick_for(&game, live2_id);
    game.select_indices(&pick);
    assert!(!game.has_pending_choice());
    assert!(game.state.player1.waitroom.cards.contains(&live2_id), "chosen live paid");
    assert!(game.state.player1.hand.cards.iter().any(|&c| c != live2_id));
    let _ = live1_pos;
}

#[test]
fn staged_without_debut_draws_nothing() {
    // Negative control: Kanan direct-assigned to stage never debuts, so
    // playing an unrelated member draws nothing.
    let mut game = TestGame::new(load_real_database());
    let fx = setup(&mut game, &[LIVE1]);
    game.state.player1.stage.stage[MemberArea::LeftSide as usize] = fx.kanan;
    game.state.player1.hand.cards.retain(|c| *c != fx.kanan);
    let other = game.new_id(MEMBER_FODDER);
    game.add_to_hand(other);
    let deck_before = game.state.player1.main_deck.cards.len();

    game.play_to_stage(other, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "no debut, no draw"
    );
}
