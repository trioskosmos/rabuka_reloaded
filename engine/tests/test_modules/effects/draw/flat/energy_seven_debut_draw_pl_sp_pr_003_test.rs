use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

/// 澁谷かのん `PL!SP-PR-003-PR` (登場):
///   自分のエネルギーが7枚以上ある場合、カードを1枚引く。
/// The same printed ability is shared by `PL!SP-PR-007-PR` (葉月 恋) and
/// `PL!SP-PR-010-PR` (若菜四季), so one print is enough (§ one test per unique text).
///
/// The gate reads the ENERGY ZONE count, so the observable is deck depletion plus
/// the identity of the card that reached hand. The debut is fired through
/// `fire_trigger` with the card already staged: playing it with `play_to_stage`
/// would spend its own energy cost first and move the count under the gate.
const KANON: &str = "PL!SP-PR-003-PR";

/// Returns (cards drawn, whether the pinned top card reached hand).
fn debut_draw(self_energy: usize, opponent_energy: usize) -> (usize, bool) {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanon = game.id(KANON);
    game.assert_card_identity(kanon, KANON);
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.add_to_stage(MemberArea::Center, kanon);
    game.give_energy(self_energy);
    // Opponent setup is direct: TestGame only drives player 1's real actions.
    for _ in 0..opponent_energy {
        game.state.player2.energy_zone.cards.push(filler);
    }
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        self_energy,
        "precondition: the energy count the gate reads is what was staged"
    );
    assert_eq!(
        game.state.player2.energy_zone.cards.len(),
        opponent_energy,
        "precondition: the opponent's energy count is staged too"
    );

    let marker = game.new_id("PL!-sd1-021-SD");
    game.state.player1.main_deck.cards.insert(0, marker);
    let deck_before = game.state.player1.main_deck.cards.len();
    fire_trigger(&mut game, kanon, AbilityTrigger::Debut, "登場");
    let drawn = deck_before - game.state.player1.main_deck.cards.len();
    (drawn, game.state.player1.hand.cards.contains(&marker))
}

/// 6 is one short of the printed 7: a `>= 1`-style reading that draws here is caught.
#[test]
fn kanon_debut_six_energy_draws_nothing() {
    assert_eq!(debut_draw(6, 0), (0, false), "エネルギーが7枚以上: 6 → no draw");
}

/// Exactly 7: the boundary the print fixes.
#[test]
fn kanon_debut_seven_energy_draws_one() {
    assert_eq!(debut_draw(7, 0), (1, true), "エネルギーが7枚以上: 7 → draw 1");
}

/// 8 energy still draws ONE: the clause is a gate, not a per-energy count.
#[test]
fn kanon_debut_eight_energy_still_draws_one() {
    assert_eq!(debut_draw(8, 0), (1, true), "エネルギーが7枚以上: 8 → still 1");
}

/// The condition targets `self`: an opponent with 15 energy cannot satisfy my gate.
#[test]
fn kanon_debut_opponent_energy_does_not_satisfy_the_gate() {
    assert_eq!(
        debut_draw(6, 15),
        (0, false),
        "the gate reads MY energy zone, not the opponent's"
    );
}
