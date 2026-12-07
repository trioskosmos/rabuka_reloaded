/// PL!SP-bp5-005-P 葉月 恋, ab#1 (自動・ターン1回):
/// 自分のメインフェイズの間、自分のカードが1枚以上いずれかの領域から控え室に置かれるたび、
/// Eを支払ってもよい。そうした場合、それらのカードの中から1枚手札に加える。
///
/// The "those cards → hand" step is resolved through the `direct_take` branch,
/// which used to take the cards out of the WAITROOM only. A card that was
/// already back in hand (the audit_1D6A4Q g2 state — the ability had already
/// returned it once, then a second copy of the ability fired on the same
/// trigger) was therefore added a SECOND time: the hand held the same id twice,
/// which later surfaced as two stage slots with one id and a formation-prompt
/// loop. The take now removes the card from whichever zone holds it.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::game_state::Phase;

const REN: &str = "PL!SP-bp5-005-P";
const FILLER: &str = "PL!-sd1-010-SD";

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

    // The audit state: the trigger card is ALREADY in hand when the ability
    // resolves, because an earlier resolution of the same trigger returned it.
    game.state.player1.hand.cards.push(ren);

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

    // Accept the E cost. The direct-take branch then re-adds "those cards".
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
    assert!(
        offered,
        "precondition: Ren's 自動 must offer the E-cost gate (otherwise this test \
         never reaches the those-cards move it is guarding)"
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
