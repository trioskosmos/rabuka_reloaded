//! 矢澤にこ `PL!-bp8-009-R＋` ab#1 (起動, idx 51) — 4-print family.
//!
//! 「起動 ターン2回 E E：自分の手札からメンバーカード1枚をこのメンバーの下に置く。」
//!
//! Driven through a REAL `ActionType::UseAbility` activation. Two members are
//! seeded in hand so the engine must prompt (no "only one candidate" shortcut),
//! and the assertions pin that exactly one card leaves the hand into NICO's
//! own under-card stack — not the other stage slot's stack. The E E cost is
//! checked as an active-energy delta of two.
//!
//! `TestGame::id()` CONSUMES a distinct pool id per call, so the staged card
//! ids are returned from the fixture helper and reused verbatim; re-resolving
//! a card number here would assert against a different instance.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const NICO: &str = "PL!-bp8-009-R＋"; // 矢澤にこ, cost 11; 起動 is ab#1
const ABILITY_INDEX: usize = 1;
const HAND_A: &str = "PL!-sd1-010-SD"; // 高坂穂乃果, member
const HAND_B: &str = "PL!-sd1-002-SD"; // 絢瀬絵里, member
const FILLER: &str = "PL!-sd1-010-SD";

struct Fixture {
    game: TestGame,
    nico: i16,
    a: i16,
    b: i16,
}

fn stage_nico() -> Fixture {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nico = game.id(NICO);
    game.assert_card_identity(nico, NICO);
    let a = game.id(HAND_A);
    let b = game.id(HAND_B);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    game.state.player1.stage.stage[MemberArea::Center.to_index()] = nico;
    game.state.player1.hand.cards.extend([a, b]);
    game.give_energy(10);
    Fixture { game, nico, a, b }
}

#[test]
fn activation_places_one_hand_member_under_nico_only() {
    let Fixture { mut game, nico, a, b } = stage_nico();
    let energy0 = game.state.player1.energy_zone.active_count();

    game.activate_ability_index(nico, ABILITY_INDEX);
    match game.get_pending_choice() {
        Choice::SelectCard {
            zone,
            count,
            card_type,
            ..
        } => {
            assert_eq!(zone, "hand", "the source is the hand");
            assert_eq!(*count, 1, "メンバーカード1枚");
            assert_eq!(
                card_type.as_deref(),
                Some("member_card"),
                "only member cards can go under Nico"
            );
        }
        _other => panic!(
            "expected a hand SelectCard for the under-member placement, got {}",
            game.pending_choice_summary()
        ),
    }
    game.select_indices(&[0]);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        energy0 - 2,
        "E E — the printed two-energy cost"
    );
    let hand = &game.state.player1.hand.cards;
    assert_eq!(hand.len(), 1, "1枚 — exactly one member leaves the hand");
    assert!(hand.contains(&b), "the unselected member remains in hand");
    let under = &game.state.player1.stage.under_cards[MemberArea::Center.to_index()];
    assert_eq!(under.len(), 1, "one card was placed under Nico");
    assert!(under.contains(&a), "the selected member is under NICO");
    assert!(
        game.state.player1.stage.under_cards[MemberArea::LeftSide.to_index()].is_empty(),
        "このメンバーの下 — another stage slot must not receive the card"
    );
}

#[test]
fn an_empty_hand_places_nothing() {
    let Fixture { mut game, nico, a: _, b: _ } = stage_nico();
    game.state.player1.hand.cards.clear();
    game.activate_ability_index(nico, ABILITY_INDEX);

    assert!(
        !game.has_pending_choice(),
        "no hand member must not produce an empty selection prompt"
    );
    assert!(
        game.state.player1.stage.under_cards[MemberArea::Center.to_index()].is_empty(),
        "nothing is placed under Nico when the hand has no member"
    );
}
