//! Behavioral pins for `look_and_select` + `discard_remaining` with `heart_colors`
//! filters (see `TEST_COVERAGE.md` 「残り」 discard risk).
//!
//! When a `heart_colors` filter excludes cards from the looked-at pool, EVERY
//! non-selected looked-at card must reach `waitroom` and `gs.looked_at_cards`
//! must be empty — never stranded in `looked_at_cards` or trapped in a
//! zero-option re-prompt.

use crate::helpers::*;
use rabuka_engine::zones::MemberArea;

const YOU_BP2: &str = "PL!S-bp2-005-P"; // 登場: look 7, take up to 3 heart02/04/05 members, discard rest
const RIN_BP5: &str = "PL!-bp5-014-N"; // 登場: look 4, take 1 heart05/06 member, discard rest
const CERAS_BP8: &str = "PL!HS-bp8-007-P"; // ab#1 登場: look 5, take 1 heart06 live, discard rest
const HEART06_MEMBER: &str = "PL!-sd1-002-SD"; // 絢瀬絵里 (heart06, member)
const HEART06_LIVE: &str = "PL!-bp3-019-L"; // 僕らのLIVE 君とのLIFE (need_heart includes heart06)
const NON_MATCH_LIVE: &str = "PL!-sd1-020-SD"; // live card (never matches member_card filter)
const FILLER_MEMBER: &str = "PL!-sd1-010-SD"; // abilityless member

#[test]
fn you_bp2_005_multi_take_heart_colors_discards_all_unmatched_without_stranding() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let you = game.new_id(YOU_BP2);
    // PL!S-bp5-007-R (国木田花丸) prints heart04 — matches heart02/04/05.
    let matching_member = game.new_id("PL!S-bp5-007-R");
    game.assert_card_identity(you, YOU_BP2);

    // Top 7 of deck: 1 matching member + 6 non-matching live cards.
    // Because the effect says 「3枚まで」, taking the 1 matching card leaves 6
    // ineligible cards — must NOT re-prompt with 0 options, and all 6 must
    // land in waitroom with `looked_at_cards` empty.
    let mut non_matches = Vec::new();
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(matching_member);
    for _ in 0..6 {
        let nm = game.new_id(NON_MATCH_LIVE);
        non_matches.push(nm);
        game.state.player1.main_deck.cards.push(nm);
    }
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(game.id(FILLER_MEMBER));
    }
    game.state.player1.waitroom.cards.clear();
    game.add_to_hand(you);
    let cost_fodder = game.new_id(FILLER_MEMBER);
    game.add_to_hand(cost_fodder);
    game.give_energy(20);

    game.play_to_stage(you, MemberArea::Center);
    // Pay optional 1-card hand-discard cost.
    game.assert_pending_choice_type("SelectCard", "You optional hand-discard cost prompt");
    game.select_indices(&[0]);
    game.assert_pending_choice_type("SelectCard", "You look-7 heart_colors prompt");
    game.select_indices(&[0]); // take the 1 matching member
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&matching_member),
        "matching heart04 member must be added to hand"
    );
    for &nm in &non_matches {
        assert!(
            game.state.player1.waitroom.cards.contains(&nm),
            "unmatched looked-at card {nm} must reach waitroom (not stranded)"
        );
    }
    assert!(
        game.state.looked_at_cards.is_empty(),
        "looked_at_cards must be completely empty after discard_remaining"
    );
}

#[test]
fn rin_bp5_014_heart_colors_discards_all_three_unmatched_without_stranding() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let rin = game.new_id(RIN_BP5);
    let matching_member = game.new_id(HEART06_MEMBER);
    game.assert_card_identity(rin, RIN_BP5);

    let mut non_matches = Vec::new();
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(matching_member);
    for _ in 0..3 {
        let nm = game.new_id(NON_MATCH_LIVE);
        non_matches.push(nm);
        game.state.player1.main_deck.cards.push(nm);
    }
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(game.id(FILLER_MEMBER));
    }
    game.state.player1.waitroom.cards.clear();
    game.add_to_hand(rin);
    let cost_fodder = game.new_id(FILLER_MEMBER);
    game.add_to_hand(cost_fodder);
    game.give_energy(20);

    game.play_to_stage(rin, MemberArea::Center);
    // Pay optional 1-card hand-discard cost.
    game.assert_pending_choice_type("SelectCard", "Rin optional hand-discard cost prompt");
    game.select_indices(&[0]);
    game.assert_pending_choice_type("SelectCard", "Rin look-4 heart_colors prompt");
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&matching_member),
        "matching heart06 member must be added to hand"
    );
    for &nm in &non_matches {
        assert!(
            game.state.player1.waitroom.cards.contains(&nm),
            "unmatched looked-at card {nm} must reach waitroom (not stranded)"
        );
    }
    assert!(
        game.state.looked_at_cards.is_empty(),
        "looked_at_cards must be empty after discard_remaining"
    );
}

#[test]
fn ceras_bp8_007_heart_colors_live_look_discards_all_four_unmatched_members() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let ceras = game.new_id(CERAS_BP8);
    let matching_live = game.new_id(HEART06_LIVE);
    game.assert_card_identity(ceras, CERAS_BP8);

    let mut non_matches = Vec::new();
    game.state.player1.main_deck.cards.clear();
    game.state.player1.main_deck.cards.push(matching_live);
    for _ in 0..4 {
        let nm = game.new_id(FILLER_MEMBER);
        non_matches.push(nm);
        game.state.player1.main_deck.cards.push(nm);
    }
    for _ in 0..10 {
        game.state.player1.main_deck.cards.push(game.id(FILLER_MEMBER));
    }
    game.state.player1.waitroom.cards.clear();
    game.add_to_hand(ceras);
    game.give_energy(20);

    game.play_to_stage(ceras, MemberArea::Center);
    game.assert_pending_choice_type("SelectCard", "Ceras look-5 heart06 live prompt");
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);

    assert!(
        game.state.player1.hand.cards.contains(&matching_live),
        "matching heart06 live must be added to hand"
    );
    for &nm in &non_matches {
        assert!(
            game.state.player1.waitroom.cards.contains(&nm),
            "unmatched looked-at member {nm} must reach waitroom (not stranded)"
        );
    }
    assert!(
        game.state.looked_at_cards.is_empty(),
        "looked_at_cards must be empty after discard_remaining"
    );
}
