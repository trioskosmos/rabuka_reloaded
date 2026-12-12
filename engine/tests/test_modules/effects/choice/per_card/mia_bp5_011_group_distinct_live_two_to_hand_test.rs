//! PL!N-bp5-011-AR ミア・テイラー 登場.
//!
//! 「以下から1つを選ぶ。
//!  ・自分の控え室にカード名が異なるライブカードが3枚以上ある場合、自分の控え室から
//!    ライブカードを1枚手札に加える。
//!  ・自分の控え室にグループ名が異なるライブカードが3枚以上ある場合、自分の控え室から
//!    ライブカードを2枚手札に加える。」
//!
//! Option 2's *condition* is group-name-distinct; the retrieval itself is a plain
//! 「ライブカードを2枚手札に加える」 with NO name restriction. The parser's
//! `_post_fix_cost_and_select` matched the bare 「名が異なる」 inside
//! 「グルー**プ名が異なる**」 and stamped `distinct: card_name` on the option, so
//! the move deduped its two picks by card name and — because `move` clears the
//! whole move when the deduped count drops below `count` — moved NOTHING when the
//! two chosen lives shared a name.
use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::zones::MemberArea;

const MIA: &str = "PL!N-bp5-011-AR";
const FILLER: &str = "PL!-sd1-010-SD";
const LIVE_MUSE: &str = "PL!-sd1-019-SD"; // μ's
const LIVE_NIJI: &str = "PL!N-sd1-028-SD"; // 虹ヶ咲
const LIVE_LIELLA: &str = "PL!SP-bp1-023-L"; // Liella!

/// Assert the pending prompt is Mia's debut choice and that it offers the group
/// branch (the second bullet).
fn assert_mia_debut_choice(game: &mut TestGame) {
    match game.get_pending_choice().clone() {
        Choice::SelectTarget { description, .. } => {
            assert!(
                description.contains("グループ名が異なる"),
                "debut choice must offer the group-distinct branch, got {:?}",
                description
            );
        }
        other => panic!("expected Mia's debut choice, got {:?}", other),
    }
}

/// ミア's option 2 (グループ名が異なる three lives in discard → add 2 lives) must
/// add exactly two lives even when the two chosen share a card name. The printed
/// clause restricts the *condition*, not the two cards retrieved.
#[test]
fn mia_group_distinct_option_adds_two_same_named_lives() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let mia = game.id(MIA);
    game.assert_card_identity(mia, MIA);
    game.assert_card_cost(mia, 11);

    let muse = game.id(LIVE_MUSE);
    let muse2 = game.id(LIVE_MUSE);
    let niji = game.id(LIVE_NIJI);
    let liella = game.id(LIVE_LIELLA);
    game.assert_same_card_name(muse, muse2, "two copies of the same μ's live");
    assert_ne!(muse, muse2, "two separate card instances");
    game.assert_card_in_group(muse, "μ's", "μ's live");
    game.assert_card_in_group(niji, "虹ヶ咲", "虹ヶ咲 live");
    game.assert_card_in_group(liella, "Liella!", "Liella! live");
    game.assert_distinct_card_names(muse, niji, "μ's vs 虹ヶ咲");

    // Discard: three distinct group names (μ's, 虹ヶ咲, Liella!), the two μ's
    // copies sharing a name — satisfies option 2's group-distinct condition.
    game.add_to_discard(muse);
    game.add_to_discard(muse2);
    game.add_to_discard(niji);
    game.add_to_discard(liella);

    game.add_to_hand(mia);
    game.add_to_hand(game.id(FILLER));
    game.give_energy(20);

    game.play_to_stage(mia, MemberArea::Center);
    let hand_before = game.state.player1.hand.cards.len();

    // Take the group branch (option index 1).
    assert_mia_debut_choice(&mut game);
    game.select_choice_option(1);

    // The group branch prompts for the two lives to add; choose the two
    // same-named μ's lives.
    assert!(
        game.has_pending_choice(),
        "the group branch must prompt for the two lives to add"
    );
    game.try_select_indices(&[0, 1]).unwrap();
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    let gained = game.state.player1.hand.cards.len() - hand_before;
    assert_eq!(
        gained, 2,
        "グループ名が異なる → ライブカードを2枚手札に加える must add BOTH chosen \
         lives even though they share a name (hand {:?})",
        game.state.player1.hand.cards
    );
    assert!(
        !game.state.player1.waitroom.cards.contains(&muse)
            && !game.state.player1.waitroom.cards.contains(&muse2),
        "both same-named μ's lives must have left the discard (waitroom {:?})",
        game.state.player1.waitroom.cards
    );
}
