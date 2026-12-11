//! Q297 / Q298 / Q299 — 「コスト4以上の『スリーズブーケ』以外のメンバー」,
//! i.e. how a **unit exclusion** interacts with a cost bound.
//!
//! 百生吟子 `PL!HS-bp5-004-*` ab#0:
//! 「【常時】自分のステージにいるコスト4以上の『スリーズブーケ』以外の
//!   メンバー1人につき、[ブレード][ブレード]を得る。」
//!
//! The clause has two independent filters and the three rulings probe the
//! exclusion from three different sides:
//!
//! * **Q297** a **cost-2 『スリーズブーケ』** member → 増えません.
//!   She fails BOTH filters, so this ruling cannot tell them apart on its own —
//!   which is exactly why it needs a second half: the same card at cost ≥4
//!   must also give nothing. Only the pair proves the exclusion is doing work.
//! * **Q298** a cost-4+ member of a **different** unit (『DOLLCHESTRA』) → 増えます.
//!   「以外」 excludes ONE named group, it does not require the counted member
//!   to belong to another group.
//! * **Q299** a cost-4+ member with **no unit at all**
//!   (`LL-bp1-001-R＋` 上原歩夢&澁谷かのん&日野下花帆, a trio print) → 増えます.
//!   This is the boundary that separates "not スリーズブーケ" from "is some
//!   other unit": an implementation written as `unit != None && unit !=
//!   "スリーズブーケ"` passes Q298 and fails Q299.
//!
//! Read together the three say the filter is a single negative membership
//! test — `unit != スリーズブーケ`, with "no unit" simply not being that group.
//!
//! The card is 常時, so the blades arrive through `recalculate_constants` into
//! the blade modifier rather than through a trigger; every helper below reads
//! `mods.get_blade_modifier(吟子)`.

use crate::helpers::*;

/// 百生吟子 `PL!HS-bp5-004-R` — cost 15, 『スリーズブーケ』. She is herself a
/// スリーズブーケ member, so she never counts herself.
const ME: &str = "PL!HS-bp5-004-R";

/// 百生吟子 `PL!HS-bp1-007-R` — cost **2**, 『スリーズブーケ』. Q297's card.
const SB_UNDER_BOUND: &str = "PL!HS-bp1-007-R";

/// 乙宗梢 `PL!HS-PR-003-PR` — cost **4**, 『スリーズブーケ』. The exclusion
/// alone decides this one, since the cost bound is met.
const SB_AT_BOUND: &str = "PL!HS-PR-003-PR";

/// 村野さやか `PL!HS-bp5-002-R＋` — cost 15, 『DOLLCHESTRA』. Q298's card.
const OTHER_UNIT: &str = "PL!HS-bp5-002-R＋";

/// 上原歩夢&澁谷かのん&日野下花帆 `LL-bp1-001-R＋` — cost 20, **no unit**.
/// Q299's card.
const NO_UNIT: &str = "LL-bp1-001-R＋";

/// Stage 吟子 beside the given members and report the blades she gained.
///
/// 吟子 goes into the slot AFTER the members so a member can occupy slot 0
/// without overwriting her — a stage with no 吟子 on it has no ability to fire,
/// which reads exactly like "the ability grants nothing".
fn blades_with(stage_members: &[&str]) -> i16 {
    assert!(
        stage_members.len() <= 2,
        "the stage has 3 slots and one is 吟子's, so at most 2 members fit beside her"
    );
    let db = load_real_database();
    let mut game = TestGame::new(db);
    for (i, card_no) in stage_members.iter().enumerate() {
        game.state.player1.stage.stage[i] = game.id(card_no);
    }
    let me = game.id(ME);
    game.state.player1.stage.stage[stage_members.len()] = me;
    game.state.recalculate_constants();
    game.state.mods.get_blade_modifier(me)
}

// ─────────────────────────────────────────────────────────────
// Q297 — a cost-2 『スリーズブーケ』 member does not count
// ─────────────────────────────────────────────────────────────

/// Q297: 「コスト2の『スリーズブーケ』のメンバーがステージに登場している時、
/// このメンバーのブレードは増えますか？」 → いいえ.
#[test]
fn q297_cost_2_sweets_bouquet_member_gives_nothing() {
    assert_eq!(
        blades_with(&[SB_UNDER_BOUND]),
        0,
        "Q297: a cost-2 『スリーズブーケ』 member fails both filters — under the \
         bound AND the excluded group. She must give 吟子 nothing."
    );
}

/// Q297 edge — the half that isolates the *exclusion*: the same group at cost
/// 4 meets the bound and is still excluded, so the zero here cannot be blamed
/// on the cost filter.
#[test]
fn q297_cost_4_sweets_bouquet_member_also_gives_nothing() {
    assert_eq!(
        blades_with(&[SB_AT_BOUND]),
        0,
        "Q297 edge: 乙宗梢 costs exactly 4, so 「コスト4以上」 is satisfied — the \
         zero is decided purely by 『スリーズブーケ』以外. An implementation that \
         only checked the cost bound would grant 2."
    );
}

// ─────────────────────────────────────────────────────────────
// Q298 — a different unit DOES count
// ─────────────────────────────────────────────────────────────

/// Q298: 「コスト4以上の『スリーズブーケ』ではないユニットを持つメンバー
/// （例：『DOLLCHESTRA』である村野さやか）…ブレードは増えますか？」 → はい.
#[test]
fn q298_member_of_another_unit_counts() {
    assert_eq!(
        blades_with(&[OTHER_UNIT]),
        2,
        "Q298: 『DOLLCHESTRA』 is not 『スリーズブーケ』, so 村野さやか counts. \
         「以外」 names one excluded group; it does not demand membership of a \
         second one."
    );
}

// ─────────────────────────────────────────────────────────────
// Q299 — a member with NO unit DOES count
// ─────────────────────────────────────────────────────────────

/// Q299: 「…ユニットを持たないメンバー（例：上原歩夢&澁谷かのん&日野下花帆）
/// がステージに登場している時、このメンバーのブレードは増えますか？」 → はい.
#[test]
fn q299_member_with_no_unit_counts() {
    assert_eq!(
        blades_with(&[NO_UNIT]),
        2,
        "Q299: a member with no unit is simply not 『スリーズブーケ』, so she \
         counts. Writing the filter as `unit is Some(x) and x != スリーズブーケ` \
         passes Q298 and fails here."
    );
}

/// Q299 edge — 「1人につき」 counts MEMBERS, and a unit-less member is a member
/// like any other.  Two qualifying unit-less members beside 吟子 are two units
/// at +2, i.e. +4 — not one, and not zero.
#[test]
fn q299_two_unit_less_members_count_separately() {
    assert_eq!(
        blades_with(&[NO_UNIT, NO_UNIT]),
        4,
        "Q299 edge: 「1人につき」 is per MEMBER. Two unit-less members are two \
         units at +2 each; nothing about having no unit makes them share a slot."
    );
}

// ─────────────────────────────────────────────────────────────
// Fixture guards
// ─────────────────────────────────────────────────────────────

/// The fixtures are only meaningful at the costs and units they stand for.
///
/// Without this, a card-data edit could make the "excluded" and the
/// "qualifying" fixtures identical and every assertion above would still pass
/// while asserting nothing.
#[test]
fn q297_q299_fixtures_straddle_the_bound_and_the_unit() {
    let db = load_real_database();
    let game = TestGame::new(db);
    let card = |c: &str| {
        game.db
            .get_card(game.id(c))
            .unwrap_or_else(|| panic!("{c} not in cards.json"))
    };

    // Q297's card is under the bound AND in the excluded group.
    assert_eq!(card(SB_UNDER_BOUND).cost, Some(2), "Q297 fixture: cost 2");
    assert_eq!(
        card(SB_UNDER_BOUND).unit.as_deref(),
        Some("スリーズブーケ"),
        "Q297 fixture: 百生吟子 must be 『スリーズブーケ』"
    );

    // The pair that isolates the exclusion: same group, bound met.
    assert_eq!(card(SB_AT_BOUND).cost, Some(4), "cost exactly 4");
    assert_eq!(
        card(SB_AT_BOUND).unit.as_deref(),
        Some("スリーズブーケ"),
        "乙宗梢 must be the excluded group"
    );

    // Q298's card: a DIFFERENT unit, over the bound.
    assert!(
        card(OTHER_UNIT).cost.unwrap_or(0) >= 4,
        "Q298 fixture: 村野さやか must clear 「コスト4以上」"
    );
    assert_eq!(
        card(OTHER_UNIT).unit.as_deref(),
        Some("DOLLCHESTRA"),
        "Q298 fixture: and must not be 『スリーズブーケ』"
    );

    // Q299's card: NO unit at all, over the bound.
    assert!(
        card(NO_UNIT).cost.unwrap_or(0) >= 4,
        "Q299 fixture: the trio print must clear 「コスト4以上」"
    );
    assert_eq!(
        card(NO_UNIT).unit, None,
        "Q299 fixture: the trio print must carry NO unit, or this case is just \
         Q298 again"
    );

    // 吟子 herself clears the bound, so her self-exclusion is about the group.
    assert!(
        card(ME).cost.unwrap_or(0) >= 4,
        "吟子 must be over the bound or the self-exclusion case is about cost"
    );
}

/// Printed-vs-effective cost (idx 212, Anniversary2026 QA): the
/// 「コスト4以上」 bound reads the member's PRINTED cost — a cost-15
/// member whose live cost another ability lowered to 2 still counts.
/// (No printed cost-3 member exists in the corpus, so the (2,4]
/// printed interval is the tightest reachable pin; this test also
/// proves the bound is not read off the effective value.)
#[test]
fn q298_printed_cost_governs_even_when_live_cost_lowered_below_bound() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id(ME);
    let other = game.id(OTHER_UNIT); // Sayaka, printed cost 15, DOLLCHESTRA
    assert_eq!(
        game.db.get_card(other).and_then(|c| c.cost),
        Some(15),
        "fixture: other-unit member prints cost 15"
    );

    game.state.player1.stage.stage = [other, me, -1];
    game.state.mods.add_cost_modifier(other, -13);
    game.state.recalculate_constants();
    assert_eq!(
        game.state.mods.effective_cost(other, 15),
        2,
        "precondition: live cost lowered to 2 (below the bound)"
    );

    assert_eq!(
        game.state.mods.get_blade_modifier(me),
        2,
        "printed 15 >= 4 counts even though effective cost is 2 — the bound reads printed cost"
    );
}
