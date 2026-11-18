use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

/// 澁谷かのん PL!SP-sd1-001-SD prints:
///   登場: 自分のエネルギー6枚につき、カードを1枚引く。
/// i.e. draw floor(energy / 6) cards on debut. This is the card whose heart total
/// `live_start_group_member_four_heart_score_test.rs` uses as a fixture; its debut
/// clause had no behavioural coverage at all.
///
/// Observable is DECK DEPLETION, not hand contents: the debut fires through
/// `fire_trigger` with the card already staged, so nothing else in the setup draws.
fn kanon_debut_draw_count(energy: usize) -> usize {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let kanon = game.id("PL!SP-sd1-001-SD");
    let filler = game.id("PL!-sd1-010-SD");
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.add_to_stage(MemberArea::Center, kanon);
    game.give_energy(energy);
    assert_eq!(
        game.state.player1.energy_zone.cards.len(),
        energy,
        "precondition: the energy count the clause divides by is what was staged"
    );
    let deck_before = game.state.player1.main_deck.cards.len();
    fire_trigger(&mut game, kanon, AbilityTrigger::Debut, "登場");
    deck_before - game.state.player1.main_deck.cards.len()
}

/// 5 energy is one short of the printed 6: must draw nothing. A `< 6`-style or
/// `>= 1`-style reading of the gate that draws at 5 passes the other cases.
#[test]
fn kanon_debut_five_energy_draws_nothing() {
    assert_eq!(kanon_debut_draw_count(5), 0, "自分のエネルギー6枚につき: 5 < 6 → 0");
}

/// Exactly 6 energy: the first whole group. This is the boundary the print fixes.
#[test]
fn kanon_debut_exactly_six_energy_draws_one() {
    assert_eq!(kanon_debut_draw_count(6), 1, "自分のエネルギー6枚につき: 6 → 1");
}

/// 7 energy: still one group, so a per-energy (floor without the divisor) reading
/// that drew 7 here is caught by comparison with the 6 case.
#[test]
fn kanon_debut_seven_energy_draws_one() {
    assert_eq!(kanon_debut_draw_count(7), 1, "自分のエネルギー6枚につき: 7 → 1");
}

/// 12 energy: exactly two groups, pinning the divisor as 6 rather than 5 or 12.
#[test]
fn kanon_debut_twelve_energy_draws_two() {
    assert_eq!(kanon_debut_draw_count(12), 2, "自分のエネルギー6枚につき: 12 → 2");
}
