//! Q323 — 絢瀬絵里 `PL!-PR-023-PR` gains a blade when PSYCHIC FIRE
//! `PL!-pb2-042-L` waits an opponent member during the yell, but NO extra
//! yell can follow: the 自動 resolves after the cheer step has closed.
//!
//! The blade gain is the positive observable (Eri starts at 0 modifier blades).
//! `re_yell_occurred == false` pins the printed "いいえ、できません" — nothing
//! in this window may start a replacement yell. Two negative controls remove
//! Eri and PSYCHIC respectively, so a blade gain from an unrelated source (or
//! a foe that was never waited) cannot make the positive pass vacuously.
//!
//! PSYCHIC really waits the foe through its parsed effect (including the
//! opponent-member selection prompt). The engine's each_time watcher reads a
//! short-lived `recently_state_changed` window; in this synthetic window the
//! wait record is re-armed with `record_state_change` before Eri's 自動 is
//! dispatched, which is the same record the real 8.3.13 flow leaves behind.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const ERI: &str = "PL!-PR-023-PR";
const PSYCHIC: &str = "PL!-pb2-042-L";
const NICO: &str = "PL!-PR-017-PR";
const MAKI: &str = "PL!-pb2-006-PP";
const REVEALED_ERI: &str = "PL!-pb2-002-PP";
const CENTRE_DEAR: &str = "PL!-PR-015-PR";
/// 2 printed hearts — clears PSYCHIC's 「4つ以下」 bound.
const OPP: &str = "PL!-bp6-017-N";
const FILLER: &str = "PL!-sd1-010-SD";

fn fire_ability(game: &mut TestGame, cid: i16, trig: &str) {
    let card = game.db.get_card(cid).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some(trig))
        .unwrap_or_else(|| panic!("card {} lacks a {trig} ability", card.card_no));
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        AbilityTrigger::Auto,
        game.state.player1.id.clone(),
        Some(card.card_no.to_string()),
        Some(cid),
        None,
        None,
    );
    game.state.process_pending_auto_abilities("p1");
}

/// Drive PSYCHIC's 自動 through its opponent-member selection prompt.
fn fire_psychic(game: &mut TestGame, psychic: i16) {
    fire_ability(game, psychic, "\u{81ea}\u{52d5}");
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "Q323: runaway PSYCHIC prompt loop");
        match choice {
            Choice::SelectCard { zone, .. } if zone.as_str() == "stage" => {
                game.select_indices(&[0]);
            }
            other => panic!("Q323: unexpected PSYCHIC prompt: {other:?}"),
        }
    }
}

struct Board {
    game: TestGame,
    eri: i16,
    foe: i16,
    psychic: i16,
}

fn board(with_eri: bool, with_psychic: bool) -> Board {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.id(FILLER);
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    let eri = game.new_id(ERI);
    game.assert_card_identity(eri, ERI);
    if with_eri {
        game.state.player1.stage.stage[MemberArea::Center as usize] = eri;
        game.state.player1.stage.stage[MemberArea::LeftSide as usize] = game.id(CENTRE_DEAR);
    } else {
        game.state.player1.stage.stage[MemberArea::Center as usize] = game.id(CENTRE_DEAR);
    }
    let foe = game.new_id(OPP);
    game.state.player2.stage.stage[MemberArea::Center as usize] = foe;
    for c in [NICO, MAKI, REVEALED_ERI] {
        game.state.push_revealed_card(game.id(c), None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
    }
    let psychic = game.new_id(PSYCHIC);
    game.assert_card_identity(psychic, PSYCHIC);
    if with_psychic {
        game.state.player1.live_card_zone.cards.push(psychic);
    }
    game.state.yell_occurred = true;
    game.state.current_phase = rabuka_engine::game_state::Phase::Main;
    Board {
        game,
        eri,
        foe,
        psychic,
    }
}

/// Q323 — the printed positive: PSYCHIC waits the foe, Eri's 自動 grants a
/// blade, and no replacement yell is started afterwards.
#[test]
fn q323_psychic_wait_grants_eri_a_blade_with_no_extra_yell() {
    let mut b = board(true, true);
    let before = b.game.state.mods.get_blade_modifier(b.eri);
    assert_eq!(before, 0, "fixture: Eri starts with no modifier blade");

    fire_psychic(&mut b.game, b.psychic);
    assert_eq!(
        b.game.state.mods.get_orientation_modifier(b.foe),
        Some("wait"),
        "PSYCHIC FIRE really waited the opponent member"
    );

    // The queued watcher must still see PSYCHIC's transition at resolution:
    // the engine now keeps the state-change window open until the queue drains
    // (Q323). No manual re-arming here — that would hide the very defect.
    fire_ability(&mut b.game, b.eri, "\u{81ea}\u{52d5}");

    assert_eq!(
        b.game.state.mods.get_blade_modifier(b.eri),
        before + 1,
        "「メンバーがウェイト状態になるたび、ライブ終了時まで、ブレードを得る」"
    );
    assert!(
        !b.game.state.re_yell_occurred,
        "Q323: いいえ — the 自動 fires after the cheer step, so no extra yell"
    );
}

/// Q323 control — without Eri on stage the wait still happens but no blade is
/// granted. This is what makes the blade in the pin attributable to Eri's 自動.
#[test]
fn q323_control_without_eri_the_wait_grants_no_blade() {
    let mut b = board(false, true);
    let dear = b.game.state.player1.stage.stage[MemberArea::Center as usize];
    let before = b.game.state.mods.get_blade_modifier(dear);
    fire_psychic(&mut b.game, b.psychic);
    assert_eq!(
        b.game.state.mods.get_orientation_modifier(b.foe),
        Some("wait"),
        "precondition: PSYCHIC still waited the foe"
    );
    assert_eq!(
        b.game.state.mods.get_blade_modifier(dear),
        before,
        "no Eri on stage, so no wait-watcher blade"
    );
    assert!(!b.game.state.re_yell_occurred);
}

/// Q323 control — without PSYCHIC the named characters are revealed but no
/// opponent member is waited, so Eri's 自動 has no trigger event.
#[test]
fn q323_control_without_psychic_no_wait_no_blade() {
    let mut b = board(true, false);
    let before = b.game.state.mods.get_blade_modifier(b.eri);
    assert!(
        !b.game.state.player1.live_card_zone.cards.contains(&b.psychic),
        "fixture: PSYCHIC must be absent"
    );
    b.game.state.process_pending_auto_abilities("p1");
    assert_ne!(b.game.state.mods.get_orientation_modifier(b.foe), Some("wait"));
    assert_eq!(b.game.state.mods.get_blade_modifier(b.eri), before);
    assert!(!b.game.state.re_yell_occurred);
}
