//! Group membership: the two vocabularies in `engine/rules/rules.txt` 付録 A, and
//! which `Card` field each one is answered from.
//!
//! 付録 A prints two SEPARATE lists:
//!
//!   グループ名称: μ's, Aqours, 虹ヶ咲, Liella!, 蓮ノ空, A-RISE, Saint Snow,
//!                Sunny Passion
//!   ユニット名称: Printemps, BiBi, lily white, CYaRon！, AZALEA, Guilty Kiss,
//!                QU4RTZ, A・ZU・NA, DiverDiva, R3BIRTH, CatChu!, KALEIDOSCORE,
//!                5yncri5e!, スリーズブーケ, DOLLCHESTRA, みらくらぱーく！,
//!                Edel Note, AiScReam
//!
//! A card's `unit` field carries a **ユニット名称** (or one of the three groups
//! that are their own unit — A-RISE / Saint Snow / Sunny Passion). A card's
//! `series` field carries the work it is printed in. `card_matches_group_str`
//! (`engine/src/ability/util.rs`) answers a filter from, in order: `unit`, the
//! (always empty) `group` field, the card name, `series`, and any constant
//! `set_card_identity` ability. So a ユニット名称 filter resolves on `unit` and a
//! グループ名称 filter resolves on `series` — and, for the three groups that are
//! their own unit name, on `unit` as well.
//!
//! ## What this file used to claim, and why every claim was wrong
//!
//! It recorded three deferral notes, all three built on a wrong unit→group map:
//!
//! * 「BiBi is an Aqours unit」 — BiBi is a **μ's** unit. A BiBi card failing an
//!   『Aqours』 filter is the matcher being RIGHT.
//! * 「みらくらぱーく！ is one of μ's ユニット名称」 — it is 蓮ノ空's unit (its cards
//!   print in `ラブライブ！蓮ノ空女学院スクールアイドルクラブ`). Rejecting it from a
//!   『μ's』 filter is also RIGHT.
//! * 「AiScReam is Sunny Passion's unit, so 『Sunny Passion』 is unsatisfiable」 —
//!   AiScReam is 蓮ノ空's. 『Sunny Passion』 resolves on `unit == "Sunny Passion"`,
//!   which 10 cards carry; 3 abilities filter on it.
//!
//! The three negatives are kept below as the CORRECT answers, and each is paired
//! with the positive that makes it meaningful — a matcher that returned false for
//! everything would satisfy all three negatives on its own.

use crate::helpers::*;
use rabuka_engine::ability::util::card_matches_group_str;

fn matches(game: &TestGame, card_no: &str, group: &str) -> bool {
    let id = game.id_ref(card_no);
    card_matches_group_str(&game.db, id, Some(group))
}

/// Every ユニット名称 in 付録 A resolves as a filter, on `unit`.
///
/// One row per printed unit name, so a name that silently stops matching is a
/// red test rather than a quiet gap. AiScReam is absent from the member list
/// (its only card is a ライブ) and is covered separately below.
#[test]
fn every_unit_name_in_the_appendix_resolves_as_a_filter() {
    let db = load_real_database();
    let game = TestGame::new(db);

    for (unit, card_no) in [
        ("Printemps", "PL!-pb2-001-PP"),
        ("BiBi", "PL!-pb2-002-PP"),
        ("lily white", "PL!-pb2-004-PP"),
        ("CYaRon！", "PL!S-cl1-001-CL"),
        ("AZALEA", "PL!S-cl1-003-CL"),
        ("Guilty Kiss", "PL!S-cl1-002-CL"),
        ("QU4RTZ", "PL!N-bp7-002-P"),
        ("A・ZU・NA", "PL!N-bp7-001-P"),
        ("DiverDiva", "PL!N-bp7-004-P"),
        ("R3BIRTH", "PL!N-bp7-010-P"),
        ("CatChu!", "PL!SP-bp7-001-P"),
        ("KALEIDOSCORE", "PL!SP-bp7-002-P"),
        ("5yncri5e!", "PL!SP-bp7-003-P"),
        ("スリーズブーケ", "PL!HS-bp6-001-P"),
        ("DOLLCHESTRA", "PL!HS-bp6-002-P"),
        ("みらくらぱーく！", "PL!HS-bp6-003-P"),
        ("Edel Note", "PL!HS-bp6-007-P"),
        ("A-RISE", "PL!-bp5-111-P＋"),
        ("Saint Snow", "PL!S-bp5-111-P＋"),
        ("Sunny Passion", "PL!SP-bp5-111-P＋"),
    ] {
        let id = game.id_ref(card_no);
        assert_eq!(
            game.db.get_card(id).and_then(|c| c.unit.as_deref()),
            Some(unit),
            "fixture: {} must carry unit {:?}",
            card_no,
            unit
        );
        assert!(
            matches(&game, card_no, unit),
            "『{}』 must resolve for {} — a ユニット名称 filter reads `unit`",
            unit,
            card_no
        );
    }
}

/// The five canonical グループ名称 resolve through `series` (and, incidentally,
/// through `unit` for the three that are also their own unit name).
#[test]
fn every_canonical_group_name_resolves_as_a_filter() {
    let db = load_real_database();
    let game = TestGame::new(db);

    for (group, card_no, why) in [
        ("μ's", "PL!-sd1-001-SD", "Printemps member, ラブライブ！ series"),
        ("Aqours", "PL!S-PR-013-PR", "Aqours member, サンシャイン series"),
        ("虹ヶ咲", "PL!N-sd1-001-SD", "A・ZU・NA member, 虹ヶ咲 series"),
        ("Liella!", "PL!SP-pb2-025-P", "Liella! live, スーパースター series"),
        ("蓮ノ空", "PL!HS-bp1-001-R", "スリーズブーケ member, 蓮ノ空 series"),
    ] {
        assert!(
            matches(&game, card_no, group),
            "『{}』 must resolve for {} ({})",
            group,
            card_no,
            why
        );
    }
}

/// A ユニット名称 filter is NOT a グループ名称 filter: a BiBi card answers
/// 『BiBi』 and does not answer 『Aqours』, because BiBi is a μ's unit.
#[test]
fn a_bibi_card_matches_its_unit_and_its_group_but_not_aqours() {
    let db = load_real_database();
    let game = TestGame::new(db);

    let bibi = "PL!-sd1-002-SD"; // 絢瀬 絵里, unit BiBi, series ラブライブ！
    assert_eq!(
        game.db
            .get_card(game.id_ref(bibi))
            .and_then(|c| c.unit.as_deref()),
        Some("BiBi"),
        "fixture"
    );

    assert!(matches(&game, bibi, "BiBi"), "the unit name resolves");
    assert!(
        matches(&game, bibi, "μ's"),
        "BiBi is a μ's unit, so the GROUP filter must see this card too"
    );
    assert!(
        !matches(&game, bibi, "Aqours"),
        "BiBi is not an Aqours unit — 『Aqours』 must reject this card"
    );
}

/// A 蓮ノ空 card is invisible to a 『μ's』 filter, and visible to 『蓮ノ空』.
/// みらくらぱーく！ is a 蓮ノ空 unit; μ's renamed nothing.
#[test]
fn a_muren_card_matches_hasunosora_but_not_mus() {
    let db = load_real_database();
    let game = TestGame::new(db);

    // ド！ド！ド！ — unit みらくらぱーく！, series 蓮ノ空. This print spells the
    // unit with a HALF-WIDTH 「!」 (the other 61 cards use the full-width 「！」),
    // which is why the folding below matters.
    let muren = "PL!HS-bp1-023-L";
    assert_eq!(
        game.db
            .get_card(game.id_ref(muren))
            .and_then(|c| c.unit.as_deref()),
        Some("みらくらぱーく!"),
        "fixture: this print uses the half-width 「!」"
    );

    assert!(
        matches(&game, muren, "みらくらぱーく！"),
        "the unit name itself resolves"
    );
    assert!(
        matches(&game, muren, "蓮ノ空"),
        "みらくらぱーく！ is a 蓮ノ空 unit, so 『蓮ノ空』 must see it"
    );
    assert!(
        !matches(&game, muren, "μ's"),
        "…and 『μ's』 must not — the two groups are different franchises"
    );
}

/// 『Sunny Passion』 is satisfiable: the group is its own unit name, so the
/// `unit == group` arm answers it even though `card_series_matches_group` has no
/// arm for it. 10 cards carry `unit: "Sunny Passion"` and 3 abilities filter on
/// it, so "unsatisfiable" was never true.
#[test]
fn sunny_passion_resolves_through_the_unit_field() {
    let db = load_real_database();
    let game = TestGame::new(db);

    let sunny = "PL!SP-bp5-111-P＋"; // 柊摩央
    assert_eq!(
        game.db
            .get_card(game.id_ref(sunny))
            .and_then(|c| c.unit.as_deref()),
        Some("Sunny Passion"),
        "fixture"
    );
    assert!(
        matches(&game, sunny, "Sunny Passion"),
        "『Sunny Passion』 must resolve on `unit`"
    );
    // …and AiScReam is a DIFFERENT unit (蓮ノ空's), so the same filter rejects it.
    assert!(
        !matches(&game, "LL-PR-004-PR", "Sunny Passion"),
        "AiScReam is not Sunny Passion — the filter must reject it"
    );
    assert!(
        matches(&game, "LL-PR-004-PR", "AiScReam"),
        "…while its own unit name resolves"
    );
}

/// The corpus spells two unit names more than one way, and the matcher has to
/// fold the spellings or a filter silently skips half the cards:
///
/// * みらくらぱーく！ (61 cards, full-width ！) and みらくらぱーく! (45 cards,
///   half-width !) — `norm_group_name` folds ！→!.
/// * Edel Note (49) and EdelNote (8) — `eq_ignoring_whitespace`.
///
/// The filter string is always the FULL-WIDTH / SPACED spelling, because that is
/// what the card text prints; the half-width / unspaced cards are the ones that
/// have to be folded in.
#[test]
fn alternate_spellings_of_a_unit_name_are_folded() {
    let db = load_real_database();
    let game = TestGame::new(db);

    for (filter, half_width_card, spaced_card) in [
        ("みらくらぱーく！", "PL!HS-bp2-026-L＋", "PL!HS-bp6-003-P"),
        ("Edel Note", "PL!HS-pb1-007-P＋", "PL!HS-bp6-007-P"),
    ] {
        for card_no in [half_width_card, spaced_card] {
            assert!(
                matches(&game, card_no, filter),
                "『{}』 must see {} — the corpus spells this unit both ways and a \
                 filter that only matches the printed spelling silently skips the \
                 other cards",
                filter,
                card_no
            );
        }
    }
}
