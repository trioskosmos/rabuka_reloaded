use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

const FILLER: &str = "PL!-sd1-010-SD";
const CLEAN_KOTORI: &str = "PL!-pb1-021-PR";

fn trigger_auto(game: &mut TestGame, cid: i16, trigger: AbilityTrigger, trigger_str: &str) {
    let card = game.db.get_card(cid).unwrap();
    let ab = card
        .resolved_abilities()
        .find(|a| a.triggers.as_deref() == Some(trigger_str))
        .expect("card should have the requested trigger ability");
    let pid = game.state.player1.id.clone();
    game.state.trigger_auto_ability(
        format!("{}_{}", card.card_no, ab.full_text),
        trigger,
        pid.clone(),
        Some(card.card_no.to_string()),
        Some(cid),
        None,
        None,
    );
    game.state.activating_card = Some(cid);
    game.state.process_pending_auto_abilities(&pid);
}

/// PL!SP-bp1-008 若菜四季 登場 (idx 573): draw 1; if 米女メイ is on your
/// stage, draw 1 more. Driven by real `play_to_stage` debuts (cycle 82);
/// hand accounting: the played card leaves hand, then draws land.
fn wakashi_sp1008_debut_setup(game: &mut TestGame, mei_owner: Option<u8>) -> i16 {
    fill_decks_default(game);
    let wakashi = game.id("PL!SP-bp1-008-R"); // cost 13
    game.assert_card_identity(wakashi, "PL!SP-bp1-008-R");
    assert_eq!(
        game.db.get_card(wakashi).and_then(|c| c.cost),
        Some(13),
        "fixture: Shiki printed cost 13"
    );
    game.add_to_hand(wakashi);
    game.give_energy(20);
    if let Some(owner) = mei_owner {
        let mei = game.id("PL!SP-pb1-007-R"); // 米女メイ
        game.assert_card_identity(mei, "PL!SP-pb1-007-R");
        if owner == 1 {
            game.add_to_stage(MemberArea::LeftSide, mei);
        } else {
            game.state.player2.stage.stage[MemberArea::LeftSide as usize] = mei;
        }
    }
    wakashi
}

#[test]
fn shiki_sp_bp1_008_debut_without_mei_draws_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wakashi = wakashi_sp1008_debut_setup(&mut game, None);
    let hand_before = game.state.player1.hand.cards.len();

    game.play_to_stage(wakashi, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        wakashi,
        "precondition: Shiki really debuted at Center"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "no 米女メイ on stage → played card replaced by the single draw"
    );
}

#[test]
fn shiki_sp_bp1_008_debut_with_mei_draws_two() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wakashi = wakashi_sp1008_debut_setup(&mut game, Some(1));
    let hand_before = game.state.player1.hand.cards.len();

    game.play_to_stage(wakashi, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        wakashi,
        "precondition: Shiki really debuted at Center"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "米女メイ on stage → played card replaced by two draws"
    );
}

#[test]
fn shiki_sp_bp1_008_debut_with_opponent_mei_draws_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wakashi = wakashi_sp1008_debut_setup(&mut game, Some(2));
    let hand_before = game.state.player1.hand.cards.len();

    game.play_to_stage(wakashi, MemberArea::Center);
    game.drain_choices_strict(&[], &[]);

    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "opponent's 米女メイ does not count → single draw"
    );
}

#[test]
fn nico_bp3_009_debut_cost_thirteen_member_present_draws_one() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let niko = game.id("PL!-bp3-009-R＋");
    let wakashi = game.id("PL!SP-bp1-008-R"); // cost 13
    game.state.player1.stage.stage[0] = wakashi;
    game.state.player1.stage.stage[1] = niko;
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    let hand_before = game.state.player1.hand.cards.len();

    trigger_auto(&mut game, niko, AbilityTrigger::Debut, "登場");
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before + 1,
        "cost-13 member present → draw 1"
    );
}

#[test]
fn nico_bp3_009_debut_no_cost_thirteen_member_skips_draw() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let niko = game.id("PL!-bp3-009-R＋");
    game.state.player1.stage.stage[1] = niko;
    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);
    let hand_before = game.state.player1.hand.cards.len();

    trigger_auto(&mut game, niko, AbilityTrigger::Debut, "登場");
    assert_eq!(
        game.state.player1.hand.cards.len(),
        hand_before,
        "only herself (cost 2) on stage → no draw"
    );
}

#[test]
fn honoka_bp4_001_live_start_cheaper_stage_total_draws_one_otherwise_skips() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let honoka = game.id("PL!-bp4-001-R"); // cost 9
    let big = game.id("PL!S-bp5-009-R"); // 黒澤ルビィ cost 15
    let small = game.id(CLEAN_KOTORI); // cost 5

    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    // Cheaper: my total 9 < opponent 15 → draw.
    game.state.player1.stage.stage[1] = honoka;
    game.state.player2.stage.stage[1] = big;
    let before = game.state.player1.hand.cards.len();
    trigger_auto(&mut game, honoka, AbilityTrigger::LiveStart, "ライブ開始時");
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        before + 1,
        "stage total 9 < opponent 15 → draw 1"
    );

    // Now more expensive: my 9 > opponent 5 → no draw.
    game.state.player2.stage.stage[1] = small;
    let before2 = game.state.player1.hand.cards.len();
    trigger_auto(&mut game, honoka, AbilityTrigger::LiveStart, "ライブ開始時");
    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    assert_eq!(
        game.state.player1.hand.cards.len(),
        before2,
        "stage total 9 > opponent 5 → no draw"
    );
}
