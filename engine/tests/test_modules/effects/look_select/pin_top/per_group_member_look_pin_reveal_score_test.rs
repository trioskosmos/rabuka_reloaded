use crate::helpers::*;
use crate::test_modules::support::ability_trigger_and_deck_setup::*;

#[test]
fn look_per_group_member_discards_remainder_without_score_for_member_reveal() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let l = g.id("PL!N-bp3-028-L");
    let n = g.id("PL!N-bp1-001-R");
    let f = g.id("PL!-sd1-010-SD");
    let n_copy2 = g.new_id("PL!N-bp1-001-R");
    let n_copy3 = g.new_id("PL!N-bp1-001-R");
    g.state.player1.stage.stage = [n, n_copy2, n_copy3];
    g.state.player1.hand.cards.push(l);
    fill_both_main_decks(&mut g, f);
    g.give_energy(5);
    trigger_printed_ability_and_resolve_choices(&mut g, l, "ライブ開始時");
    while g.has_pending_choice() {
        g.assert_choice_kind(&["SelectAutoAbility", "SelectCard"]);
        g.select_indices(&[0]);
    }
    // Deck was all fillers (no live card): the reveal cannot grant score.
    assert_eq!(
        g.state.mods.get_score_modifier(l),
        0,
        "no live card revealed means no score bonus"
    );
    // 3 cards were looked at (one per Niji member); at most 1 stays on deck,
    // so the waitroom must have received the rest of the peeked cards.
    assert!(
        g.state.player1.waitroom.cards.len() >= 2,
        "peeked cards (3 minus at most 1 kept) must go to the waitroom"
    );
}

/// The positive half the file above does not reach: after the per-unit
/// look/select drains a peeked filler to the waitroom, the deck's next top
/// card is revealed, and 「これによりライブカードを公開した場合、このカードの
/// スコアを＋１する」 (the conditional_on_result tail over `revealed_cards`
/// with `card_type: live_card`) must grant the +1.
///
/// The sequencing matters: the first two look/select prompts keep their peeked
/// filler on deck top (select [0]), the third one skips the placement so the
/// filler is drained and the scripted live card becomes the deck top the final
/// reveal reads.
#[test]
fn look_per_group_member_reveal_live_card_grants_score() {
    let db = load_real_database();
    let mut g = TestGame::new(db);
    let l = g.id("PL!N-bp3-028-L");
    let n = g.id("PL!N-bp1-001-R");
    let f = g.id("PL!-sd1-010-SD");
    let live = g.id("PL!-sd1-020-SD");
    let n_copy2 = g.new_id("PL!N-bp1-001-R");
    let n_copy3 = g.new_id("PL!N-bp1-001-R");
    g.state.player1.stage.stage = [n, n_copy2, n_copy3];
    g.state.player1.hand.cards.push(l);
    fill_both_main_decks(&mut g, f);
    // Deck top is index 0. One-card look windows auto-select, so the keep vs
    // drain auto-answer is the engine's policy, not ours: stock THREE live
    // cards on top so that whichever policy resolves the three "up to 1"
    // placements, the deck top the final reveal reads is a live card.
    for _ in 0..3 {
        g.state.player1.main_deck.cards.insert(0, live);
    }
    g.give_energy(5);
    trigger_printed_ability_and_resolve_choices(&mut g, l, "ライブ開始時");
    while g.has_pending_choice() {
        g.assert_choice_kind(&["SelectAutoAbility", "SelectCard"]);
        g.select_indices(&[0]);
    }
    assert!(
        g.state.revealed_cards.contains(&live),
        "the live card must be registered as revealed by the final reveal step"
    );
    assert_eq!(
        g.state.mods.get_score_modifier(l),
        1,
        "revealing a live card through the conditional_on_result tail must grant +1 score"
    );
}
