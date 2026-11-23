//! Q283 / Q284 / Q285 / Q286 — the ver.1.09 orange heart, read straight off
//! the rulebook.
//!
//! The four rulings are one question asked four ways, and the rules answer
//! each half explicitly:
//!
//! * **Q283** 「[橙ブレードハート]とは何ですか？」
//!   → 橙 is a heart colour (rule 2.1.1.1: 「桃、赤、黄、緑、青、紫、橙の各色」),
//!     and a blade heart printed as stacked blades is 「ブレードアイコンが無い
//!     ものと同じハートアイコン」 (rule 2.1.3) — so an orange blade heart is
//!     ONE orange heart, not a blade count.
//! * **Q284** 「[橙ハート]は必要ハートの支払いで使用できますか？」 → はい。
//!   Rule 2.11.3's second condition is a **total icon count** (「与えられた
//!   ハートアイコンの総数が…合計以上ある」), and an orange heart is a heart
//!   icon, so it satisfies the colourless (heart0) part of a requirement.
//! * **Q285** 「[ALLハート]や[ALLブレード]を[橙ブレードハート]として扱うことは
//!   できますか？」 → いいえ。Rule 2.1.1.3 / 8.3.16.1.1 limit the wildcard to
//!   桃・赤・黄・緑・青・紫.
//! * **Q286** 「能力で「好きなハートの色」を選ぶとき[橙ハート]を選ぶことはでき
//!   ますか？」 → いいえ。Rule 2.1.1.4.
//!
//! Q284 is the one that needed an engine change: orange hearts were dropped on
//! the floor by `cheer.rs`'s `idx < 8` guard, so they never reached the
//! requirement pool at all.

use crate::helpers::*;
use rabuka_engine::ability::types::Choice;
use rabuka_engine::card::{BaseHeart, CardDatabase, HeartColor, HeartMap};
use rabuka_engine::turn::live::process_yell_revealed_card_icons;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::HashMap;

/// Snow halation `PL!-bp8-023-L` — the only print carrying `b_heart08`.
const SNOW_HALATION: &str = "PL!-bp8-023-L";

/// `PL!HS-bp1-019-L` 「Dream Believers」 — need_heart is **heart0 ×4 only**, so
/// it isolates the colourless/total bucket from every colour requirement.
const DREAM_BELIEVERS: &str = "PL!HS-bp1-019-L";

/// `PL!N-bp8-029-L` 「Circle of Love」 — need_heart is **heart02 ×2 + heart0 ×1**.
/// Total 3, so three orange hearts reach the total but cannot touch heart02.
const CIRCLE_OF_LOVE: &str = "PL!N-bp8-029-L";

/// `PL!-bp6-006-P` 西木野真姫 ab#0 — 起動: discard 1, then 「好きなハートの色を
/// 1つ指定する」.  The cleanest way to reach a `SelectHeartColor` prompt in the
/// main phase.
const MAKI: &str = "PL!-bp6-006-P";

/// `LL-PR-004-PR` — a live card whose blade heart is the wildcard `b_all`.
const ALL_BLADE_CARD: &str = "LL-PR-004-PR";

fn empty_hearts() -> BaseHeart {
    BaseHeart {
        hearts: HeartMap::new(),
    }
}

fn orange(n: u8) -> BaseHeart {
    let mut h = empty_hearts();
    h.hearts.insert(HeartColor::Orange, n);
    h
}

fn no_need_mods() -> HashMap<i16, HashMap<HeartColor, rabuka_engine::core::game_modifiers::ModifierEntry>>
{
    HashMap::default()
}

// ─────────────────────────────────────────────────────────────
// Q283 — an orange blade heart is ONE orange heart
// ─────────────────────────────────────────────────────────────

/// Q283 + rule 2.1.3: 「[橙ブレードハート]は、ブレードハートのためブレードが
/// 重なって表記されます。これは、[橙ハート]と同じハートであることを意味します。」
///
/// So a yell-revealed Snow halation must contribute exactly ONE orange heart to
/// the live-owner pool — and that heart must reach the total, because rule
/// 2.11.3 counts total icons.
#[test]
fn q283_orange_blade_heart_is_one_orange_heart() {
    let db: std::sync::Arc<CardDatabase> = load_real_database();
    let card = db
        .get_card(card_id(&db, SNOW_HALATION))
        .expect("Snow halation must be in the database");

    // Premise: this print really carries the orange blade heart, printed once.
    assert!(
        card.blade_heart
            .as_ref()
            .is_some_and(|bh| bh.hearts.get(&HeartColor::Orange).copied() == Some(1)),
        "Q283 fixture: {SNOW_HALATION} must print b_heart08 exactly once"
    );

    let mut owned = empty_hearts();
    let mut total = [0u8; 8];
    let mut cheer = 0u8;
    process_yell_revealed_card_icons(card, None, &mut owned, &mut total, &mut cheer);

    assert_eq!(
        owned.hearts.get(&HeartColor::Orange).copied().unwrap_or(0),
        1,
        "Q283: one orange blade heart is one orange heart (rule 2.1.3)"
    );
    assert_eq!(
        total[0], 1,
        "Q283/Q284: the orange heart must reach the colourless/total bucket \
         (rule 2.11.3 counts total icons)"
    );
    // It is a HEART, not a draw/score icon.
    assert_eq!(cheer, 0, "Q283: an orange heart is not a cheer icon");
}

/// Q283 edge: an orange heart must NOT be recorded as a colourless BLADE-heart
/// colour, because `blade_hearts` is what colour predicates read to answer
/// 「[無]ブレードハートを持つ」.  Orange is read from `Card::blade_heart`.
#[test]
fn q283_orange_is_not_filed_as_a_colourless_blade_heart() {
    let db = load_real_database();
    let card = db.get_card(card_id(&db, SNOW_HALATION)).unwrap();

    let mut owned = empty_hearts();
    let mut total = [0u8; 8];
    let mut cheer = 0u8;
    let out = process_yell_revealed_card_icons(card, None, &mut owned, &mut total, &mut cheer);

    assert_eq!(
        out.blade_hearts[0], 0,
        "Q283: an orange blade heart is not a COLOURLESS blade heart"
    );
    assert_eq!(
        out.blade_hearts.iter().map(|n| *n as u16).sum::<u16>(),
        0,
        "Q283: no blade-heart COLOUR slot may claim the orange heart — orange \
         has no slot in the [u8; 8] colour array by design"
    );
}

// ─────────────────────────────────────────────────────────────
// Q284 — orange hearts pay the colourless part of a requirement
// ─────────────────────────────────────────────────────────────

/// Q284: four orange hearts satisfy 「Dream Believers」 (heart0 ×4, nothing
/// else).  Before the fix this returned false — the hearts never entered the
/// pool.
#[test]
fn q284_orange_hearts_satisfy_a_colourless_requirement() {
    let db = load_real_database();
    let live = card_id(&db, DREAM_BELIEVERS);

    // Premise: the live really asks for four colourless hearts and no colour.
    let need = db.get_card(live).unwrap().need_heart.clone().expect("live card must print 必要ハート");
    assert_eq!(
        need.hearts.get(&HeartColor::Heart00).copied(),
        Some(4),
        "Q284 fixture: {DREAM_BELIEVERS} must require heart0 ×4"
    );
    assert_eq!(
        need.hearts.keys().filter(|c| **c != HeartColor::Heart00).count(),
        0,
        "Q284 fixture: the requirement must have NO colour component"
    );

    let mods = no_need_mods();
    assert!(
        !TurnEngine::hearts_satisfy_lives(&empty_hearts(), &[live], &db, &mods),
        "Q284 control: with no hearts at all the requirement must fail"
    );
    assert!(
        !TurnEngine::hearts_satisfy_lives(&orange(3), &[live], &db, &mods),
        "Q284 edge: three orange hearts must not satisfy a four-heart requirement"
    );
    assert!(
        TurnEngine::hearts_satisfy_lives(&orange(4), &[live], &db, &mods),
        "Q284: four orange hearts satisfy heart0 ×4 — rule 2.11.3 counts total \
         icons, and 橙 is a heart colour (rule 2.1.1.1)"
    );
}

/// Q284 edge — the other half of the rule: an orange heart is a **total**, not
/// a **colour**.  Three orange hearts reach Circle of Love's total of 3 but must
/// leave its heart02 ×2 requirement unmet.
#[test]
fn q284_orange_hearts_cannot_fill_a_colour_requirement() {
    let db = load_real_database();
    let live = card_id(&db, CIRCLE_OF_LOVE);

    let need = db.get_card(live).unwrap().need_heart.clone().expect("live card must print 必要ハート");
    assert_eq!(
        need.hearts.get(&HeartColor::Heart02).copied(),
        Some(2),
        "Q284 fixture: {CIRCLE_OF_LOVE} must require heart02 ×2"
    );
    assert_eq!(
        need.hearts.get(&HeartColor::Heart00).copied(),
        Some(1),
        "Q284 fixture: and heart0 ×1, so the TOTAL is 3"
    );

    let mods = no_need_mods();
    assert!(
        !TurnEngine::hearts_satisfy_lives(&orange(3), &[live], &db, &mods),
        "Q284: three orange hearts match the total but NOT heart02 — orange is \
         never a specific colour"
    );

    // Positive control: the same three hearts, with heart02 supplied properly,
    // satisfy it — so the negative above is about colour, not about arithmetic.
    let mut mixed = orange(1);
    mixed.hearts.insert(HeartColor::Heart02, 2);
    assert!(
        TurnEngine::hearts_satisfy_lives(&mixed, &[live], &db, &mods),
        "Q284 control: heart02 ×2 + orange ×1 satisfies heart02 ×2 + heart0 ×1"
    );
}

// ─────────────────────────────────────────────────────────────
// Q285 — the wildcard is never orange
// ─────────────────────────────────────────────────────────────

/// Q285: 「[ALLハート]や[ALLブレード]を[橙ブレードハート]として扱うことはでき
/// ますか？」 → いいえ (rule 2.1.1.3 / 8.3.16.1.1 — the wildcard covers the six
/// colours only).
#[test]
fn q285_all_blade_heart_is_not_an_orange_blade_heart() {
    let db = load_real_database();
    let all_card = card_id(&db, ALL_BLADE_CARD);
    let snow = card_id(&db, SNOW_HALATION);

    // Premise: the control card really prints the wildcard blade heart.
    assert!(
        db.get_card(all_card)
            .unwrap()
            .blade_heart
            .as_ref()
            .is_some_and(|bh| bh.hearts.contains_key(&HeartColor::BAll)),
        "Q285 fixture: {ALL_BLADE_CARD} must print b_all"
    );

    assert!(
        !rabuka_engine::ability::util::card_has_orange_blade_heart(&db, all_card, false),
        "Q285: a wildcard [ALL] blade heart is NOT an orange blade heart"
    );
    assert!(
        rabuka_engine::ability::util::card_has_orange_blade_heart(&db, snow, false),
        "Q285 control: a printed b_heart08 IS an orange blade heart"
    );
}

/// Q285 edge: a wildcard heart may be spent on any of the six colours, but the
/// orange bucket is not one of them.  Dream Believers (heart0 ×4) is satisfied
/// by wildcards (they are hearts), while the orange *colour* stays untouched.
#[test]
fn q285_all_heart_icon_never_becomes_orange() {
    let db = load_real_database();
    let live = card_id(&db, DREAM_BELIEVERS);

    let mut wild = empty_hearts();
    wild.hearts.insert(HeartColor::All, 4);

    let mods = no_need_mods();
    assert!(
        TurnEngine::hearts_satisfy_lives(&wild, &[live], &db, &mods),
        "Q285 control: four wildcard hearts satisfy a heart0 ×4 requirement"
    );

    // The allocation must never label any of them orange.
    let allocs = TurnEngine::compute_allocations(&wild, &[live], &db, &mods);
    assert!(
        allocs.iter().all(|a| a.color != 8),
        "Q285: no allocation may convert an [ALL] icon into orange (colour \
         index 8); got {:?}",
        allocs.iter().map(|a| a.color).collect::<Vec<_>>()
    );
}

// ─────────────────────────────────────────────────────────────
// Q286 — orange can never be CHOSEN
// ─────────────────────────────────────────────────────────────

/// Q286: 「能力で「好きなハートの色」を選ぶとき[橙ハート]を選ぶことはできます
/// か？」 → いいえ (rule 2.1.1.4).
#[test]
fn q286_heart_colour_choice_never_offers_orange() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let maki = game.new_id(MAKI);
    let fodder = game.new_id("PL!-sd1-010-SD");
    game.state.player1.stage.stage = [-1, maki, -1];
    game.add_to_hand(fodder);

    game.activate_ability(maki);

    // The 起動 cost is 「手札を1枚控え室に置く」, so the discard prompt comes
    // first; the colour choice is the effect.
    if game.pending_choice_type().as_deref() == Some("SelectCard") {
        game.select_indices(&[0]);
    }

    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectHeartColor"),
        "Q286 fixture: 真姫's 起動 must raise a heart-colour choice"
    );

    let Choice::SelectHeartColor { options, .. } = game.get_pending_choice() else {
        panic!("Q286: expected SelectHeartColor, got {:?}", game.get_pending_choice());
    };

    assert_eq!(
        options.len(),
        6,
        "Q286: exactly the six choosable colours, got {options:?}"
    );
    assert!(
        !options.iter().any(|o| o.contains("orange") || o.contains("08")),
        "Q286: orange must never be an option, got {options:?}"
    );
    assert!(
        !options.iter().any(|o| o == "all"),
        "Q286: the wildcard `all` icon is not a choosable colour either, got {options:?}"
    );
    for expected in ["heart01", "heart02", "heart03", "heart04", "heart05", "heart06"] {
        assert!(
            options.iter().any(|o| o == expected),
            "Q286: {expected} must remain choosable, got {options:?}"
        );
    }
}

/// Q286 edge: the same filter applies to the OTHER prompt path — a card that
/// names its colours in text.  No print lists 橙 today, but the filter is
/// unconditional, so a future print cannot slip it through.
#[test]
fn q286_choosable_heart_color_predicate_matches_rule_2_1_1_4() {
    use rabuka_engine::ability::util::is_choosable_heart_color;

    for c in ["heart01", "heart02", "heart03", "heart04", "heart05", "heart06"] {
        assert!(is_choosable_heart_color(c), "{c} must be choosable");
    }
    for c in ["orange", "heart08", "all", "b_all", "heart00", "heart0"] {
        assert!(
            !is_choosable_heart_color(c),
            "{c} must NOT be choosable (rule 2.1.1.4)"
        );
    }
}
