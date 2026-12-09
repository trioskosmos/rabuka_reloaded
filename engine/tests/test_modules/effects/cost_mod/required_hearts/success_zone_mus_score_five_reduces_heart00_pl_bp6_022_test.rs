//! `PL!-bp6-022-L` / `-SRL` Dreamin' Go! Go!! ab#0 (常時):
//!
//!   このカードが自分の成功ライブカード置き場にあるかぎり、自分の元々のスコアが
//!   ５以上の『μ's』のライブカードの必要ハートを heart0 を２つ減らす。この効果は
//!   重複しない。
//!
//! # Why this is a separate file
//!
//! The baseline listed 709 as covered-but-undriven. `PL!-bp6-022` appears in
//! `debut_reveal_success_zone_replacement_q256_test.rs` and
//! `live_phase_success_zone_replacement_q256_test.rs`, but those tests are about the
//! Q256 *replacement* arm (「代わりに控え室にある『μ's』のライブカードを置く」), not
//! about this required-heart reduction.
//!
//! # What "working as written" pins here
//!
//!   * The clause reads 「元々のスコアが５以上の」 — the ORIGINAL score, so a live's
//!     printed number decides, and the boundary at 5 is pinned from both sides.
//!   * 『μ's』 only: a live from another series is not touched.
//!   * 「この効果は重複しない」 — two copies in the success zone must still be -2,
//!     not -4.
//!   * The reduction is `heart00` × 2 and must not touch the named colours
//!     (heart01 / heart06) in the same clause.
//!
//! @covers PL!-bp6-022 trigger = 常時
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::core::stats_pipeline::effective_need_heart;

const DREAMIN: &str = "PL!-bp6-022-L"; // μ's live, score 5
const MUS_HIGH: &str = "PL!-bp3-021-L"; // μ's, original score 6, ability-free
const MUS_LOW: &str = "PL!-bp3-020-L"; // μ's, original score 2, ability-free
const NON_MUS: &str = "PL!N-bp3-025-L"; // 虹ヶ咲 live, score 6 — qualifies on score but not on series
const FILLER: &str = "PL!-sd1-010-SD";

/// Put `copies` Dreamin' Go! Go!! cards in MY success live zone and a live in the
/// live zone, then let the constants pipeline settle.
fn board_with_dreamin(copies: usize, target_live: &str) -> (TestGame, i16) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    fill_decks(&mut game, filler);

    let live = game.id(target_live);
    game.assert_card_identity(live, target_live);
    game.state.player1.live_card_zone.cards.push(live);

    for _ in 0..copies {
        let dreamin = game.new_id(DREAMIN);
        let score = game.db.get_card(dreamin).unwrap().score;
        assert!(
            score.is_some_and(|s| s >= 5),
            "precondition: Dreamin' Go! Go!! must be a live, got score {score:?}"
        );
        game.state
            .player1
            .success_live_card_zone
            .cards
            .push(dreamin);
    }

    game.state.recalculate_constants();
    (game, live)
}

fn effective(game: &TestGame, live: i16) -> rabuka_engine::card::BaseHeart {
    effective_need_heart(
        game.db.get_card(live).unwrap().need_heart.as_ref(),
        live,
        &game.state.mods.need_heart_modifiers,
    )
    .expect("every live in this fixture prints a need_heart")
}

fn printed_heart0(card_no: &str) -> u8 {
    let db = load_real_database();
    let id = card_id(&db, card_no);
    db.get_card(id)
        .unwrap()
        .need_heart
        .as_ref()
        .unwrap()
        .hearts
        .get(&HeartColor::Heart00)
        .copied()
        .unwrap_or(0)
}

fn heart0_need(game: &TestGame, live: i16) -> u8 {
    effective(game, live)
        .hearts
        .get(&HeartColor::Heart00)
        .copied()
        .unwrap_or(0)
}

fn named_need(game: &TestGame, live: i16, colour: HeartColor) -> u8 {
    effective(game, live)
        .hearts
        .get(&colour)
        .copied()
        .unwrap_or(0)
}

/// The headline: a score-6 μ's live loses two heart00 from its requirement.
#[test]
fn dreamin_in_the_success_zone_reduces_heart00_by_two() {
    let printed = printed_heart0(MUS_HIGH);
    assert_eq!(printed, 7, "precondition: the target live prints 7 heart00");

    let (game, live) = board_with_dreamin(1, MUS_HIGH);
    assert_eq!(
        heart0_need(&game, live),
        printed - 2,
        "必要ハートをheart0を2つ減らす — a μ's live with original score 6 must need two \
         fewer heart00 while Dreamin' Go! Go!! sits in the success zone"
    );
    assert_eq!(
        named_need(&game, live, HeartColor::Heart01),
        3,
        "only heart00 is reduced — the named colours in the same clause stay as printed"
    );
    assert_eq!(
        named_need(&game, live, HeartColor::Heart06),
        4,
        "only heart00 is reduced — heart06 stays as printed"
    );
}

/// 「元々のスコアが５以上の」 is the boundary: a printed score 2 live is untouched.
#[test]
fn a_live_with_original_score_below_five_is_not_reduced() {
    let (game, live) = board_with_dreamin(1, MUS_LOW);

    let score = game.db.get_card(live).unwrap().score;
    assert!(
        score.is_some_and(|s| s < 5),
        "precondition: the target live must print a score below 5, got {score:?}"
    );
    assert_eq!(
        heart0_need(&game, live),
        printed_heart0(MUS_LOW),
        "元々のスコアが５以上の — a μ's live whose ORIGINAL score is 2 must keep its \
         printed heart00 requirement"
    );
}

/// 「この効果は重複しない」 — two copies in the success zone are still -2.
#[test]
fn two_copies_do_not_stack_the_reduction() {
    let (one_copy, live_one) = board_with_dreamin(1, MUS_HIGH);
    let one = heart0_need(&one_copy, live_one);

    let (two_copies, live_two) = board_with_dreamin(2, MUS_HIGH);
    let two = heart0_need(&two_copies, live_two);

    assert_eq!(
        one, two,
        "この効果は重複しない — a second Dreamin' Go! Go!! in the success zone must not \
         deepen the reduction: {one} with one copy vs {two} with two"
    );
    assert_eq!(two, 5, "the requirement must be 7 - 2 = 5, not 7 - 4");
}

/// A live from another series is not a 『μ's』 live and must keep its requirement.
#[test]
fn a_non_mus_live_is_not_reduced() {
    let (game, live) = board_with_dreamin(1, NON_MUS);

    let score = game.db.get_card(live).unwrap().score;
    assert!(
        score.is_some_and(|s| s >= 5),
        "precondition: the non-μ's live must CLEAR the score gate, got {score:?} — \
         otherwise this negative would be vacuous and the series filter unproven"
    );
    assert_eq!(
        heart0_need(&game, live),
        printed_heart0(NON_MUS),
        "『μ's』のライブカード — a live from another series must keep its printed heart00 \
         requirement"
    );
}
