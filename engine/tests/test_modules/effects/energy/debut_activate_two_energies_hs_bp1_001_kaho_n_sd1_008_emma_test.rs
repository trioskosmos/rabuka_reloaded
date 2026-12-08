//! 日野下花帆 `PL!HS-bp1-001-P/R` と エマ・ヴェルデ `PL!N-sd1-008-*` (登場, idx 12).
//!
//! 「{{toujyou.png|登場}}エネルギーを2枚アクティブにする。」
//!
//! Driven through the REAL debut (`play_to_stage`, no synthetic trigger). Two
//! facts shape the measurement window:
//!
//! 1. The play path pays the member's cost by DECREMENTING the active-energy
//!    counter (Rule 5.9) — it draws from already-ACTIVE energy and never
//!    activates wait-side cards. Seeding only wait-side energy therefore
//!    fails the play outright ("Could not pay N energy").
//! 2. The 登場's 「エネルギーを2枚アクティブにする」 flips WAIT-side cards to
//!    active without supplying any (zone length unchanged).
//!
//! So the clean window is: seed `cost` ACTIVE + some INACTIVE, debut, and
//! assert `active_count() == 2` — the paid cost zeroes the active prefix and
//! the 登場 re-raises exactly 2. The distractor fixture plays an ability-less
//! member through the same path and pins the play path alone (active ends at
//! 0), which separates the 登場's contribution from the placement's.
//!
//! The boundary worth pinning: paying NEVER consumes cards — after paying the
//! cost, every paid energy is wait-side again, so the 登場 re-activates 2 of
//! the just-paid energies even with zero spare energy seeded.
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const KAHO: &str = "PL!HS-bp1-001-R"; // cost 11, 登場: activate 2
const EMMA: &str = "PL!N-sd1-008-SD"; // cost 7, same 登場 (print parity)
/// Ability-less member — the play-path-only distractor.
const FILLER: &str = "PL!-sd1-010-SD"; // cost 4, no 登場
const ENERGY: &str = "LL-E-001-SD";

/// Seed `active` ACTIVE energy (prefix convention) and `inactive` WAIT-side
/// cards; return the active count before the play.
fn seed_energy(game: &mut TestGame, active: usize, inactive: usize) -> u8 {
    for _ in 0..active {
        let e = game.id(ENERGY);
        game.state.player1.energy_zone.push_active(e);
    }
    for _ in 0..inactive {
        let e = game.id(ENERGY);
        game.state.player1.energy_zone.cards.push(e);
    }
    game.state.player1.energy_zone.active_count()
}

#[test]
fn kaho_debut_leaves_exactly_two_active_energies() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    let active_before = seed_energy(&mut game, 11, 2);
    assert_eq!(active_before, 11, "setup guard: cost 11 fully active");

    let kaho = game.id(KAHO);
    game.assert_card_identity(kaho, KAHO);
    game.add_to_hand(kaho);
    game.play_to_stage(kaho, MemberArea::Center);

    let zone = &game.state.player1.energy_zone;
    assert_eq!(
        zone.active_count(),
        2,
        "the play path paid cost 11 (active 11 -> 0), then the 登場 activated 2"
    );
    assert_eq!(
        zone.cards.len(),
        13,
        "the 登場 activates, it does not supply: zone length unchanged"
    );
}

#[test]
fn emma_print_debut_leaves_exactly_two_active_energies() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    let active_before = seed_energy(&mut game, 7, 2);
    assert_eq!(active_before, 7, "setup guard: cost 7 fully active");

    let emma = game.id(EMMA);
    game.assert_card_identity(emma, EMMA);
    game.add_to_hand(emma);
    game.play_to_stage(emma, MemberArea::Center);

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "cost 7 paid, the same 登場 activated 2: the SD print behaves identically"
    );
    assert_eq!(game.state.player1.energy_zone.cards.len(), 9);
}

#[test]
fn paid_energies_return_to_wait_and_are_reactivatable() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    // Exactly the cost, no spare: after payment the counter is 0 and ALL 7
    // cards are wait-side (paying decrements the counter, it never removes).
    let active_before = seed_energy(&mut game, 7, 0);
    assert_eq!(active_before, 7, "setup guard: exactly the cost, no spare");

    let emma = game.id(EMMA);
    game.add_to_hand(emma);
    game.play_to_stage(emma, MemberArea::Center);

    let zone = &game.state.player1.energy_zone;
    assert_eq!(
        zone.active_count(),
        2,
        "the 登場 re-activates 2 of the 7 just-paid energies: paying never \
         consumes cards, it only flips them to wait"
    );
    assert_eq!(
        zone.cards.len(),
        7,
        "nothing supplied and nothing consumed: the zone keeps every card"
    );
}

#[test]
fn ability_less_debut_leaves_zero_active_energies() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    seed_energy(&mut game, 4, 2);
    let plain = game.id(FILLER);
    game.add_to_hand(plain);
    game.play_to_stage(plain, MemberArea::Center);

    let zone = &game.state.player1.energy_zone;
    assert_eq!(
        zone.active_count(),
        0,
        "the play path alone pays cost 4 and activates nothing — no 登場 contribution"
    );
    assert_eq!(
        zone.cards.len(),
        6,
        "the play path neither supplies nor removes energy cards"
    );
}
