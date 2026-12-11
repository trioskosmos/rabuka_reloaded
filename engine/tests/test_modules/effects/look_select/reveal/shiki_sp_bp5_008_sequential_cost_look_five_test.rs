//! 若菜四季 `PL!SP-bp5-008-R` ab#0 (登場, idx 252 — Anniversary2026 QA):
//! optional sequential cost (wait self + discard 1 from hand); look
//! at top 5, may reveal/take 1 『Liella!』 member cost ≥ 9 to hand,
//! rest to waitroom. (Eli/Izumi sequential-look shape, Liella! leg.)

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const SHIKI: &str = "PL!SP-bp5-008-R"; // cost 4
const LIELLA9: &str = "PL!SP-bp2-006-R\u{ff0b}"; // Kanon, Liella! cost 10
const AQUORS15: &str = "PL!S-bp5-009-R"; // Ruby, Aqours cost 15 (wrong group)
const FILLER: &str = "PL!-sd1-010-SD";

fn setup_debut(game: &mut TestGame, top5: Vec<i16>) -> (i16, i16, i16, i16) {
    fill_decks_default(game);
    let below = game.id(FILLER);
    game.state.player1.main_deck.cards.clear();
    for id in &top5 {
        game.state.player1.main_deck.cards.push(*id);
    }
    game.state.player1.main_deck.cards.push(below);
    let filler = game.id(FILLER);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }

    let shiki = game.id(SHIKI);
    game.assert_card_identity(shiki, SHIKI);
    game.assert_card_cost(shiki, 4);
    let fodder = game.id(FILLER);
    let spare = game.id(FILLER);
    game.add_to_hand(shiki);
    game.add_to_hand(fodder);
    game.add_to_hand(spare);
    game.give_energy(10);
    game.play_to_stage(shiki, MemberArea::Center);
    (shiki, fodder, spare, below)
}

fn answer_chain(
    game: &mut TestGame,
    pay: bool,
    fodder: i16,
    want: Option<i16>,
) -> (bool, bool, Option<usize>) {
    let mut saw_cost = false;
    let mut saw_look = false;
    let mut look_options: Option<usize> = None;
    let mut guard = 0;
    while game.has_pending_choice() {
        guard += 1;
        assert!(guard <= 12, "Shiki debut chain did not terminate");
        match game.get_pending_choice().clone() {
            Choice::SelectCard { zone, filtered_indices, .. } if zone == "hand" => {
                saw_cost = true;
                if pay {
                    let pos = match &filtered_indices {
                        Some(fi) => fi
                            .iter()
                            .position(|&hi| {
                                game.state.player1.hand.cards.get(hi) == Some(&fodder)
                            })
                            .expect("fodder must be among offered options"),
                        None => game
                            .state
                            .player1
                            .hand
                            .cards
                            .iter()
                            .position(|&c| c == fodder)
                            .expect("fodder in hand"),
                    };
                    game.select_indices(&[pos]);
                } else {
                    game.select_indices(&[]);
                }
            }
            Choice::SelectCard { zone, filtered_indices, .. } if zone == "looked_at" => {
                saw_look = true;
                look_options = Some(game.pending_choice_option_count().unwrap_or(0));
                match want {
                    Some(w) => {
                        let pos = match &filtered_indices {
                            Some(fi) => fi
                                .iter()
                                .position(|&li| {
                                    game.state.looked_at_cards.get(li) == Some(&w)
                                })
                                .expect("chosen card must be among offered options"),
                            None => game
                                .state
                                .looked_at_cards
                                .iter()
                                .position(|&c| c == w)
                                .expect("chosen card among looked-at five"),
                        };
                        game.select_indices(&[pos]);
                    }
                    None => game.select_indices(&[]),
                }
            }
            Choice::SelectAutoAbility { .. } => game.select_indices(&[0]),
            other => panic!("unexpected prompt in Shiki debut chain: {other:?}"),
        }
    }
    game.drain_choices_strict(&[], &[]);
    (saw_cost, saw_look, look_options)
}

#[test]
fn shiki_pay_looks_five_takes_liella_cost10_revealed() {
    let mut game = TestGame::new(load_real_database());
    let target = game.id(LIELLA9);
    game.assert_card_identity(target, LIELLA9);
    assert_eq!(game.db.get_card(target).and_then(|c| c.cost), Some(10));
    let wrong_group = game.id(AQUORS15); // Aqours cost 15 — fails the group leg
    let f1 = game.id(FILLER);
    let f2 = game.id("PL!-sd1-001-SD");
    let f3 = game.id("PL!-sd1-002-SD");
    let top5 = vec![wrong_group, f1, target, f2, f3];

    let (shiki, fodder, spare, below) = setup_debut(&mut game, top5.clone());
    let (saw_cost, saw_look, options) = answer_chain(&mut game, true, fodder, Some(target));

    assert!(saw_cost, "optional discard cost offered");
    assert!(saw_look, "paying opens the look-5 prompt");
    assert_eq!(
        options,
        Some(1),
        "exactly one selectable: the Liella! cost>=9 member (Aqours cost15 fails group)"
    );
    assert_eq!(
        game.state.mods.get_orientation_modifier(shiki),
        Some("wait"),
        "wait leg of the cost paid"
    );
    assert!(
        game.state.player1.hand.cards.contains(&target),
        "the Liella! cost-10 member revealed into hand"
    );
    assert!(
        game.state.player1.hand.cards.contains(&spare),
        "spare hand card kept"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&fodder),
        "discard cost paid"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&wrong_group),
        "the wrong-group cost-15 member goes to the waitroom with the rest"
    );
    assert!(
        game.state.player1.main_deck.cards.contains(&below),
        "sixth deck card untouched"
    );
}

/// Cost leg + exact bound (idx 252, Anniversary2026 QA): a Liella!
/// member printed at EXACTLY cost 9 is eligible (「コスト9以上」).
#[test]
fn shiki_pay_takes_liella_at_exactly_cost_nine() {
    let mut game = TestGame::new(load_real_database());
    let nine = game.id("PL!SP-bp1-013-PR"); // Liella!, printed cost 9
    game.assert_card_identity(nine, "PL!SP-bp1-013-PR");
    game.assert_card_cost(nine, 9);
    let wrong_group = game.id(AQUORS15);
    let f1 = game.id(FILLER);
    let f2 = game.id("PL!-sd1-001-SD");
    let f3 = game.id("PL!-sd1-002-SD");
    let top5 = vec![wrong_group, f1, nine, f2, f3];

    let (_shiki, fodder, _spare, _below) = setup_debut(&mut game, top5);
    let (saw_cost, saw_look, options) = answer_chain(&mut game, true, fodder, Some(nine));

    assert!(saw_cost && saw_look, "cost paid and look opened");
    assert_eq!(options, Some(1), "exactly the cost-9 Liella! member is selectable");
    assert!(
        game.state.player1.hand.cards.contains(&nine),
        "cost exactly 9 satisfies 「コスト9以上」: taken revealed"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&wrong_group),
        "wrong-group cost-15 still rejected"
    );
}

/// Cost leg negative (idx 252): a Liella! member BELOW cost 9
/// (printed cost 5) is not selectable — with no other eligible
/// card, the whole look mills to the waitroom.
#[test]
fn shiki_liella_below_cost_nine_not_selectable() {
    let mut game = TestGame::new(load_real_database());
    let five = game.id("PL!SP-PR-005-PR"); // Liella!, printed cost 5
    game.assert_card_identity(five, "PL!SP-PR-005-PR");
    game.assert_card_cost(five, 5);
    let wrong_group = game.id(AQUORS15);
    let f1 = game.id(FILLER);
    let f2 = game.id("PL!-sd1-001-SD");
    let f3 = game.id("PL!-sd1-002-SD");
    let top5 = vec![wrong_group, f1, five, f2, f3];

    let (shiki, fodder, spare, _below) = setup_debut(&mut game, top5.clone());
    let (saw_cost, _saw_look, options) = answer_chain(&mut game, true, fodder, None);

    assert!(saw_cost, "cost offered and paid");
    assert!(
        matches!(options, None | Some(0)),
        "Liella! cost-5 fails the >=9 bound and Aqours fails the group leg: nothing selectable, got {options:?}"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&five),
        "below-bound Liella! member NOT taken"
    );
    assert!(
        game.state.player1.hand.cards.contains(&spare),
        "spare kept (cost paid, nothing taken)"
    );
    for &milled in &top5 {
        assert!(
            game.state.player1.waitroom.cards.contains(&milled),
            "all five looked cards milled when nothing is eligible"
        );
    }
    assert_eq!(
        game.state.mods.get_orientation_modifier(shiki),
        Some("wait"),
        "cost was still paid (wait leg)"
    );
}

#[test]
fn shiki_decline_skips_wait_discard_and_look() {
    let mut game = TestGame::new(load_real_database());
    let target = game.id(LIELLA9);
    let top5 = vec![
        target,
        game.id(FILLER),
        game.id("PL!-sd1-001-SD"),
        game.id("PL!-sd1-002-SD"),
        game.id("PL!-sd1-003-SD"),
    ];
    let (shiki, fodder, spare, _below) = setup_debut(&mut game, top5);
    let deck_before = game.state.player1.main_deck.cards.len();

    let (saw_cost, saw_look, options) = answer_chain(&mut game, false, fodder, None);

    assert!(saw_cost, "cost offered before declining");
    assert!(!saw_look, "declining skips the look entirely");
    assert_eq!(options, None, "no look prompt offered");
    assert!(
        game.state.mods.get_orientation_modifier(shiki).is_none(),
        "declined wait leg: Shiki stays active"
    );
    assert!(
        game.state.player1.hand.cards.contains(&fodder)
            && game.state.player1.hand.cards.contains(&spare),
        "hand cards kept on decline"
    );
    assert_eq!(
        game.state.player1.main_deck.cards.len(),
        deck_before,
        "deck untouched on decline"
    );
}
