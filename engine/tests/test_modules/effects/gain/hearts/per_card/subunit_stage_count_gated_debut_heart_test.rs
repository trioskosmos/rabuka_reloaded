use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;

const FILLER: &str = "PL!-sd1-010-SD";
/// 鐘 嵐珠 — {{toujyou.png|登場}}自分のステージに『R3BIRTH』のメンバーが**3人いる場合**、
/// ライブ終了時まで、heart01を得る。
const ME: &str = "PL!N-bp7-024-N";

/// Fixtures use the CLEAN card numbers.
///
/// The corpus also contains 13 keys with text fragments spliced into the card_no —
/// `PL!N-bp1-023-PRproteinbar`, `PL!N-sd1-012-PRproteinbar`, `LL-PR-007-PRLoveLive!Days` and
/// ten more. Each of the 13 is a **byte-exact duplicate** of a legitimate entry, identical in
/// ability, cost, base_heart, blade_heart, need_heart, special_heart and series. For example
/// `PL!N-bp1-023-PRproteinbar` ≡ `PL!N-bp1-023-N`. They are phantom duplicates, and this file
/// previously reached for one of them.
///
/// These fixtures use the clean keys, so they name real pool entries and stay resolvable if the
/// 13 duplicates are ever deleted.
const R3BIRTH_A: &str = "PL!N-bp1-023-N";
const R3BIRTH_B: &str = "PL!N-bp1-024-PR";
const R3BIRTH_C: &str = "PL!N-PR-012-PR";

/// The group the parser carries for the printed 「『R3BIRTH』」.
const PRINTED_GROUP: &str = "R3BIRTH";

/// **Premise audit — RESOLVED (this used to read "not established"; it was wrong).**
/// The earlier audit looked for 『R3BIRTH』 in the `series` field, found nothing, and left the
/// premise open. The discriminator is the **`unit` field**, not `series`: every fixture below
/// carries `unit: "R3BIRTH"`, and `card_matches_group_str`'s FIRST arm is `card.unit == gn`
/// (`ability/util.rs`, `card_matches_group_str_card`). So the group resolves, the count is a
/// real count, and the suite's "vacuous satisfaction" worry — every sub-group-gated condition
/// firing unconditionally — does not occur: the matcher requires a positive per-card match on
/// unit/group/name/series/`set_card_identity`. The mu's filler (PL!-sd1-010-SD, unit
/// "Printemps") is the non-matching control the negative test relies on.
///
/// What this test pins so the resolution cannot silently rot: the fixtures' `unit` fields, and
/// the matcher's verdict on both a matching and a non-matching card.
#[test]
fn n_bp7_024_n_fixture_group_membership_is_documented() {
    let db = load_real_database();
    let game = TestGame::new(db);

    for card_no in [ME, R3BIRTH_A, R3BIRTH_B, R3BIRTH_C] {
        let id = game.id(card_no);
        let c = game
            .db
            .get_card(id)
            .unwrap_or_else(|| panic!("{card_no} must resolve in the baked database"));
        println!(
            "{card_no:<30} {:<10} series={:?} blade={:?}",
            c.name, c.series, c.blade_heart
        );
        assert!(
            !format!("{:?}", c.series).contains(PRINTED_GROUP),
            "If this now reports series containing {PRINTED_GROUP}, the corpus gained a real \
             R3BIRTH series in addition to the unit tags — worth knowing about, but the premise \
             of the tests below was never series-based."
        );
        assert_eq!(
            c.unit.as_deref(),
            Some(PRINTED_GROUP),
            "『R3BIRTH』 is modelled by the `unit` field, and it is what the group matcher reads \
             first. If this fixture loses its R3BIRTH unit, the 3人 premise of the tests below \
             is broken and they must be re-derived."
        );
        assert!(
            rabuka_engine::ability::util::card_matches_group_str(
                &game.db,
                id,
                Some(PRINTED_GROUP)
            ),
            "the matcher must agree: card {card_no} carries unit R3BIRTH, so it matches the \
             printed 『R3BIRTH』 group filter"
        );
    }

    // The negative control: a card whose unit is NOT R3BIRTH must not match.
    let filler_id = game.id(FILLER);
    assert!(
        !rabuka_engine::ability::util::card_matches_group_str(
            &game.db,
            filler_id,
            Some(PRINTED_GROUP)
        ),
        "the filler ({FILLER}) is not an R3BIRTH member; if it matched, every sub-group-gated \
         count would be vacuous — the severe case the premise audit feared"
    );

    // The corpus's 13 contaminated keys are NOT used here — they are byte-exact duplicates
    // of clean entries (see the fixture note at the top), so reaching for one would pin a
    // phantom. Recorded rather than asserted: if `PL!N-bp1-023-PRproteinbar` ever stops being
    // an exact duplicate, that is a corpus change worth knowing about.
    assert!(
        format!("{:?}", game.db.get_card(game.id(ME)).unwrap().series)
            .contains("虹ヶ咲"),
        "鐘嵐珠's series stays 虹ヶ咲; the R3BIRTH premise rides on `unit`, not series."
    );
}

/// The positive case, with the printed amount pinned exactly.
///
/// The parse is `gain_resource { count: 1, heart_colors: [heart01], duration: live_end }` — one
/// heart, not "some". The original assertion was `> 0`, which accepted 2 or 3; a
/// double-counting or per-unit defect on a single heart01 was invisible. The sibling
/// two-member case already asserted `== 0`, so the pair now brackets the value exactly.
#[test]
fn n_bp7_024_n_debut_gains_one_heart01_with_three_r3birth_members() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id(ME);
    let r1 = game.id(R3BIRTH_A);
    let r2 = game.id(R3BIRTH_B);
    let r3 = game.id(R3BIRTH_C);
    game.state.player1.stage.stage = [me, r1, r2];
    game.state.player2.stage.stage[0] = r3;

    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");

    const H01: rabuka_engine::card::HeartColor = rabuka_engine::card::HeartColor::Heart01;
    assert_eq!(
        game.state.mods.get_heart_modifier(me, H01),
        1,
        "ライブ終了時まで、heart01を得る — the parse carries count: 1, so the grant is EXACTLY one \
         heart01, not a positive amount. A value of 2+ means the amount is not read from the \
         printed text. All three staged cards carry unit R3BIRTH, so the count: 3 gate is met \
         for the right reason (see n_bp7_024_n_fixture_group_membership_is_documented)."
    );
}

#[test]
fn n_bp7_024_n_debut_gains_no_heart01_with_two_r3birth_members() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id(ME);
    let r1 = game.id(R3BIRTH_A);
    let other = game.new_id(FILLER);
    game.state.player1.stage.stage = [me, r1, other];

    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");

    const H01: rabuka_engine::card::HeartColor = rabuka_engine::card::HeartColor::Heart01;
    assert_eq!(
        game.state.mods.get_heart_modifier(me, H01),
        0,
        "only 2 qualifying members -> no heart01"
    );
}

/// The printed condition is 「**自分の**ステージに『R3BIRTH』のメンバーが3人いる場合」, and both
/// tests above left the opponent's stage holding at most one R3BIRTH member, so an
/// implementation that counted **both** players' stages satisfied every staged board: the
/// positive had 3 on p1 (a both-stage count of 4 also passes a `>= 3` gate), and the negative
/// had 2 on p1 and 0 on p2 (a both-stage count of 2 also fails). The own-stage clause was
/// therefore never bound.
///
/// This is the discriminator: 2 R3BIRTH on p1 (the debut member herself + one) and 1 R3BIRTH on
/// p2. A both-stage implementation sees 3 and grants; the printed own-stage reading sees 2 and
/// does not. The parse carries `target: "self"`, `location: "stage"` on the group_condition,
/// which is what makes the count own-stage-scoped.
#[test]
fn n_bp7_024_n_debut_ignores_opponent_stage_r3birth_members() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let me = game.id(ME);
    let r1 = game.id(R3BIRTH_A);
    let other = game.new_id(FILLER);
    let r_opp = game.id(R3BIRTH_C);
    // p1: the debut member + one R3BIRTH = 2. p2: one R3BIRTH = 1. Both stages total 3.
    game.state.player1.stage.stage = [me, r1, other];
    game.state.player2.stage.stage[0] = r_opp;

    fire_trigger(&mut game, me, AbilityTrigger::Debut, "登場");

    const H01: rabuka_engine::card::HeartColor = rabuka_engine::card::HeartColor::Heart01;
    assert_eq!(
        game.state.mods.get_heart_modifier(me, H01),
        0,
        "『自分のステージに』 scopes the count to the condition's target player. The board has \
         3 R3BIRTH members in total (2 on p1, 1 on p2), so a both-stage count would satisfy the \
         3人 gate and grant heart01. The print says 自分のステージ, so the opponent's member must \
         not count: own-stage total is 2 -> no heart01."
    );
}

// A note on the "exact 3" reading, recorded so it is not re-raised as a gap.
//
// The earlier handover listed "4 on p1 → expect 0 (the print says 3人, exact)" as part of this
// item. That premise does not hold: the comprehensive rules establish the threshold reading
// for stated counts — 2.11.3 requires 「その必要ハートのうち…その色のハートが**その数以上**
// 存在する」 and the icon total to be 「必要数の合計**以上**ある」 — i.e. a printed count is a
// floor, not an equality. The engine's `group_condition` therefore defaults its operator to
// `>=` (`condition/group.rs`: `condition.get_operator().or(Some(">="))`, and
// `compare_counts` treats a missing operator as `>=`), which is the corpus-wide policy for
// every count condition. An exact-3 implementation would be the defect here, so no test pins
// 4-members-fires (it does, and should).



