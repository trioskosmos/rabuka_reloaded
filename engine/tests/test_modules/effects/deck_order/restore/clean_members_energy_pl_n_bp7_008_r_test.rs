use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
const KOTORI_CLEAN: &str = "PL!-pb1-021-PR";

fn trigger_auto(game: &mut TestGame, cid: i16, trigger: AbilityTrigger, trigger_str: &str) {
    let card = game.db.get_card(cid).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some(trigger_str))
        .expect("card should have the requested trigger ability");
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        trigger,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(cid),
        None,
        None,
    );
    game.state.activating_card = Some(cid);
    game.state.process_pending_auto_abilities(&pid);
}

#[test]
fn pl_n_bp7_008_r_bottoms_only_non_blade_heart_members_and_activates_energy() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let emma = game.id("PL!N-bp7-008-R");
    let clean = game.id(KOTORI_CLEAN);
    let bladefill = game.id(FILLER);
    let bladefill2 = game.id("PL!-sd1-002-SD");
    game.state.player1.stage.stage[1] = emma;
    for cid in [bladefill, clean, bladefill2] {
        game.state.player1.waitroom.cards.push(cid);
    }
    let stock = game.id(FILLER);
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(stock);
    game.state.player1.main_deck.cards.push(stock);
    game.give_energy(4);
    game.state.player1.energy_zone.set_active_count(1);
    trigger_auto(&mut game, emma, AbilityTrigger::Debut, "登場");
    game.select_indices(&[0]);
    while game.has_pending_choice() {
        match game.pending_choice_type().as_deref() {
            Some("SelectCard") => game.select_indices(&[]),
            _ => break,
        }
    }
    assert_eq!(
        *game
            .state
            .player1
            .main_deck
            .cards
            .last()
            .expect("deck bottom holds the placed card"),
        clean,
        "placed card sits at the deck BOTTOM (push end)"
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&clean),
        "placed card left the waitroom"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&bladefill)
            && game.state.player1.waitroom.cards.contains(&bladefill2),
        "blade-heart holders are not eligible"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "1 card placed → 1 wait energy activated (1+1)"
    );
}

#[test]
fn pl_n_bp7_008_r_empty_waitroom_is_a_noop() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let emma = game.id("PL!N-bp7-008-R");
    let stock = game.id(FILLER);
    game.state.player1.stage.stage[1] = emma;
    game.state.player1.main_deck.cards.extend([stock, stock]);
    game.give_energy(4);
    game.state.player1.energy_zone.set_active_count(1);

    trigger_auto(&mut game, emma, AbilityTrigger::Debut, "登場");

    assert!(!game.has_pending_choice());
    assert_eq!(game.state.player1.main_deck.cards, [stock, stock].into());
    assert_eq!(game.state.player1.energy_zone.active_count(), 1);
}

// ---------------------------------------------------------------------------
// Real 登場 dispatch for the other print (trigger-path baseline idx 467)
// ---------------------------------------------------------------------------
//
// The tests above fire the ability with `trigger_auto_ability`. These drive it
// from an actual `play_to_stage` so 登場 hands the sequential compound effect
// over itself, and answer each prompt by its identity.

/// Play Emma from hand and resolve her debut prompts. Any two waitroom members
/// without a blade heart are bottomed in the offered order; ineligible cards
/// stay in the waitroom.
fn real_debut_with_clean_candidates() -> (TestGame, i16, i16, i16) {
    let mut game = TestGame::new(load_real_database());
    let emma = game.id("PL!N-bp7-008-P");
    game.assert_card_identity(emma, "PL!N-bp7-008-P");
    let clean_a = game.id(KOTORI_CLEAN);
    let clean_b = game.new_id(KOTORI_CLEAN);
    let bladefill = game.id(FILLER); // prints a blade heart — ineligible

    game.state.player1.waitroom.cards.extend([clean_a, clean_b, bladefill]);
    let stock = game.new_id(FILLER);
    game.state.player1.main_deck.cards.extend([stock, stock]);
    game.state.player1.hand.cards.push(emma);
    game.give_energy(20);

    game.play_to_stage(emma, MemberArea::Center);
    // The play itself may wait energy for its cost; pin the pre-ability
    // active count at the debut window before answering the prompts.
    game.state.player1.energy_zone.set_active_count(1);

    let mut saw_select = false;
    let mut saw_order = false;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(
            guard < 20,
            "debut prompts did not terminate:\n{}",
            game.pending_choice_summary()
        );
        match game.get_pending_choice() {
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            Choice::SelectCard { zone, .. } if zone == "discard" || zone == "waitroom" => {
                saw_select = true;
                let available = game.pending_choice_option_count().unwrap_or(0);
                assert!(
                    available >= 2,
                    "both clean members must be offered; got {available} options"
                );
                game.select_indices(&[0, 1]);
            }
            Choice::SelectTarget { target, .. } if target == "order" => {
                saw_order = true;
                game.select_indices(&[0, 1]);
            }
            other => panic!(
                "unexpected debut prompt: {other:?}\n{}",
                game.pending_choice_summary()
            ),
        }
    }
    assert!(saw_select, "the optional waitroom selection must be offered");
    assert!(saw_order, "『好きな順番で』 must offer a deck-order choice");
    (game, clean_a, clean_b, bladefill)
}

/// Two clean members go to the deck bottom and each activates one energy.
///
/// @covers PL!N-bp7-008 trigger = 登場
#[test]
fn real_debut_bottoms_clean_members_and_activates_energy() {
    let (game, clean_a, clean_b, bladefill) = real_debut_with_clean_candidates();
    let deck = &game.state.player1.main_deck.cards;
    assert!(
        deck[deck.len() - 2..].contains(&clean_a) && deck[deck.len() - 2..].contains(&clean_b),
        "both clean members sit at the deck bottom, got {deck:?}"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&bladefill),
        "a blade-heart holder is not eligible and stays in the waitroom"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        3,
        "one energy activated per bottomed card (1 + 2)"
    );
}

/// An empty waitroom makes the real 登場 arm a no-op — no prompt, no energy.
#[test]
fn real_debut_with_no_eligible_members_is_a_noop() {
    let mut game = TestGame::new(load_real_database());
    let emma = game.id("PL!N-bp7-008-P");
    let stock = game.id(FILLER);
    game.state.player1.main_deck.cards.extend([stock, stock]);
    game.state.player1.hand.cards.push(emma);
    game.give_energy(20);

    game.play_to_stage(emma, MemberArea::Center);
    game.state.player1.energy_zone.set_active_count(1);
    game.drain_choices_strict(&["SelectAutoAbility"], &[0]);

    assert_eq!(
        game.state.player1.main_deck.cards,
        [stock, stock].into(),
        "no cards are bottomed from an empty waitroom"
    );
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        1,
        "no card was bottomed, so no energy is activated"
    );
}
