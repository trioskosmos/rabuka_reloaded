/// BP07 CLEAN-G9: PL!S-bp7-012-N 松浦果南 ab#0.
///
/// 登場：自分のステージに『Aqours』か『SaintSnow』のメンバーのみがいる場合、
/// フォーメーションチェンジしてもよい。この効果によって『SaintSnow』のメンバーが
/// 移動した場合、ライブ終了時まで、ブレード×2を得る。
///
/// (Debut) If your stage has only Aqours/SaintSnow members, you MAY formation-change.
/// If this effect moved a SaintSnow member, gain blade×2 until the live ends.
///
/// The parser previously DROPPED the formation-change action entirely (only the
/// conditional blade gain survived). These tests pin the real flow: debut offers a
/// formation change; moving a SaintSnow member grants the blade.
use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const KANAN: &str = "PL!S-bp7-012-N";
const SAINTSNOW: &str = "PL!S-bp5-111-R"; // SaintSnow member
const FILLER: &str = "PL!-sd1-010-SD";

/// Play 果南 onto a stage whose members are all Aqours/SaintSnow, driving the
/// debut formation-change flow. Returns 果南's id.
fn play_kanan_on_saintsnow_stage(game: &mut TestGame) -> i16 {
    let kanan = game.id(KANAN);
    let s1 = game.id(SAINTSNOW);
    let s2 = game.new_id(SAINTSNOW);
    let filler = game.id(FILLER);
    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    for _ in 0..10 {
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage = [s1, s2, -1];
    game.state.player1.hand.cards.push(kanan);
    game.give_energy(30);
    game.play_to_stage(kanan, MemberArea::RightSide);
    kanan
}

fn total_blade(game: &TestGame) -> i16 {
    let mut sum: i16 = 0;
    for &cid in &game.state.player1.stage.stage {
        if cid != -1 {
            sum = sum.saturating_add(game.state.mods.get_blade_modifier(cid));
        }
    }
    sum
}

/// Declining 「フォーメーションチェンジして**もよい**」 must be a complete no-op — and
/// the conditional blade clause proves it: 「この効果によって『SaintSnow』のメンバーが
/// 移動した場合」 only grants blade when the formation change MOVED someone. If the
/// decline path leaves a stale plan or half-applies moves, either the board changes or
/// the blade appears. Both are asserted.
///
/// The other tests in this file all accept the formation change, so the してもよい half
/// was never exercised for this card.
#[test]
fn group_gated_debut_formation_change_can_be_declined() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let _kanan = play_kanan_on_saintsnow_stage(&mut game);
    let after_debut = game.state.player1.stage.stage;
    assert!(
        game.has_pending_choice(),
        "precondition: the stage is all Aqours/SaintSnow, so the OPTIONAL formation \
         change must be offered"
    );

    let declined = game.decline_all_remaining();
    assert!(
        declined.iter().any(|k| *k == "SelectTarget"),
        "precondition: what was declined must be the destination prompt (declined {declined:?})"
    );
    assert!(
        !game.has_pending_choice(),
        "declining must end the ability, not park a prompt"
    );
    assert_eq!(
        game.state.player1.stage.stage, after_debut,
        "declining the formation change leaves every member exactly where the debut put it"
    );
    assert_eq!(
        total_blade(&game),
        0,
        "「この効果によって『SaintSnow』のメンバーが移動した場合」 — nothing moved, so no \
         blade may be granted"
    );
    assert!(
        game.state.cards_moved_this_turn.is_empty(),
        "and nothing may be recorded as having moved, got {:?}",
        game.state.cards_moved_this_turn
    );
}

/// 1. Debut with a SaintSnow member on stage → a formation-change choice appears;
///    moving a SaintSnow member grants blade×2 (live-end duration).
#[test]
fn group_gated_debut_saintsnow_stage_formation_change_grants_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let _kanan = play_kanan_on_saintsnow_stage(&mut game);

    assert!(
        game.has_pending_choice(),
        "果南 debut should offer a formation-change choice, pending={:?}",
        game.pending_choice_type()
    );

    // Drive the formation-change moves (each member picks a destination).
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectTarget", "SelectPosition"]);
        guard += 1;
        let t = game.pending_choice_type();
        // For position/destination selections choose a real move; otherwise skip.
        match t.as_deref() {
            Some("SelectCard") => game.select_indices(&[0]),
            Some("SelectTarget") => game.select_option(1),
            // Both 聖良 copies move in this formation change, so both of their
            // 「このメンバーがエリアを移動したとき」 auto abilities trigger at once
            // and the engine asks for a resolution order. Take the first.
            Some("SelectAutoAbility") => game.select_option(0),
            other => panic!(
                "unreachable: unexpected prompt kind {other:?}\n{:?}",
                game.state.get_pending_choice()
            ),
        }
    }

    // 「この効果によって『SaintSnow』のメンバーが移動した場合、ライブ終了時まで、ブレード×2を
    // 得る」 — exactly ×2, once, for the effect as a whole. `>= 2` also passed at 4, 6 or 8,
    // so it could not tell "gained ×2 once" from "gained ×2 per moved SaintSnow member" —
    // and this fixture moves a SaintSnow member, so two were in reach. The two negatives in
    // this file already assert `== 0`; the positive now matches them.
    assert_eq!(
        total_blade(&game),
        2,
        "moving a SaintSnow member grants exactly ブレード×2 — a per-member reading would \
         give 4 or more (total_blade={})",
        total_blade(&game)
    );
}

/// 2. A non-Aqours/SaintSnow member on stage → the debut effect does not fire.
#[test]
fn group_gated_debut_non_group_member_no_formation() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let kanan = game.id(KANAN);
    let outsider = game.id(FILLER); // not Aqours/SaintSnow
    let s1 = game.id(SAINTSNOW);
    let filler = game.id(FILLER);
    game.state.player1.main_deck.cards.clear();
    for _ in 0..40 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player1.stage.stage = [outsider, s1, -1];
    game.state.player1.hand.cards.push(kanan);
    game.give_energy(30);
    game.play_to_stage(kanan, MemberArea::RightSide);

    // Drain anything that appears.
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectTarget", "SelectPosition"]);
        guard += 1;
        game.select_indices(&[]);
    }

    assert_eq!(
        total_blade(&game),
        0,
        "non-group member on stage → no formation change, no blade"
    );
}

/// 3. Formation change with NO member actually moving → no blade.
#[test]
fn group_gated_formation_no_move_no_blade() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let _kanan = play_kanan_on_saintsnow_stage(&mut game);

    assert!(
        game.has_pending_choice(),
        "formation-change choice should appear"
    );
    // Choose "stay" destinations for every member (no movement).
    let mut guard = 0;
    while game.has_pending_choice() && guard < 20 {
        game.assert_choice_kind(&["SelectAutoAbility", "SelectTarget", "SelectPosition"]);
        guard += 1;
        let t = game.pending_choice_type();
        match t.as_deref() {
            Some("SelectCard") => game.select_indices(&[0]),
            Some("SelectTarget") => game.select_option(0),
            _ => panic!("unreachable: no other prompt kind is expected here"), // stay in place
        }
    }

    assert_eq!(
        total_blade(&game),
        0,
        "no SaintSnow member moved → no blade"
    );
}
