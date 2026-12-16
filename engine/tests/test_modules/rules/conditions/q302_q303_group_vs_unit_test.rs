//! Q302 / Q303 — 『Aqours』 is a **group**, not a unit, and a unit is not a
//! free pass into its parent group.
//!
//! 桜内梨子 `PL!S-bp6-002-R＋` ab#1:
//! 「【ライブ開始時】自分のライブカード置き場にあるカードが『Aqours』のみで、
//!   かつそれらの必要ハートに含まれる[heart02]と[heart04]と[heart05]の合計が
//!   12以上の場合、ライブ終了まで、[ALLハート][ALLハート]を得る。」
//!
//! The clause is a **compound**: (a) every live card in the zone is 『Aqours』,
//! and (b) their heart02+heart04+heart05 total is ≥ 12. The two rulings probe
//! clause (a) from both sides, and each fixture keeps clause (b) satisfied so
//! that a failure cannot be blamed on the arithmetic:
//!
//! * **Q302** a live card that belongs to a **sub-unit** of Aqours
//!   (『Guilty Kiss』, 『CYaRon！』, 『AZALEA』) IS 『Aqours』 → 得られます.
//!   The group is the franchise group; the unit is a refinement of it, not a
//!   competing identity.
//! * **Q303** 『Saint Snow』 is **not** 『Aqours』 → 得られません.
//!   Saint Snow cards print `series: ラブライブ！サンシャイン!!` (they appear in
//!   Sunshine booster packs), so a matcher that resolves group membership from
//!   the series line alone calls them Aqours and grants the hearts. The ruling
//!   says they are a different group, so the printed `unit` has to win.
//!
//! The engine previously resolved this through
//! `card_series_matches_group(series, "Aqours") == series.contains("サンシャイン")`,
//! which is exactly the bug Q303 names: every Saint Snow card carries that
//! series line.
//!
//! Each helper below evaluates 梨子's own printed condition against a live zone
//! built from real card ids, so the assertion is on the clause the card prints
//! rather than on a paraphrase of it.

use crate::helpers::*;
use rabuka_engine::ability::condition::ConditionContext;

/// 桜内梨子 `PL!S-bp6-002-R＋` — the card whose ライブ開始時 ability is under test.
const RIKKO: &str = "PL!S-bp6-002-R＋";

/// 『Guilty Kiss』, heart02+04+05 = 2+2+4 = 8. Aqours by group.
const KOWAREYASUKI: &str = "PL!S-bp6-024-L";
/// 『Guilty Kiss』, 0+1+3 = 4. Aqours by group.
const GUILTY_NIGHT: &str = "PL!S-bp7-025-L";
/// 『CYaRon！』, 4+0+0 = 4. Aqours by group.
const GENKI_ZENKAI: &str = "PL!S-pb1-019-L";
/// 『Saint Snow』, 0+0+2 = 2. NOT Aqours (Q303).
const SELF_CONTROL: &str = "PL!S-bp5-022-L";
/// 『Aqours/Saint Snow』, 3+3+3 = 9. Mixed, so NOT 「Aqoursのみ」 (Q303).
const AWAKEN_THE_POWER: &str = "PL!S-bp5-023-L";

/// 梨子's ab#1 ライブ開始時 condition, straight off the card data.
fn rikko_live_start_condition(
    game: &TestGame,
) -> std::sync::Arc<rabuka_engine::card::Condition> {
    let card = game
        .db
        .get_card(game.id(RIKKO))
        .expect("梨子 must be in the database");
    let ability_ref = card
        .abilities
        .get(1)
        .expect("梨子 must print ab#0 and ab#1");
    let owned;
    let ability = rabuka_engine::resolve_ability!(ability_ref, owned);
    ability
        .effect
        .as_ref()
        .and_then(|e| e.condition.clone())
        .expect("梨子 ab#1 must print a condition")
}

/// Evaluate 梨子's ライブ開始時 condition with the given live cards in P1's
/// live-card zone.
fn condition_holds_with(live_cards: &[&str]) -> bool {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let rikko = game.new_id(RIKKO);
    game.state.player1.stage.stage = [-1, rikko, -1];
    game.state.player1.live_card_zone.cards.clear();
    for card_no in live_cards {
        let id = game.new_id(card_no);
        game.state.player1.live_card_zone.cards.push(id);
    }

    let condition = rikko_live_start_condition(&game);
    ConditionContext::new_with_self(&game.state, Some(&game.state.player1)).evaluate_condition(&condition)
}

/// The heart02+heart04+heart05 total the fixtures produce, read off card data.
///
/// Every positive case below asserts this is ≥ 12, so a `false` can only come
/// from the group clause and a `true` cannot come from an empty zone.
fn heart_total(live_cards: &[&str]) -> u32 {
    let db = load_real_database();
    let game = TestGame::new(db);
    live_cards
        .iter()
        .map(|c| {
            let card = game
                .db
                .get_card(game.id(c))
                .unwrap_or_else(|| panic!("{c} not in cards.json"));
            let need = card.need_heart.as_ref();
            ["heart02", "heart04", "heart05"]
                .iter()
                .map(|k| {
                    need.map(|n| {
                        n.hearts
                            .iter()
                            .filter(|(color, _)| color.as_str() == *k)
                            .map(|(_, v)| *v as u32)
                            .sum::<u32>()
                    })
                    .unwrap_or(0)
                })
                .sum::<u32>()
        })
        .sum()
}

// ─────────────────────────────────────────────────────────────
// Q302 — a sub-unit live card IS 『Aqours』
// ─────────────────────────────────────────────────────────────

/// Q302: 「自分のライブカード置き場に「Guilty Kiss」などのユニットを持つ
/// 『Aqours』のライブカードが含まれているとき…[ALLハート][ALLハート]は得られ
/// ますか？」 → はい.
#[test]
fn q302_sub_unit_live_cards_are_still_aqours() {
    let zone = [KOWAREYASUKI, GUILTY_NIGHT];
    assert!(
        heart_total(&zone) >= 12,
        "Q302 premise: the two 『Guilty Kiss』 lives must reach the heart total \
         of 12, or a false here would be about the arithmetic"
    );
    assert!(
        condition_holds_with(&zone),
        "Q302: 『Guilty Kiss』 is a UNIT of 『Aqours』, not a different group. The \
         clause says 『Aqours』のみ, so both cards qualify and 梨子 gains \
         [ALLハート][ALLハート]."
    );
}

/// Q302 edge — a different sub-unit must behave identically.  『CYaRon！』 is
/// no more 『Aqours』 than 『Guilty Kiss』 is, by the same reasoning, so the two
/// must not diverge.
#[test]
fn q302_a_second_sub_unit_behaves_identically() {
    let zone = [KOWAREYASUKI, GENKI_ZENKAI];
    assert!(
        heart_total(&zone) >= 12,
        "Q302 edge premise: 『Guilty Kiss』 8 + 『CYaRon！』 4 = 12"
    );
    assert!(
        condition_holds_with(&zone),
        "Q302 edge: 『CYaRon！』 is also a unit of 『Aqours』, so the mixed-unit \
         zone still satisfies 『Aqours』のみ."
    );
}

// ─────────────────────────────────────────────────────────────
// Q303 — 『Saint Snow』 is NOT 『Aqours』
// ─────────────────────────────────────────────────────────────

/// Q303: 「自分のライブカード置き場に「Awaken the power」が含まれているとき…
/// [ALLハート][ALLハート]は得られますか？」 → いいえ.
///
/// Awaken the power prints `unit: Aqours/Saint Snow`, so it is a mixed card —
/// 「Aqoursのみ」 is false for it.
#[test]
fn q303_mixed_aqours_saint_snow_live_card_breaks_the_clause() {
    let zone = [AWAKEN_THE_POWER, KOWAREYASUKI];
    assert!(
        heart_total(&zone) >= 12,
        "Q303 premise: Awaken the power 9 + コワレヤスキ 8 = 17, comfortably over \
         12 — so the expected false is decided by the GROUP clause, not by the \
         heart total"
    );
    assert!(
        !condition_holds_with(&zone),
        "Q303: 『Saint Snow』 is not 『Aqours』, so a zone containing Awaken the \
         power is not 『Aqours』のみ. A matcher that reads the series line alone \
         (Saint Snow cards print ラブライブ！サンシャイン!!) would grant the two \
         [ALLハート] here."
    );
}

/// Q303 edge — a PURE Saint Snow card, with the heart total still satisfied.
/// SELF CONTROL!! alone is only 2 hearts, so two Aqours lives carry the total
/// and SELF CONTROL!! carries the disqualification.
#[test]
fn q303_pure_saint_snow_live_card_breaks_the_clause() {
    let zone = [SELF_CONTROL, KOWAREYASUKI, GUILTY_NIGHT];
    assert!(
        heart_total(&zone) >= 12,
        "Q303 edge premise: 2 + 8 + 4 = 14 — the total is met without SELF \
         CONTROL!! needing to contribute"
    );
    assert!(
        !condition_holds_with(&zone),
        "Q303 edge: SELF CONTROL!! prints unit 『Saint Snow』, which the ruling \
         says is not 『Aqours』. One such card makes the zone fail 『Aqours』のみ \
         however many Aqours lives sit beside it."
    );
}

// ─────────────────────────────────────────────────────────────
// Controls — the clause is not vacuously true or false
// ─────────────────────────────────────────────────────────────

/// Control: an Aqours-only zone that MISSES the heart total must fail, so the
/// passing cases above are not passing on the group clause alone.
#[test]
fn q302_control_aqours_only_but_under_the_heart_total_fails() {
    let zone = [GENKI_ZENKAI];
    assert!(
        heart_total(&zone) < 12,
        "control premise: 『CYaRon！』 元気全開DAY！DAY！DAY！ is only 4"
    );
    assert!(
        !condition_holds_with(&zone),
        "control: 『Aqours』のみ is satisfied but the heart total is 4 < 12, so \
         the compound must fail — this is what proves the two cases above are \
         testing the group clause rather than a clause that always passes."
    );
}

/// Control: an empty live-card zone must fail.  A 「〜のみ」 clause over an
/// empty set is a classic vacuous truth, and it would make the whole ability
/// fire on a live that was never set.
#[test]
fn q303_control_empty_live_zone_fails() {
    assert!(
        !condition_holds_with(&[]),
        "control: no live cards means no 『Aqours』 live cards — 『Aqours』のみ is \
         false over an empty zone, and the heart total is 0 anyway."
    );
}

/// Fixture guard: the card data must actually carry the units and series lines
/// these rulings turn on.
#[test]
fn q302_q303_fixtures_carry_the_units_the_rulings_name() {
    let db = load_real_database();
    let game = TestGame::new(db);
    let card = |c: &str| {
        game.db
            .get_card(game.id(c))
            .unwrap_or_else(|| panic!("{c} not in cards.json"))
    };

    assert_eq!(
        card(KOWAREYASUKI).unit.as_deref(),
        Some("Guilty Kiss"),
        "Q302 fixture: コワレヤスキ must be 『Guilty Kiss』"
    );
    assert_eq!(
        card(GENKI_ZENKAI).unit.as_deref(),
        Some("CYaRon！"),
        "Q302 edge fixture: 元気全開 must be 『CYaRon！』"
    );
    assert_eq!(
        card(SELF_CONTROL).unit.as_deref(),
        Some("Saint Snow"),
        "Q303 fixture: SELF CONTROL!! must be 『Saint Snow』"
    );
    assert_eq!(
        card(AWAKEN_THE_POWER).unit.as_deref(),
        Some("Aqours/Saint Snow"),
        "Q303 fixture: Awaken the power must print the MIXED unit"
    );

    // Q303 is about 「のみ」, i.e. EXCLUSIVITY, not about membership. A Saint
    // Snow card does belong to 『Aqours』 (its series line says so, and the
    // ruling does not dispute that) — what it also does is belong to a group
    // of its own, which is what makes 「Aqoursのみ」 false.
    assert!(
        rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            game.id(SELF_CONTROL),
            Some("Aqours")
        ),
        "Q303: SELF CONTROL!! is a MEMBER of 『Aqours』 — the ruling turns on \
         「のみ」, not on membership"
    );
    assert!(
        rabuka_engine::ability::util::card_has_group_outside(
            &game.db,
            game.id(SELF_CONTROL),
            &["Aqours".to_string()]
        ),
        "Q303: …but it also belongs to 『Saint Snow』, so it is not 『Aqours』のみ"
    );
    // Q302's fixture, by contrast, belongs to no group outside Aqours: its
    // 『Guilty Kiss』 unit is a refinement, not a second group.
    assert!(
        !rabuka_engine::ability::util::card_has_group_outside(
            &game.db,
            game.id(KOWAREYASUKI),
            &["Aqours".to_string()]
        ),
        "Q302: 『Guilty Kiss』 must NOT count as a group outside 『Aqours』"
    );
    assert!(
        !rabuka_engine::ability::util::card_has_group_outside(
            &game.db,
            game.id(GENKI_ZENKAI),
            &["Aqours".to_string()]
        ),
        "Q302 edge: 『CYaRon！』 likewise"
    );

    // The trap the ruling is about: every one of these prints a Sunshine series
    // line, so a series-only matcher cannot tell コワレヤスキ from SELF CONTROL!!.
    for c in [KOWAREYASUKI, GENKI_ZENKAI, SELF_CONTROL, AWAKEN_THE_POWER] {
        assert!(
            card(c).series.contains("サンシャイン"),
            "Q303 fixture: {c} must print the Sunshine series line — that is \
             exactly why the series fallback gets Saint Snow wrong"
        );
    }
}
