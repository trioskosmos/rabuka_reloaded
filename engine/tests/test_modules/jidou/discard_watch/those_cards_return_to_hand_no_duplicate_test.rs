/// PL!SP-bp5-005-P 葉月 恋, ab#1 (自動・ターン1回):
/// 自分のメインフェイズの間、自分のカードが1枚以上いずれかの領域から控え室に置かれるたび、
/// Eを支払ってもよい。そうした場合、それらのカードの中から1枚手札に加える。
///
/// "Those cards" are the cards the trigger put into the WAITROOM, so the
/// take only resolves while such a card is still there. The `direct_take`
/// branch used to search the WAITROOM only, so a card that was already back
/// in hand (the audit_1D6A4Q g2 state — the ability had already returned it
/// once, then a second copy of the ability fired on the same trigger) was
/// added a SECOND time: the hand held the same id twice, which later
/// surfaced as two stage slots with one id and a formation-prompt loop.
///
/// Two independent guards keep that from happening now:
///  - the take removes the card from whichever zone holds it, and
///  - the condition itself rejects a moved card that provably sits in a
///    zone other than the waitroom (`zone_holding`), so a second resolution
///    on the same event finds "those cards" empty and does not even offer
///    the E-cost gate.
///
/// Both halves are asserted below: the first fire returns the card exactly
/// once, and the second fire on the SAME event offers no gate and adds
/// nothing.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::Phase;

const REN: &str = "PL!SP-bp5-005-P";
const FILLER: &str = "PL!-sd1-010-SD";

/// Fire Ren's 自動 for the already-recorded `moved` batch and answer every
/// prompt. Returns whether the E-cost gate was offered.
fn fire_ren_auto(game: &mut TestGame, ren: i16) -> bool {
    let card = game.db.get_card(ren).expect("Ren card").clone();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some("自動"))
        .expect("Ren has a 自動 ability");
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        AbilityTrigger::Auto,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(ren),
        Some(smallvec::smallvec![ren]),
        None,
    );
    game.state.activating_card = Some(ren);
    game.state.process_pending_auto_abilities(&pid);

    let mut offered = false;
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        guard += 1;
        match game.get_pending_choice().clone() {
            Choice::SelectTarget {
                ref target,
                ref options,
                ..
            } if target == "conditional_optional" => {
                offered = true;
                let pick = options
                    .as_ref()
                    .and_then(|o| o.iter().position(|s| s == "Pay"))
                    .unwrap_or(0);
                game.select_choice_option(pick);
            }
            _ => game.select_choice_option(0),
        }
    }
    offered
}

#[test]
fn those_cards_to_hand_does_not_duplicate_a_card_already_in_hand() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());
    let ren = game.new_id(REN);
    let filler = game.id(FILLER);

    game.state.player1.main_deck.cards.clear();
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.give_energy(6);
    game.state.current_phase = Phase::Main;

    // A real trigger: the card was just put into the waitroom, so it IS one
    // of "those cards" and the ability must be able to take it back.
    game.state.player1.waitroom.cards.push(ren);

    assert!(
        fire_ren_auto(&mut game, ren),
        "precondition: Ren's 自動 must offer the E-cost gate while the card \
         is still in the waitroom (otherwise this test never reaches the \
         those-cards move it is guarding)"
    );

    let copies_after_first = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .filter(|&&c| c == ren)
        .count();
    assert_eq!(
        copies_after_first, 1,
        "the card returns to hand exactly once; hand={:?} waitroom={:?}",
        game.state.player1.hand.cards, game.state.player1.waitroom.cards
    );

    // A second copy of the ability resolves on the SAME event. The card is in
    // hand now, i.e. no longer one of "those cards" (they were the cards put
    // into the waitroom), so there is nothing to add and no cost to pay.
    assert!(
        !fire_ren_auto(&mut game, ren),
        "a second resolution on the same event must not offer the E-cost gate: \
         the waitroom no longer holds any of 'those cards'"
    );

    let copies = game
        .state
        .player1
        .hand
        .cards
        .iter()
        .filter(|&&c| c == ren)
        .count();
    assert_eq!(
        copies, 1,
        "the card returns to hand once, never a second copy; hand={:?}",
        game.state.player1.hand.cards
    );
}
