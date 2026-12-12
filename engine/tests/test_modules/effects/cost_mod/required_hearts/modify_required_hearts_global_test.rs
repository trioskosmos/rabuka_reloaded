/// Tests for modify_required_hearts_global effect:
/// 必要ハートが多くなる — increase required hearts on all live cards.
///
/// Real card: PL!SP-bp2-010-P (ウィーン・マルガレーテ):
///   常時: 相手のライブカード置き場にあるすべてのライブカードは、
///         成功させるための必要ハートがheart00多くなる。
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::turn::TurnEngine;
use rabuka_engine::zones::MemberArea;

/// The 登場 print reads 「**相手のライブ開始時**、…ライブカード1枚は…必要ハートが
/// heart0多くなる」. The timing phrase is the effect's trigger, not a condition
/// evaluated at debut: nothing may change when the card is played, and the
/// penalty lands on the opponent's next live start against a live card that
/// exists **then** (including one set after the debut).
fn fire_opponent_live_start(game: &mut TestGame) {
    TurnEngine::trigger_live_start_abilities(&mut game.state, "p2");
    let pid = game.state.player2.id.clone();
    game.state.process_pending_auto_abilities(&pid);
    game.drain_choices_strict(&[], &[]);
}

/// Wien on stage, opponent has 1 live card → heart00 requirement increases by 1.
#[test]
fn wien_constant_increases_opponent_live_cards_hearts() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let wien = game.id("PL!SP-bp2-010-P");
    game.assert_card_identity(wien, "PL!SP-bp2-010-P");
    let opponent_live = game.id("PL!-sd1-019-SD");

    game.state.player1.stage.stage = [-1, wien, -1];
    game.state.player2.live_card_zone.cards.push(opponent_live);

    game.state.recalculate_constants();

    let heart00_mod = game
        .state
        .mods
        .get_need_heart_modifier(opponent_live, HeartColor::Heart00);
    // 必要ハートがheart00多くなる — EXACTLY +1 per Wien. `>= 1` also passes a
    // double grant, which is the shape a re-run of the constant would take.
    assert_eq!(
        heart00_mod, 1,
        "Wien constant: opponent live card gets exactly +1 heart00, got {heart00_mod}"
    );
}

/// When Wien leaves stage, the modifier should be removed.
#[test]
fn wien_constant_removed_when_leaves_stage() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let wien = game.id("PL!SP-bp2-010-P");
    let opponent_live = game.id("PL!-sd1-019-SD");

    game.state.player1.stage.stage = [-1, wien, -1];
    game.state.player2.live_card_zone.cards.push(opponent_live);
    game.state.recalculate_constants();

    let mod_before = game
        .state
        .mods
        .get_need_heart_modifier(opponent_live, HeartColor::Heart00);
    assert!(
        mod_before >= 1,
        "Modifier should be active while Wien is on stage"
    );

    game.state.player1.stage.stage = [-1, -1, -1];
    game.state.recalculate_constants();

    let mod_after = game
        .state
        .mods
        .get_need_heart_modifier(opponent_live, HeartColor::Heart00);
    assert_eq!(
        mod_after, 0,
        "Modifier removed after Wien leaves, got {}",
        mod_after
    );
}

/// Multiple opponent live cards all get the +1 heart00 modifier.
#[test]
fn wien_constant_applies_to_all_opponent_live_cards() {
    let db = load_real_database();
    let mut game = TestGame::new(db.clone());

    let wien = game.id("PL!SP-bp2-010-P");
    let live1 = game.id("PL!-sd1-019-SD");
    let live2 = game.id("PL!-sd1-020-SD");
    let live3 = game.id("PL!-sd1-021-SD");
    game.assert_card_identity(wien, "PL!SP-bp2-010-P");
    // Three DIFFERENT live prints, so "all of them get it" cannot pass by
    // matching the same card twice.
    game.assert_distinct_card_names(live1, live2, "the three opponent lives");
    game.assert_distinct_card_names(live1, live3, "the three opponent lives");
    game.assert_distinct_card_names(live2, live3, "the three opponent lives");

    game.state.player1.stage.stage = [-1, wien, -1];
    game.state.player2.live_card_zone.cards = vec![live1, live2, live3].into();

    game.state.recalculate_constants();

    for (i, &card) in [live1, live2, live3].iter().enumerate() {
        let mod_val = game
            .state
            .mods
            .get_need_heart_modifier(card, HeartColor::Heart00);
        // EXACTLY +1 each: すべてのライブカード — every one, and once each.
        assert_eq!(
            mod_val, 1,
            "Opponent live card {i} should have exactly +1 heart00, got {mod_val}"
        );
    }
}

#[test]
fn two_wien_instances_stack_required_hearts_on_all_opponent_live_cards() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let wien_left = game.id("PL!SP-bp2-010-P");
    let wien_center = game.new_id("PL!SP-bp2-010-P");
    let live_a = game.id("PL!-sd1-019-SD");
    let live_b = game.id("PL!-sd1-020-SD");
    game.state.player1.stage.stage = [wien_left, wien_center, -1];
    game.state.player2.live_card_zone.cards = vec![live_a, live_b].into();

    game.state.recalculate_constants();
    for live in [live_a, live_b] {
        assert_eq!(
            game.state
                .mods
                .get_need_heart_modifier(live, HeartColor::Heart00),
            2
        );
    }

    game.state.player1.stage.stage[1] = -1;
    game.state.recalculate_constants();
    for live in [live_a, live_b] {
        assert_eq!(
            game.state
                .mods
                .get_need_heart_modifier(live, HeartColor::Heart00),
            1
        );
    }
}

// ====================================================================
// PL!S-bp5-011-N (桜内梨子) — 登場: conditional global heart increase
// ====================================================================
// 登場: 自分のステージにいるメンバーが持つハートにheart05が合計5つ以上ある場合、
// 相手のライブ開始時、相手のライブカード置き場にあるライブカード1枚は、
// 成功させるための必要ハートがheart0多くなる。
// ====================================================================

/// Condition met (total heart05 >= 5): opponent's live card gets +1 heart00.
#[test]
fn riko_bp5_condition_met_increases_opponent_hearts() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let chika = game.id("PL!S-sd1-001-SD"); // heart05=2
    let riko_sd = game.id("PL!S-sd1-011-SD"); // heart05=2
    let riko_bp5 = game.id("PL!S-bp5-011-N"); // heart05=1, 登場 trigger
    let opp_live = game.id("PL!-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    // 2 stage members + 1 more from play_to_stage = 3 with total heart05 = 2+2+1 = 5
    game.state.player1.stage.stage[0] = chika;
    game.state.player1.stage.stage[1] = riko_sd;
    game.state.player2.live_card_zone.cards.push(opp_live);

    game.add_to_hand(riko_bp5);
    game.add_to_hand(filler);
    game.give_energy(10);

    game.play_to_stage(riko_bp5, MemberArea::RightSide);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    let mod_at_debut = game
        .state
        .mods
        .get_need_heart_modifier(opp_live, HeartColor::Heart00);
    assert_eq!(
        mod_at_debut, 0,
        "「相手のライブ開始時」 defers the penalty: the opponent's live card \
         must be untouched at the moment Riko debuts, got {mod_at_debut}"
    );

    fire_opponent_live_start(&mut game);

    let mod_val = game
        .state
        .mods
        .get_need_heart_modifier(opp_live, HeartColor::Heart00);
    assert_eq!(
        mod_val, 1,
        "Condition met (heart05=5): opponent's next live start raises heart00 by exactly 1, got {mod_val}"
    );
}

/// 相手のライブカード置き場にあるライブカード**1枚** — ONE card, not all.
///
/// The print fixes the scope: 「相手のライブカード置き場にあるライブカード1枚は、…
/// 必要ハートがheart0多くなる」. The sibling constant above, Wien
/// `PL!SP-bp2-010-P`, is printed 「すべてのライブカード」 and is tested "applies to
/// ALL" — so the contrast IS the content of this line, and it is the one
/// qualifier neither `riko_bp5_*` test varies: both stage exactly ONE opponent
/// live card, where "one" and "all" are indistinguishable.
///
/// The executor `execute_modify_required_hearts_standard`
/// (`engine/src/ability/effects/required_hearts.rs`) iterates the WHOLE
/// `live_card_zone` and never reads the effect's `count` (the dispatch at
/// `dispatch.rs:189` passes `value_or_count` as the *amount*, dropping the
/// 「1枚」). So an opponent live zone of two cards is where a sweep and a
/// single-card grant finally differ — and this test is the one that can see it.
///
/// The setup is otherwise identical to `riko_bp5_condition_met_increases_opponent_hearts`
/// (heart05 total = 5 exactly), so the ONLY new variable is the second live card.
#[test]
fn riko_bp5_condition_met_increases_exactly_one_opponent_live_card() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let chika = game.id("PL!S-sd1-001-SD"); // heart05=2
    let riko_sd = game.id("PL!S-sd1-011-SD"); // heart05=2
    let riko_bp5 = game.id("PL!S-bp5-011-N"); // heart05=1, 登場 trigger
    let opp_live_a = game.id("PL!-sd1-019-SD");
    let opp_live_b = game.id("PL!-sd1-020-SD");
    let filler = game.id("PL!-sd1-010-SD");

    // Two DIFFERENT opponent lives, so "the one card" cannot pass by matching
    // the same print twice.
    game.assert_distinct_card_names(opp_live_a, opp_live_b, "the two opponent lives");

    // Total heart05 = 2 + 2 + 1 = 5 exactly, so the condition is met.
    game.state.player1.stage.stage[0] = chika;
    game.state.player1.stage.stage[1] = riko_sd;
    game.state.player2.live_card_zone.cards =
        vec![opp_live_a, opp_live_b].into();

    game.add_to_hand(riko_bp5);
    game.add_to_hand(filler);
    game.give_energy(10);

    game.play_to_stage(riko_bp5, MemberArea::RightSide);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    let debut_total = [opp_live_a, opp_live_b]
        .iter()
        .map(|&live| {
            game.state
                .mods
                .get_need_heart_modifier(live, HeartColor::Heart00)
        })
        .sum::<i16>();
    assert_eq!(
        debut_total, 0,
        "nothing may be modified before the opponent's live start"
    );

    fire_opponent_live_start(&mut game);

    let mod_a = game
        .state
        .mods
        .get_need_heart_modifier(opp_live_a, HeartColor::Heart00);
    let mod_b = game
        .state
        .mods
        .get_need_heart_modifier(opp_live_b, HeartColor::Heart00);

    // 「1枚」 — exactly one of the two is raised, and the total across the zone
    // is 1, not 2. A sweep over the zone would make this test fail loudly with
    // (1, 1).
    assert_eq!(
        mod_a + mod_b,
        1,
        "ライブカード1枚は… — exactly ONE opponent live card gains +1 heart00 at \
         the opponent's live start; got {mod_a} on the first and {mod_b} on the \
         second (a zone-wide sweep gives (1, 1), which the single-card tests \
         above cannot distinguish from the printed scope)"
    );
}

/// A live card set AFTER the debut must still be the one hit: the printed
/// timing resolves the 「1枚」 against the zone at the opponent's live start,
/// not against the zone at the instant Riko was played.
#[test]
fn riko_bp5_live_card_set_after_debut_is_the_one_modified() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let chika = game.id("PL!S-sd1-001-SD"); // heart05=2
    let riko_sd = game.id("PL!S-sd1-011-SD"); // heart05=2
    let riko_bp5 = game.id("PL!S-bp5-011-N"); // heart05=1
    let filler = game.id("PL!-sd1-010-SD");

    game.state.player1.stage.stage[0] = chika;
    game.state.player1.stage.stage[1] = riko_sd;
    // Deliberately NO opponent live card yet at debut time.
    game.add_to_hand(riko_bp5);
    game.add_to_hand(filler);
    game.give_energy(10);

    game.play_to_stage(riko_bp5, MemberArea::RightSide);
    game.drain_choices_strict(&[], &[]);

    let late_live = game.id("PL!-sd1-020-SD");
    game.state.player2.live_card_zone.cards.push(late_live);

    fire_opponent_live_start(&mut game);

    assert_eq!(
        game.state
            .mods
            .get_need_heart_modifier(late_live, HeartColor::Heart00),
        1,
        "the live card placed after the debut is in the zone at the opponent's live start"
    );
}

/// Condition NOT met (heart05 < 5): no modifier applied.
#[test]
fn riko_bp5_condition_not_met_does_nothing() {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let riko_sd = game.id("PL!S-sd1-011-SD"); // heart05=2
    let riko_bp5 = game.id("PL!S-bp5-011-N"); // heart05=1 (only this + riko_sd after play)
    let opp_live = game.id("PL!-sd1-019-SD");
    let filler = game.id("PL!-sd1-010-SD");

    // Only 1 member on stage with heart05=2; after playing riko_bp5 total = 2+1 = 3 < 5
    game.state.player1.stage.stage[0] = riko_sd;
    game.state.player2.live_card_zone.cards.push(opp_live);

    game.add_to_hand(riko_bp5);
    game.add_to_hand(filler);
    game.give_energy(10);

    game.play_to_stage(riko_bp5, MemberArea::RightSide);

    // Answer what cannot be declined, decline what can: a mandatory
    // prompt left parked mid-ability produces exactly the absence
    // the next assertion checks, so nothing fails.
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    fire_opponent_live_start(&mut game);

    let mod_val = game
        .state
        .mods
        .get_need_heart_modifier(opp_live, HeartColor::Heart00);
    assert_eq!(
        mod_val, 0,
        "Condition not met (heart05=3): no modifier should be applied at the opponent's live start"
    );
}
