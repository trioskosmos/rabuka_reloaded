//! Q353 — Solitude Rain `PL!N-bp8-026-L` (ライブ開始時) recolours the chosen
//! 『虹ヶ咲』 member's heart02 and heart05 to heart06 until live end. When
//! the chosen member is セツナ `PL!N-bp7-007-R＋`, the ruling settles two
//! things the snapshot-only reading gets wrong:
//!
//! 1. heart02 gained through Setsuna's 常時 abilities (per energy card
//!    under her, and per energy above six) ALSO becomes heart06 — those
//!    hearts are part of what she currently HAS, like the threshold test in
//!    wave12 showed for a granted heart05.
//! 2. If another ライブ開始時 ability later moves an energy card under
//!    her, increasing that constant heart02, the NEW heart02 also becomes
//!    heart06.
//!
//! Q333 pins the complementary case: a heart gained by a (one-shot) ability
//! AFTER the recolour keeps its own colour. The engine distinction is the
//! constant-bonus delta: only increases in `constant_heart_bonuses` shift.
//! Both halves are pinned here, plus the unselected-member distractor and
//! the live-end unwind. Idiom copied from wave12's Solitude Rain section.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const LIVE: &str = "PL!N-bp8-026-L";
/// セツナ — base heart02×1 + heart03×1 + heart05×1; 常時 heart02 per energy
/// under her and per energy above six.
const SETSUNA: &str = "PL!N-bp7-007-R＋";
/// 桜坂しずく PR — heart02×2 + heart05×2: the harvestable distractor.
const SHIZUKU_FOUR: &str = "PL!N-PR-005-PR";
const ENERGY: &str = "LL-E-001-SD";

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game
}

/// Place `n` energy cards under the centre member and refresh constants —
/// the state change a later ライブ開始時 energy move would produce.
fn add_energy_under(game: &mut TestGame, n: usize) {
    for _ in 0..n {
        let e = game.new_id(ENERGY);
        game.state
            .player1
            .stage
            .place_under_card(MemberArea::Center, e);
    }
    game.state.recalculate_constants();
}

fn remove_energy_under(game: &mut TestGame) {
    game.state.player1.stage.under_cards[1].pop();
    game.state.recalculate_constants();
}

/// Stage Setsuna alone (centre) with `energy_under` energy cards beneath
/// her, then fire Solitude Rain choosing her. Returns (game, live, setsuna).
fn setsuna_recoloured(energy_under: usize) -> (TestGame, i16, i16) {
    let mut game = setup();
    let live = game.id(LIVE);
    let setsuna = game.new_id(SETSUNA);
    game.assert_card_identity(setsuna, SETSUNA);
    game.add_to_stage(MemberArea::Center, setsuna);
    add_energy_under(&mut game, energy_under);

    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        energy_under as i16,
        "premise: her 常時 heart02 from {} energy under her is in the bucket",
        energy_under
    );

    fire_live_start(&mut game, live);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in Solitude Rain: {other:?}"),
        }
    }
    (game, live, setsuna)
}

/// Q353 first sentence — constant-gained heart02 present at resolution
/// converts, exactly like base hearts: 1 base + 2 constant heart02 and
/// 1 heart05 all move to heart06 (4 changed, below the score gate).
#[test]
fn q353_constant_gained_heart02_converts_at_resolution() {
    let (game, live, setsuna) = setsuna_recoloured(2);

    // Snapshot subtracted the CURRENT totals: heart02 3, heart05 1.
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        -1,
        "Q353: constant +2 and snapshot −3 net to −1 (base 1 → 0 heart02 left)"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart05),
        -1,
        "Q353: the single heart05 also moved"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart06),
        4,
        "Q353: 3 heart02 (incl. 2 constant-gained) + 1 heart05 became heart06"
    );
    assert_eq!(game.state.mods.last_recolour_changed_count, 4);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "Q353: four changed hearts do not open the printed 5+ score gate"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart03),
        0,
        "Q353: heart03 is not a source colour and is untouched"
    );
}

/// Q353 second sentence — energy moved under her AFTER the recolour raises
/// her constant heart02, and that new heart02 also becomes heart06 (the
/// standing conversion shifts only the constant increase). Removing the
/// energy unshifts symmetrically.
#[test]
fn q353_later_constant_increase_also_converts_and_decrease_unshifts() {
    let (mut game, live, setsuna) = setsuna_recoloured(2);
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart06),
        4,
        "premise: four hearts converted at resolution"
    );

    add_energy_under(&mut game, 1);

    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        -1,
        "Q353: the new constant heart02 (+1) was shifted out of heart02 — \
         bucket unchanged at −1"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart06),
        5,
        "Q353: the later-gained constant heart02 also became heart06"
    );
    assert_eq!(
        game.state.mods.last_recolour_changed_count, 4,
        "Q353: the changed-count gate stays the resolution-time snapshot"
    );
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "Q353: later conversion does not retroactively open the 5+ score gate"
    );

    remove_energy_under(&mut game);

    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart06),
        4,
        "Q353: removing the energy unshifts — heart06 back to the snapshot four"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        -1,
        "Q353: heart02 bucket returns to the post-snapshot −1"
    );

    // Below the snapshot level (constant 1 < snapshot 2): the dest credit
    // contained a constant heart that no longer exists, so the shift goes
    // NEGATIVE and gives it back — total hearts stay base + constants.
    remove_energy_under(&mut game);

    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart06),
        3,
        "Q353: below-snapshot constant unshifts negatively — 3 hearts remain \
         converted (heart02 base1+const1, heart05 base1)"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        -1,
        "Q353: heart02 bucket stays −1 (const 1, snapshot −3, unshift +1)"
    );
}

/// Q333 contrast — a heart gained by a one-shot ability after the recolour
/// (here: a direct granted modifier, the shape a gain effect writes) keeps
/// its colour. Only CONSTANT-bonus increases shift; this addition is not
/// one, and a constants refresh must not retroactively convert it.
#[test]
fn q353_one_shot_gain_after_recolour_keeps_its_colour() {
    let (mut game, _live, setsuna) = setsuna_recoloured(2);
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        -1,
        "premise: post-snapshot heart02 bucket"
    );

    game.state.mods.add_heart_modifier(setsuna, HeartColor::Heart02, 1);
    game.state.recalculate_constants();

    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        0,
        "Q333/Q353: the one-shot heart02 stays heart02 (bucket −1 + 1)"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart06),
        4,
        "Q353: heart06 is untouched by the one-shot gain"
    );
}

/// Q353 distractor — the conversion binds only the CHOSEN member: Setsuna
/// standing beside her, unchosen, keeps every constant heart02 red.
/// (Prompt option 0 is the LeftSide member — wave12's proven ordering — so
/// Shizuku on the left is the pick that leaves Setsuna untouched.)
#[test]
fn q353_unchosen_setsuna_keeps_her_constant_hearts_red() {
    let mut game = setup();
    let live = game.id(LIVE);
    let setsuna = game.new_id(SETSUNA);
    let shizuku = game.new_id(SHIZUKU_FOUR);
    game.add_to_stage(MemberArea::Center, setsuna);
    add_energy_under(&mut game, 2);
    game.add_to_stage(MemberArea::LeftSide, shizuku);
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        2,
        "premise: Setsuna's constant heart02 stands before the recolour"
    );

    fire_live_start(&mut game, live);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in Solitude Rain: {other:?}"),
        }
    }

    assert_eq!(
        game.state.mods.last_recolour_target_card, shizuku,
        "premise: the LeftSide pick recoloured Shizuku, not Setsuna"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(shizuku, HeartColor::Heart06),
        4,
        "premise: Shizuku's four source hearts did convert"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        2,
        "Q353: unchosen Setsuna keeps her constant heart02 (red)"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart06),
        0,
        "Q353: unchosen Setsuna gains no heart06"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart05),
        0,
        "Q353: unchosen Setsuna's heart05 is untouched too"
    );
}

/// Q353 zero case — a member with NO source hearts at resolution still
/// gets the standing conversion (registered with snapshot 0), so constant
/// source hearts arriving later convert; expiry unwinds via the
/// zero-amount marker item.
#[test]
fn q353_zero_hearts_at_resolution_still_converts_later_constant_gains() {
    let mut game = setup();
    let live = game.id(LIVE);
    let setsuna = game.new_id(SETSUNA);
    game.add_to_stage(MemberArea::Center, setsuna);
    // Zero her source totals (base heart02×1/heart05×1 cancelled), so the
    // snapshot moving step converts nothing.
    game.state.mods.add_heart_modifier(setsuna, HeartColor::Heart02, -1);
    game.state.mods.add_heart_modifier(setsuna, HeartColor::Heart05, -1);
    game.state.recalculate_constants();

    fire_live_start(&mut game, live);
    loop {
        if !game.has_pending_choice() {
            break;
        }
        match game.get_pending_choice().clone() {
            Choice::SelectCard { .. } => game.select_indices(&[0]),
            Choice::SelectAutoAbility { .. } => game.select_indices(&[]),
            other => panic!("unexpected prompt in Solitude Rain: {other:?}"),
        }
    }
    assert_eq!(
        game.state.mods.last_recolour_changed_count, 0,
        "premise: nothing moved at resolution"
    );
    assert!(
        !game.state.mods.heart_recolour_conversions.is_empty(),
        "Q353: the standing conversion registered even with moved == 0"
    );

    add_energy_under(&mut game, 1);

    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart06),
        1,
        "Q353: the later constant heart02 converts despite the empty snapshot"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        -1,
        "Q353: bucket = artificial −1 + constant +1 − shift 1"
    );

    game.state.current_phase = rabuka_engine::core::types::Phase::Active;
    game.state.check_expired_effects();
    assert!(
        game.state.mods.heart_recolour_conversions.is_empty(),
        "Q353: the zero-marker expiry unwinds the conversion"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart06),
        0,
        "Q353: no converted hearts survive live end"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        0,
        "Q353: bucket = artificial −1 + constant +1 after unwind"
    );
}

/// Q353 expiry — at live end the snapshot AND the shifts unwind together,
/// the registry empties, and Setsuna's hearts are her own again.
#[test]
fn q353_live_end_unwinds_snapshot_and_shifts() {
    let (mut game, _live, setsuna) = setsuna_recoloured(2);
    add_energy_under(&mut game, 1);
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart06),
        5,
        "premise: the shifted state stands before expiry"
    );
    // Drop BELOW the snapshot level (constant 1 < snapshot 2) so expiry
    // must unwind a negative shift too.
    remove_energy_under(&mut game);
    remove_energy_under(&mut game);
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart06),
        3,
        "premise: below-snapshot state (negative shift) stands before expiry"
    );
    assert!(
        !game.state.mods.heart_recolour_conversions.is_empty(),
        "premise: a standing conversion is registered"
    );

    game.state.current_phase = rabuka_engine::core::types::Phase::Active;
    game.state.check_expired_effects();

    assert!(
        game.state.mods.heart_recolour_conversions.is_empty(),
        "Q353: expiry must drop the standing conversion"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart06),
        0,
        "Q353: no converted hearts survive live end"
    );
    assert_eq!(
        game.state.mods.get_heart_modifier(setsuna, HeartColor::Heart02),
        1,
        "Q353: her own constant heart02 (1 energy under her at expiry) is \
         restored unconverted"
    );
}
