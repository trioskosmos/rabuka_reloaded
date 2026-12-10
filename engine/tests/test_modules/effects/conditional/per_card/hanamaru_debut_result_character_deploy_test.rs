//! 国木田花丸 `PL!S-bp7-007-R＋` 登場 (idx 151):
//! 「自分の控え室からコスト2以下のメンバーカードを1枚手札に加える。
//! これによって「津島善子」か「黒澤ルビィ」を手札に加えた場合、そのカードを
//! 自分のステージのメンバーのいないエリアに登場させてもよい。」
//!
//! Driven by REAL debuts (`play_to_stage`, cycle 68): Hanamaru is played
//! from hand into the empty centre; the recover+deploy followup resolves
//! through the real Main-phase dispatch. Branch matrix: single-match
//! auto-deploy, multi-match selection prompt, non-matching character
//! (hand only), full stage (hand only), over-cost pool (no action),
//! both-matching pick, left-slot deploy.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const HANAMARU: &str = "PL!S-bp7-007-R＋";
const TSUSHIMA: &str = "PL!S-sd1-015-SD"; // 津島善子 cost 2
const KUROSAWA: &str = "PL!S-bp2-009-R"; // 黒澤ルビィ cost 2
const NON_MATCH: &str = "PL!-sd1-002-SD"; // 絢瀬絵里 cost 2
const TOO_EXPENSIVE: &str = "PL!-sd1-014-SD"; // cost 4
const FILLER: &str = "PL!-sd1-010-SD";

fn seed_deck(game: &mut TestGame) {
    let filler = game.id(FILLER);
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
}

/// Common setup: Hanamaru in hand, `waitroom` seeded, `stage_fillers` staged
/// by direct assignment (already on stage — their own debuts must not fire).
/// Returns (hanamaru, waitroom ids in order); Hanamaru plays into Center.
fn setup(game: &mut TestGame, stage_fillers: &[Option<&str>], waitroom: &[&str]) -> (i16, Vec<i16>) {
    seed_deck(game);
    let hanamaru = game.id(HANAMARU);
    game.assert_card_identity(hanamaru, HANAMARU);
    assert_eq!(
        game.db.get_card(hanamaru).and_then(|c| c.cost),
        Some(11),
        "fixture: Hanamaru printed cost 11"
    );
    game.add_to_hand(hanamaru);
    game.give_energy(20);
    for (slot, filler_no) in stage_fillers.iter().enumerate() {
        if let Some(no) = filler_no {
            let id = game.new_id(no);
            game.state.player1.stage.stage[slot] = id;
        }
    }
    let mut ids = Vec::new();
    for no in waitroom {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    (hanamaru, ids)
}

// ================================================================
// Single matching card → recover + auto-deploy to the empty slot
// ================================================================
#[test]
fn hanamaru_single_matching_auto_adds_to_hand() {
    let mut game = TestGame::new(load_real_database());
    let (hanamaru, ids) = setup(&mut game, &[Some(FILLER), None, None], &[TSUSHIMA]);
    let tsushima = ids[0];

    game.play_to_stage(hanamaru, MemberArea::Center);

    // One valid card: recover resolves without a selection prompt; the
    // followup deploys to the only empty slot (RightSide, index 2).
    game.drain_choices_strict(&[], &[]);
    assert_eq!(
        game.state.player1.stage.stage[2], tsushima,
        "matching card with an empty slot must deploy to stage[2], stage={:?} hand={:?}",
        game.state.player1.stage.stage, game.state.player1.hand.cards
    );
}

// ================================================================
// Multiple valid cards → forces selection prompt
// ================================================================
#[test]
fn hanamaru_multiple_valid_forces_selection() {
    let mut game = TestGame::new(load_real_database());
    let (hanamaru, ids) = setup(
        &mut game,
        &[Some(FILLER), None, None],
        &[TSUSHIMA, KUROSAWA],
    );
    let (tsushima, kurosawa) = (ids[0], ids[1]);

    game.play_to_stage(hanamaru, MemberArea::Center);

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "multiple valid cards must force a SelectCard pick"
    );
    game.select_indices(&[0]);
    assert!(!game.has_pending_choice());
    assert!(
        game.state.player1.stage.stage[2] == tsushima
            || game.state.player1.stage.stage[2] == kurosawa,
        "picked card must deploy to the empty slot, stage={:?} hand={:?}",
        game.state.player1.stage.stage, game.state.player1.hand.cards
    );
}

// ================================================================
// Non-matching character → adds to hand but no deploy
// ================================================================
#[test]
fn hanamaru_non_matching_no_deploy() {
    let mut game = TestGame::new(load_real_database());
    let (hanamaru, ids) = setup(&mut game, &[Some(FILLER), None, None], &[NON_MATCH]);
    let non_match = ids[0];

    game.play_to_stage(hanamaru, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&non_match),
        "Non-matching card should be in hand"
    );
    assert_eq!(game.state.player1.stage.stage[2], -1, "No deploy for non-matching");
}

// ================================================================
// No empty slot → card goes to hand even if matching
// ================================================================
#[test]
fn hanamaru_no_empty_slot_card_in_hand() {
    let mut game = TestGame::new(load_real_database());
    let (hanamaru, ids) = setup(
        &mut game,
        &[Some(FILLER), None, Some(FILLER)],
        &[TSUSHIMA],
    );
    let tsushima = ids[0];

    game.play_to_stage(hanamaru, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&tsushima),
        "Card should be in hand when stage full"
    );
}

// ================================================================
// No valid cards in discard → no action
// ================================================================
#[test]
fn hanamaru_no_valid_discard_no_action() {
    let mut game = TestGame::new(load_real_database());
    let (hanamaru, _ids) = setup(&mut game, &[Some(FILLER), None, None], &[TOO_EXPENSIVE]);

    game.play_to_stage(hanamaru, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(game.state.player1.stage.stage[2], -1);
}

// ================================================================
// Both matching in discard + empty slot → one gets deployed
// ================================================================
#[test]
fn hanamaru_both_matching_one_deploys() {
    let mut game = TestGame::new(load_real_database());
    let (hanamaru, ids) = setup(
        &mut game,
        &[Some(FILLER), None, None],
        &[TSUSHIMA, KUROSAWA],
    );
    let (tsushima, kurosawa) = (ids[0], ids[1]);

    game.play_to_stage(hanamaru, MemberArea::Center);

    assert_eq!(game.pending_choice_type().as_deref(), Some("SelectCard"));
    game.select_indices(&[0]);

    assert_eq!(
        game.state.player1.stage.stage[2], tsushima,
        "selected card must deploy to the empty slot, stage={:?} hand={:?}",
        game.state.player1.stage.stage, game.state.player1.hand.cards
    );
    assert!(
        !game.state.player1.hand.cards.contains(&kurosawa),
        "the unchosen card stays out of hand"
    );
}

// ================================================================
// Deploy to left when right is full
// ================================================================
#[test]
fn hanamaru_deploy_to_left_when_right_full() {
    let mut game = TestGame::new(load_real_database());
    let (hanamaru, ids) = setup(&mut game, &[None, None, Some(FILLER)], &[TSUSHIMA]);
    let tsushima = ids[0];

    game.play_to_stage(hanamaru, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.stage.stage[0], tsushima,
        "matching card deploys to the only empty slot (left), stage={:?}",
        game.state.player1.stage.stage
    );
}
