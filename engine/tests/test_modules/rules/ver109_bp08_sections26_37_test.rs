//! Sections 26, 36, 37 of ver.1.09 / BP08 — split out of
//! `ver109_bp08_test.rs` (T6): yell-reveal counting (Hello/Shioriko), Library
//! E-cost recycle + deck-size score, EdelinieN per-unit score/hearts.
//! Assertions unchanged. (Sections 27–35 were extracted earlier to
//! `bp08_sections/`; their stub comments ride along below.)
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::zones::MemberArea;

fn setup() -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let filler = game.new_id("PL!-sd1-010-SD");
    fill_decks(&mut game, filler);
    game
}

// ---------------------------------------------------------------------------
// 26. PL!-bp8-022-L / PL!N-bp8-010-P — エールにより公開された自分のカード counts
// ---------------------------------------------------------------------------
//
// Both cards count the YELL REVEAL buffer and both were encoding the WRONG
// question, in a way no freshness gate can see:
//
// * PL!-bp8-022-L (Hello,星を数えて) — 「{{blade_heart05.png|b_heart05}}を持つ
//   カードが5枚以上」. The blade-heart icon was only recognised for the ORANGE
//   heart (`{{blade_heart08.png`), so the condition came out as a bare
//   `card_count_condition` with NO filter at all and counted every revealed
//   card. `_fix_leaked_condition_heart_colors` then stripped the filter a second
//   time, because its exemption named `{{blade_heart08.png` alone.
// * PL!N-bp8-010-P (三船栞子) — 「ブレードハートを持たない『虹ヶ咲』の
//   メンバーカードが3枚以上」. The polarity is right (the count path reads
//   `negation` as PROPERTY polarity), but the GROUP and CARD-TYPE filters only
//   survive if the count goes through `matching_card_ids`, so the boundary cases
//   below are the ones that pin it.
//
// The blue-blade case also needed an engine change: `b_heart05` parses to
// `Heart05`, so once the filter WAS emitted it would have been read against
// `base_heart` and counted printed base-heart cards instead. `b_heart05` is a
// BLADE heart — `card_holds_blade_heart_color` is the predicate that says so.

const HELLO: &str = "PL!-bp8-022-L"; // live, ab#0: 5 blue-blade-heart reveals → +1
const SHIORIKO: &str = "PL!N-bp8-010-P"; // member, ab#0: 3 bladeless 虹ヶ咲 reveals → +1
/// Vanilla member printing the BLUE blade heart (b_heart05) — the counted kind
/// for Hello,星を数えて.
const BLUE_BLADE_MEMBER: &str = "PL!HS-sd1-010-SD";
/// Vanilla member printing a blade heart of ANOTHER colour (b_heart06), so the
/// colour filter is isolated from the "has a blade heart at all" test.
const OTHER_BLADE_MEMBER: &str = "PL!-bp3-015-N";
/// 『虹ヶ咲』 members with NO blade heart — the counted kind for 三船栞子.
const NIJI_BLADELESS_A: &str = "PL!N-bp1-018-N";
const NIJI_BLADELESS_B: &str = "PL!N-bp1-020-N";
const NIJI_BLADELESS_C: &str = "PL!N-bp1-023-N";
/// 『虹ヶ咲』 member WITH a blade heart — fails 「持たない」.
const NIJI_WITH_BLADE: &str = "PL!N-bp1-003-P";
/// Liella! member with no blade heart — fails the group alone.
const OTHER_GROUP_BLADELESS: &str = "PL!SP-sd1-002-SD";

fn reveal(game: &mut TestGame, cards: &[&str]) -> Vec<i16> {
    let mut ids = Vec::new();
    for no in cards {
        let id = game.id(no);
        game.state.push_revealed_card(id, None, false, Some(0), rabuka_engine::game_state::RevealType::Yell);
        ids.push(id);
    }
    ids
}

/// Score modifier on the live card itself (「このカードのスコアを＋１する」).
fn hello_score(qualifying: &[&str], other: &[&str]) -> i16 {
    let mut game = setup();
    let live = game.id(HELLO);
    game.state.player1.live_card_zone.cards.push(live);
    reveal(&mut game, qualifying);
    reveal(&mut game, other);
    fire_trigger(
        &mut game,
        live,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    game.drain_auto_ability_choices();
    game.state.mods.get_score_modifier(live)
}

#[test]
fn hello_counts_five_cards_holding_the_blue_blade_heart() {
    assert_eq!(
        hello_score(
            &[
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
            ],
            &[]
        ),
        1,
        "five revealed cards printing {{blade_heart05.png|b_heart05}} → ＋１"
    );
}

#[test]
fn hello_does_not_count_cards_with_a_different_blade_heart() {
    // THE DISCRIMINATOR: five revealed cards, none of them blue-bladed. The old
    // encoding had no filter at all, so this returned 1.
    assert_eq!(
        hello_score(
            &[
                OTHER_BLADE_MEMBER,
                OTHER_BLADE_MEMBER,
                OTHER_BLADE_MEMBER,
                OTHER_BLADE_MEMBER,
                OTHER_BLADE_MEMBER,
            ],
            &[]
        ),
        0,
        "「b_heart05を持つカード」 — a b_heart06 card is not one"
    );
}

#[test]
fn hello_counts_only_the_matching_reveals_out_of_a_larger_pool() {
    // Six revealed cards, only four of them blue-bladed: a plain 「5枚以上」
    // over the reveal buffer passes, a FILTERED count does not.
    assert_eq!(
        hello_score(
            &[
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
            ],
            &[OTHER_BLADE_MEMBER, OTHER_BLADE_MEMBER]
        ),
        0,
        "four qualifying out of six revealed is still under 「5枚以上」"
    );
}

#[test]
fn hello_needs_five_not_four() {
    assert_eq!(
        hello_score(
            &[
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
                BLUE_BLADE_MEMBER,
            ],
            &[]
        ),
        0,
        "「5枚以上」 — four is below the bound"
    );
}

#[test]
fn hello_scores_nothing_on_an_empty_reveal_buffer() {
    assert_eq!(hello_score(&[], &[]), 0, "no reveals, no bonus");
}

/// The live-total accumulator for 三船栞子's 「ライブの合計スコアを＋１する」.
fn shioriko_live_total(revealed: &[&str]) -> i16 {
    let mut game = setup();
    let shioriko = game.id(SHIORIKO);
    game.add_to_stage(MemberArea::Center, shioriko);
    reveal(&mut game, revealed);
    fire_trigger(
        &mut game,
        shioriko,
        AbilityTrigger::LiveSuccess,
        "ライブ成功時",
    );
    game.drain_auto_ability_choices();
    game.state.mods.p1_constant_total_score_bonus
}

#[test]
fn shioriko_scores_three_bladeless_nijigasaki_members() {
    assert_eq!(
        shioriko_live_total(&[NIJI_BLADELESS_A, NIJI_BLADELESS_B, NIJI_BLADELESS_C]),
        1,
        "three 『虹ヶ咲』 members without a blade heart → ライブの合計スコア ＋１"
    );
}

#[test]
fn shioriko_needs_three_not_two() {
    assert_eq!(
        shioriko_live_total(&[NIJI_BLADELESS_A, NIJI_BLADELESS_B]),
        0,
        "「3枚以上」 — two is below the bound"
    );
}

#[test]
fn shioriko_excludes_nijigasaki_members_that_have_a_blade_heart() {
    // THE DISCRIMINATOR for the polarity: two qualifying cards plus a third
    // 虹ヶ咲 member that DOES print a blade heart. If 「持たない」 were read as
    // clause negation over an existence test, or dropped, this would pass.
    assert_eq!(
        shioriko_live_total(&[NIJI_BLADELESS_A, NIJI_BLADELESS_B, NIJI_WITH_BLADE]),
        0,
        "「ブレードハートを持たない」 — the third card is disqualified by its blade heart"
    );
}

#[test]
fn shioriko_excludes_bladeless_members_of_another_group() {
    assert_eq!(
        shioriko_live_total(&[NIJI_BLADELESS_A, NIJI_BLADELESS_B, OTHER_GROUP_BLADELESS]),
        0,
        "「『虹ヶ咲』のメンバーカード」 — a Liella! member is not counted"
    );
}

#[test]
fn shioriko_scores_nothing_on_an_empty_reveal_buffer() {
    assert_eq!(shioriko_live_total(&[]), 0, "no reveals, no bonus");
}

// Section 27 (PL!HS-bp8-009-N 日野下花帆) moved to `bp08_sections/hanaho_test.rs`.

// Section 28 (PL!N-bp8-025-L 虹色Passions！) moved to `bp08_sections/nijiiro_test.rs`.

// ---------------------------------------------------------------------------
// 29–35. Wave 7 — the six remaining `move_cards` rows plus the second yell
//        payoff, driven end-to-end through real gameplay.
//
// Two engine gaps surfaced behind a clean `refresh.py --check`:
//
//  * A discard-sourced `self_cost` (§29) had no `is_self_cost` branch in
//    `resolve_from_standard_zone`. It raised a "Select 0 cards from the
//    waiting room" prompt whose shared destination was then overwritten by
//    the ability's EFFECT, so the card being paid landed in HAND instead of
//    the deck bottom.
//  * `resolve_from_revealed_cards` (§30) scanned the whole global reveal
//    buffer, so 「自分のカード」 happily took an OPPONENT-owned yell reveal.
//    The condition side already scoped by seat; the move side now does too.
// ---------------------------------------------------------------------------

// Section 29 (PL!-bp8-006-P 西木野真姫) moved to `bp08_sections/maki_test.rs`.

// Section 30 (PL!-bp8-008-P 小泉花陽) moved to `bp08_sections/hanayo_yell_test.rs`.

// ---------------------------------------------------------------------------
// Section 31 (PL!-bp8-012-N 南ことり) moved to `bp08_sections/kotori_test.rs`.

// Section 32 (PL!HS-bp8-010-N 村野さやか) moved to `bp08_sections/sayaka_test.rs`.

// ---------------------------------------------------------------------------
// Section 33 (PL!HS-bp8-011-N 大沢瑠璃乃) moved to `bp08_sections/rurino_test.rs`.

// Section 34 (PL!HS-bp8-016-N 桂城 泉) moved to `bp08_sections/izumi_test.rs`.

// ---------------------------------------------------------------------------
// Section 35 (PL!N-bp8-003-P 桜坂しずく) moved to `bp08_sections/shizuku_test.rs`.

// ---------------------------------------------------------------------------
// 36. PL!HS-bp8-019-L 不思議と君とライブラリー — E-cost recycle + deck-size score
// ---------------------------------------------------------------------------
//
// ab#0 「{{icon_energy.png|E}}支払ってもよい：自分の控え室にあるすべてのコスト9
// 以下のメンバーカードをシャッフルし、デッキの下に置く」 — `all: true` over a
// `cost_limit: 9` / `<=` filter, so both the ceiling and the member-card type
// have to hold; a live card in the discard proves the type filter.
//
// ab#1 「自分のステージに『スリーズブーケ』のメンバーがおり、かつ自分のデッキに
// カードが35枚以上ある場合、このカードのスコアを＋２する」 — the deck count is
// the DISCRIMINATOR for a parser bug: `_propagate_compound_branch_context`
// copied the sibling leg's `card_type: member_card` into this count, so
// 「デッキに**カード**が35枚以上」 read only the member cards. A 35-card deck of
// 30 members + 5 lives scored 0 before the fix and 2 after it.

const W8_LIBRARY: &str = "PL!HS-bp8-019-L";
const W8_EDEL: &str = "PL!HS-bp8-023-L";
/// 『スリーズブーケ』 member, cost 2 — also satisfies the stage half of ab#1.
const W8_SLICE_2: &str = "PL!HS-bp1-007-P";
/// 『スリーズブーケ』 member, cost 9 — the INCLUSIVE edge of 「コスト9以下」.
const W8_SLICE_9: &str = "PL!HS-PR-007-PR";
/// 『蓮ノ空』 member, cost 10 — one over the printed ceiling.
const W8_REN_10: &str = "PL!HS-PR-001-PR";
/// An 『Edel Note』 LIVE card. Used as a non-member in the discard (type filter)
/// and as deck padding that must not count towards a MEMBER total.
const W8_EDEL_LIVE: &str = "PL!HS-bp5-022-L";

/// Fire ab#0 with `extra` cards in the discard, answer the optional E cost, and
/// return the game plus [live, extra...] ids.
fn library_recycle(extra: &[&str], pay: bool) -> (TestGame, i16, Vec<i16>) {
    let mut game = setup();
    let live = game.id(W8_LIBRARY);
    game.state.player1.live_card_zone.cards.push(live);
    let mut ids = Vec::new();
    for no in extra {
        let id = game.new_id(no);
        game.state.player1.waitroom.cards.push(id);
        ids.push(id);
    }
    game.give_energy(3);
    fire_live_start(&mut game, live);
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectTarget"),
        "「{{icon_energy.png|E}}支払ってもよい」 must be offered as a pay/skip gate"
    );
    game.select_option(if pay { 1 } else { 0 });
    assert!(
        !game.has_pending_choice(),
        "the cost is one energy and the move is `all` — nothing else is selectable"
    );
    (game, live, ids)
}

#[test]
fn library_recycles_every_member_at_or_below_cost_nine() {
    let (game, _live, ids) = library_recycle(&[W8_SLICE_2, W8_SLICE_9], true);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        2,
        "「{{icon_energy.png|E}}」 — exactly one of the three energy was paid"
    );
    for id in &ids {
        assert!(
            game.state.player1.main_deck.cards.contains(id),
            "「すべてのコスト9以下のメンバーカード」 — every qualifying member moves"
        );
        assert!(
            !game.state.player1.waitroom.cards.contains(id),
            "and leaves the 控え室"
        );
    }
}

#[test]
fn library_leaves_a_cost_ten_member_behind() {
    let (game, _live, ids) = library_recycle(&[W8_SLICE_9, W8_REN_10], true);
    assert!(
        game.state.player1.main_deck.cards.contains(&ids[0]),
        "cost 9 is inside 「コスト9以下」"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[1]),
        "「コスト9以下」 — a cost-10 member is NOT recycled"
    );
}

#[test]
fn library_leaves_live_cards_in_the_discard() {
    let (game, _live, ids) = library_recycle(&[W8_EDEL_LIVE], true);
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "「メンバーカード」 — a live card is not a member card"
    );
}

#[test]
fn library_declining_the_energy_cost_recycles_nothing() {
    let (game, _live, ids) = library_recycle(&[W8_SLICE_2], false);
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        3,
        "declining the cost must not pay it"
    );
    assert!(
        game.state.player1.waitroom.cards.contains(&ids[0]),
        "「支払ってもよい：…」 — declining the cost declines the whole ability"
    );
}

/// Fire ab#1 (the second ライブ開始時 ability) and return the score modifier.
fn library_score(staged: bool, extra_deck_lives: usize) -> i16 {
    let mut game = setup();
    let live = game.id(W8_LIBRARY);
    game.state.player1.live_card_zone.cards.push(live);
    if staged {
        let member = game.id(W8_SLICE_2);
        game.add_to_stage(MemberArea::Center, member);
    }
    for _ in 0..extra_deck_lives {
        let id = game.new_id(W8_EDEL_LIVE);
        game.state.player1.main_deck.cards.push(id);
    }
    fire_trigger_nth(&mut game, live, AbilityTrigger::LiveStart, "ライブ開始時", 1);
    assert!(
        !game.has_pending_choice(),
        "ab#1 is unconditional once its condition holds — it must not prompt"
    );
    game.state.mods.get_score_modifier(live)
}

#[test]
fn library_scores_two_at_thirty_five_deck_cards() {
    // 30 filler MEMBERS + 5 LIVES = 35 cards, 30 of them members. The old
    // encoding counted only the member cards and scored nothing.
    assert_eq!(
        library_score(true, 5),
        2,
        "「自分のデッキにカードが35枚以上」 counts EVERY card, not just members"
    );
}

#[test]
fn library_needs_thirty_five_not_thirty_four() {
    assert_eq!(
        library_score(true, 4),
        0,
        "「35枚以上」 — 34 cards is one short"
    );
}

#[test]
fn library_needs_a_slice_member_on_stage() {
    assert_eq!(
        library_score(false, 5),
        0,
        "「自分のステージに『スリーズブーケ』のメンバーがおり」 — no member, no bonus"
    );
}

// ---------------------------------------------------------------------------
// 37. PL!HS-bp8-023-L EdelinieN — per 『Edel Note』 card in the success zone
// ---------------------------------------------------------------------------
//
// 「自分の成功ライブカード置き場にある『Edel Note』のカード1枚につき、このカード
// のスコアを＋３し、必要ハートを{{heart_06}}×3 {{heart_00}}×3 増やす」.
// `modify_required_hearts` treats `value` as PER COLOUR, so the two colours each
// get +3 per counted card — the printed 6 hearts are 3+3, not 3 split.

fn edel_fire(success_zone: &[&str]) -> (TestGame, i16) {
    let mut game = setup();
    let live = game.id(W8_EDEL);
    game.state.player1.live_card_zone.cards.push(live);
    for no in success_zone {
        let id = game.new_id(no);
        game.state.player1.success_live_card_zone.cards.push(id);
    }
    fire_live_start(&mut game, live);
    assert!(
        !game.has_pending_choice(),
        "the effect is a pure per-unit modifier — it must not prompt"
    );
    (game, live)
}

#[test]
fn edel_scores_three_per_edel_note_card() {
    let (game, live) = edel_fire(&[W8_EDEL_LIVE]);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        3,
        "「『Edel Note』のカード1枚につき…＋３」"
    );
}

#[test]
fn edel_adds_three_hearts_of_each_printed_colour_per_card() {
    let (game, live) = edel_fire(&[W8_EDEL_LIVE]);
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart06),
        3,
        "「必要ハートを{{heart_06.png|heart06}}{{heart_06.png|heart06}}{{heart_06.png|heart06}}…増やす」"
    );
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart00),
        3,
        "「…{{heart_00.png|heart0}}{{heart_00.png|heart0}}{{heart_00.png|heart0}}増やす」"
    );
}

#[test]
fn edel_scales_with_every_edel_note_card() {
    let (game, live) = edel_fire(&[W8_EDEL_LIVE, W8_EDEL_LIVE]);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        6,
        "「1枚につき」 — two cards is +6, not a flat +3"
    );
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart06),
        6,
        "and the hearts scale the same way"
    );
}

#[test]
fn edel_scores_nothing_without_an_edel_note_card() {
    let (game, live) = edel_fire(&[]);
    assert_eq!(
        game.state.mods.get_score_modifier(live),
        0,
        "an empty 成功ライブカード置き場 is zero units"
    );
    assert_eq!(
        game.state.mods.get_need_heart_modifier(live, HeartColor::Heart06),
        0,
        "and no hearts are added"
    );
}
