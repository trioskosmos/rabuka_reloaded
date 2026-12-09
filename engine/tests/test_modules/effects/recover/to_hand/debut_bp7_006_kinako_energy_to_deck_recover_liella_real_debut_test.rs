//! `PL!SP-bp7-006-P` 桜小路きな子 ab#0 (登場, idx 1163):
//!
//!   エネルギー置き場にあるエネルギー1枚をエネルギーデッキに置いてもよい：自分の控え室にある
//!   『Liella!』のメンバーカード1枚を手札に加える。
//!
//! The baseline listed idx 1163 as covered-but-undriven: no test drove this 登場
//! through a real `ActionType::PlayMemberToStage`. These tests debut the member
//! and resolve the optional-cost → recovery chain.
//!
//! Load-bearing clauses pinned here:
//!   * the cost is OPTIONAL and moves one energy from the energy ZONE back to
//!     the energy DECK (not to the waitroom, not consumed);
//!   * 『Liella!』 filters the recovery — an equally legal 虹ヶ咲 member is not
//!     offered or taken;
//!   * 「1枚」 — exactly one member reaches the hand;
//!   * declining the optional cost skips both the energy move and the recovery.
//!
//! @covers PL!SP-bp7-006 trigger = 登場
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const KINAKO: &str = "PL!SP-bp7-006-P"; // 桜小路きな子, cost 15
const LIELLA_A: &str = "PL!SP-sd1-004-SD"; // 平安名すみれ, Liella!
const LIELLA_B: &str = "PL!SP-PR-003-PR"; // 澁谷かのん, Liella!
const NIJI: &str = "PL!N-bp1-001-R"; // 上原歩夢, 虹ヶ咲 — must not be offered
const FILLER: &str = "PL!-sd1-010-SD";

struct Fixture {
    game: TestGame,
    kinako: i16,
    liella_a: i16,
    liella_b: i16,
    niji: i16,
}

fn setup() -> Fixture {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    let kinako = game.id(KINAKO);
    game.assert_card_identity(kinako, KINAKO);
    let liella_a = game.new_id(LIELLA_A);
    let liella_b = game.new_id(LIELLA_B);
    let niji = game.new_id(NIJI);
    game.assert_card_in_group(liella_a, "Liella!", "eligible recovery");
    game.assert_card_in_group(liella_b, "Liella!", "second eligible recovery");
    game.assert_card_in_group(niji, "虹ヶ咲", "must be filtered out");
    // The 虹ヶ咲 decoy is seeded FIRST so a group-blind [0] answer takes it.
    game.state.player1.waitroom.cards.extend([niji, liella_a, liella_b]);

    game.add_to_hand(kinako);
    game.give_energy(20); // cost 15 + one to move back

    Fixture { game, kinako, liella_a, liella_b, niji }
}

/// Answer the debut chain: an optional energy-to-deck offer, then (on accept)
/// an energy selection, then the Liella!-member recovery choice.
fn resolve_chain(game: &mut TestGame, accept: bool, pick: usize) {
    let mut guard = 0;
    while game.has_pending_choice() && guard < 12 {
        guard += 1;
        match game.get_pending_choice() {
            Choice::SelectTarget { target, .. }
                if target == "pay_optional_cost:skip_optional_cost"
                    || target == "conditional_optional" =>
            {
                game.select_option(if accept { 1 } else { 0 });
            }
            Choice::SelectCard { zone, .. } if zone == "energy" => {
                game.select_indices(&[0]);
            }
            Choice::SelectCard { zone, .. } if zone == "discard" => {
                game.select_indices(&[pick]);
            }
            other => panic!("unexpected debut prompt: {other:?}"),
        }
    }
    assert!(
        !game.has_pending_choice(),
        "chain resolves completely. Got:\n{}",
        game.pending_choice_summary()
    );
}

/// Accepting moves one energy from the zone back to the deck and recovers one
/// Liella! member (never the 虹ヶ咲 decoy).
#[test]
fn real_debut_accept_moves_energy_to_deck_and_recovers_one_liella_member() {
    let Fixture { mut game, kinako, liella_a, liella_b, niji } = setup();
    let deck_before = game.state.player1.energy_deck.cards.len();
    let zone_before = game.state.player1.energy_zone.cards.len();

    game.play_to_stage(kinako, MemberArea::Center);
    assert!(
        game.has_pending_choice(),
        "the optional energy-to-deck cost must be offered. Got:\n{}",
        game.pending_choice_summary()
    );
    resolve_chain(&mut game, true, 0);

    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        deck_before + 1,
        "one energy returned to the energy deck"
    );
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        zone_before - 1,
        "the paid energy stays waited in the zone; only the returned card leaves it"
    );
    let hand = &game.state.player1.hand.cards;
    assert_eq!(hand.len(), 1, "メンバーカードを1枚 — exactly one in hand");
    assert!(
        hand.contains(&liella_a) || hand.contains(&liella_b),
        "the recovered member is Liella!"
    );
    assert!(
        !hand.contains(&niji),
        "『Liella!』 — the 虹ヶ咲 member is never taken, seeded first"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&niji),
        "the decoy stays in the waitroom"
    );
}

/// Declining the optional cost skips both the energy move and the recovery.
#[test]
fn real_debut_decline_skips_both_cost_and_recovery() {
    let Fixture { mut game, kinako, liella_a, liella_b, niji } = setup();
    let deck_before = game.state.player1.energy_deck.cards.len();

    game.play_to_stage(kinako, MemberArea::Center);
    assert!(game.has_pending_choice(), "precondition: the offer is open");
    resolve_chain(&mut game, false, 0);

    assert_eq!(
        game.state.player1.energy_deck.cards.len(),
        deck_before,
        "declining returns no energy to the deck"
    );
    let hand = &game.state.player1.hand.cards;
    assert!(
        hand.is_empty(),
        "declining the optional cost also skips the recovery: {hand:?}"
    );
    let _ = (liella_a, liella_b, niji);
}
