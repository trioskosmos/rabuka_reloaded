//! PL!S-cl1-003-CL 松浦果南 — 起動, a self-cost retrieval with a 『Aqours』 group filter.
//!
//! {{kidou.png|起動}}このメンバーをステージから控え室に置く：自分の控え室から『Aqours』の
//! カードを1枚手札に加える。
//!
//! The cost and the recovery are the shared 「このメンバーをステージから控え室に置く：
//! 自分の控え室からメンバーカードを1枚手札に加える」 pattern that 29 other printings use
//! (PL!-pb1-019-N, PL!S-bp6-014-N, …). What is unique to this printing is the 『Aqours』
//! group filter on the retrieved card, and a group filter is exactly the kind of clause a
//! shared-mechanic test cannot see: the 29-card text's tests only ever stage matching
//! members, so dropping the filter entirely would pass them all.
//!
//! The discriminator stages a NON-Aqours card in the 控え室 FIRST (so it is the first
//! candidate if the filter is dropped) and an Aqours card second. The cost also puts
//! 果南 herself — an Aqours member — into the 控え室, so she is a legal target for her own
//! retrieval (the print does not say 他の); the assertions therefore check the SET of what
//! left the 控え室 and what arrived in hand, not a specific instance.
use crate::helpers::*;

const KANAN: &str = "PL!S-cl1-003-CL";
/// Aqours, cost 4 — the intended retrieval target.
const AQOURS_TARGET: &str = "PL!S-sd1-019-SD";
/// μ's, cost 4 — fails the group gate and nothing else.
const NON_AQOURS: &str = "PL!-sd1-010-SD";

fn card_no_of(game: &TestGame, id: i16) -> String {
    game.db.get_card(id).unwrap().card_no.to_string()
}

fn is_aqours(game: &TestGame, id: i16) -> bool {
    rabuka_engine::ability::util::card_matches_group_str(&game.db, id, Some("Aqours"))
}

#[test]
fn cl1_003_kanan_self_cost_retrieves_only_an_aqours_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id(NON_AQOURS);
    fill_decks(&mut game, filler);

    let kanan = game.id(KANAN);
    let aqours_target = game.id(AQOURS_TARGET);
    let non_aqours = game.id(NON_AQOURS);
    game.assert_card_identity(kanan, KANAN);

    // The non-Aqours card is FIRST in the 控え室: if the 『Aqours』 filter were dropped it
    // would be the first candidate, and a `select_indices(&[0])` answer would take it.
    game.state.player1.waitroom.cards.push(non_aqours);
    game.state.player1.waitroom.cards.push(aqours_target);

    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.player1.hand.cards.push(kanan);
    game.give_energy(20);
    game.play_to_stage(kanan, rabuka_engine::zones::MemberArea::Center);
    game.drain_auto_ability_choices();

    game.activate_ability(kanan);
    // The retrieval is a SelectCard over the 控え室. 果南 joins the pool when her cost
    // runs, so the candidate list is filtered to Aqours members only.
    assert!(
        game.has_pending_choice(),
        "the 控え室 retrieval must prompt (three cards are in the 控え室 once the cost \
         has moved 果南 there)"
    );
    game.drain_choices_strict(&["SelectCard"], &[0]);
    game.drain_auto_ability_choices();

    // Exactly one card left the 控え室 into hand.
    let hand: Vec<i16> = game.state.player1.hand.cards.iter().copied().collect();
    assert_eq!(
        hand.len(),
        1,
        "the retrieval adds exactly one card to hand, hand={:?}",
        hand.iter().map(|&c| card_no_of(&game, c)).collect::<Vec<_>>()
    );
    let taken = hand[0];
    assert!(
        is_aqours(&game, taken),
        "the retrieved card must satisfy the printed 『Aqours』 filter, got {}",
        card_no_of(&game, taken)
    );

    // The cost moved 果南 herself to the 控え室 (she is Aqours, so she was also a legal
    // retrieval target — the print does not say 他の).
    let waitroom: Vec<i16> = game.state.player1.waitroom.cards.iter().copied().collect();
    assert!(
        waitroom.contains(&kanan),
        "the 起動 cost puts 果南 herself in the 控え室, waitroom={:?}",
        waitroom
            .iter()
            .map(|&c| card_no_of(&game, c))
            .collect::<Vec<_>>()
    );
    // The non-Aqours card must be untouched: still in the 控え室, never in hand.
    assert!(
        waitroom.contains(&non_aqours),
        "the non-Aqours card is not a legal retrieval target and must stay in the 控え室"
    );
    assert_ne!(
        taken, non_aqours,
        "a non-Aqours card was retrieved — the 『Aqours』 group filter is not applied"
    );
    assert_eq!(
        game.state.player1.hand.cards.contains(&non_aqours),
        false,
        "the non-Aqours candidate stays out of hand entirely"
    );
}
