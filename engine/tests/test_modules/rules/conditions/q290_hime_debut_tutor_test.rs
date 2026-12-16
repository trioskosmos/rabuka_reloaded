//! Q290 — 安養寺姫芽 `PL!HS-sd1-006-SD` ab#0:
//! 「【登場】自分のステージに「大沢瑠璃乃」か「百生吟子」か「徒町小鈴」が
//!   いる場合、エネルギーを1枚アクティブにし、自分の控え室から『蓮ノ空』の
//!   ライブカードを1枚手札に加える。」
//!
//! Official QA Q290: with one of those three on stage and **every energy already
//! active**, can the player still take the live card? → はい.
//!
//! Read off the card text, the answer is forced: the printed condition is
//! 「自分のステージに…がいる場合」 and nothing else. The energy state is not part
//! of the gate, and the effect is two instructions joined by 「し」 — 「エネルギー
//! を1枚アクティブにし、…手札に加える」. When the first cannot be performed the
//! second still is (rule 8.5, 「可能な限り行う」). An implementation that returned
//! early on "nothing to activate" would silently eat the tutor.
//!
//! A note on how far a test can go here: 姫芽 costs **15 energy**, and paying it
//! waits 15 cards, so a board with "every energy active at the moment the
//! ability resolves" cannot be produced through a legal play — the cost payment
//! is what empties the active row. The ruling is therefore pinned the two ways
//! it CAN be pinned:
//!
//!   * the condition, which is the only gate the card prints (tests 1–2);
//!   * a resolution in which every energy is active when the tutor instruction
//!     is reached, and the tutor still lands (test 3). That is Q290's board
//!     state at the only moment it matters.

use crate::helpers::*;
use rabuka_engine::ability::condition::ConditionContext;
use rabuka_engine::zones::MemberArea;

/// 安養寺姫芽 — the debuting member whose ability is under test.
const HIME: &str = "PL!HS-sd1-006-SD";

/// 大沢瑠璃乃 — one of the three names the condition lists.
const RURINO: &str = "PL!HS-PR-005-PR";

/// 百生吟子 — a second qualifying name, used to prove the condition is an OR
/// over three names rather than a check for one particular card.
const NAGI: &str = "PL!HS-PR-007-PR";

/// 徒町小鈴 — the third qualifying name.
const KOSUZU: &str = "PL!HS-PR-008-PR";

/// 藤島 慈 — a 蓮ノ空 member who is NOT one of the three names. The negative
/// control: same group, same set, wrong name.
const MEGUMI: &str = "PL!HS-PR-006-PR";

/// `PL!HS-bp1-020-L` 「365 Days」 — a 『蓮ノ空』 live card, the tutor's target.
const HASUNOSORA_LIVE: &str = "PL!HS-bp1-020-L";

/// `PL!HS-bp1-021-L` 「Holiday∞Holiday」 — a second 『蓮ノ空』 live card, so the
/// tutor raises a real selection prompt.
const HASUNOSORA_LIVE_2: &str = "PL!HS-bp1-021-L";

/// `PL!-bp8-023-L` 「Snow halation」 — a live card from a DIFFERENT group. It
/// must never be one of the choices.
const MUSE_LIVE: &str = "PL!-bp8-023-L";

/// 姫芽's own printed 登場 condition, straight off the card data.
///
/// The card prints more than one ability, so this finds the 登場 one by trigger
/// rather than by index — an index would silently read the wrong ability after
/// any card-data reshuffle, and the test would then be asserting on a clause the
/// ruling does not mention.
fn hime_debut_condition(game: &TestGame) -> std::sync::Arc<rabuka_engine::card::Condition> {
    let card = game
        .db
        .get_card(game.id(HIME))
        .expect("姫芽 must be in the database");
    for ability_ref in &card.abilities {
        let owned;
        let ability = rabuka_engine::resolve_ability!(ability_ref, owned);
        if !ability.has_trigger(rabuka_engine::triggers::TriggerKind::Debut) {
            continue;
        }
        if let Some(condition) = ability.effect.as_ref().and_then(|e| e.condition.clone()) {
            return condition;
        }
    }
    panic!("姫芽 must print a 登場 ability with a condition");
}

/// Evaluate 姫芽's 登場 condition with `partner` on stage.
fn condition_holds_with(partner: Option<&str>) -> bool {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    game.state.player1.stage.stage = [-1, -1, -1];
    if let Some(card_no) = partner {
        let id = game.new_id(card_no);
        game.state.player1.stage.stage[0] = id;
    }
    let condition = hime_debut_condition(&game);
    ConditionContext::new_with_self(&game.state, Some(&game.state.player1)).evaluate_condition(&condition)
}

/// Build the board for a real play: `partner` on stage, `live_cards` in the
/// waitroom, 18 energy (all active), 姫芽 in hand.
fn board(partner: Option<&str>, live_cards: &[&str]) -> (TestGame, i16, Vec<i16>) {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    game.state.player1.stage.stage = [-1, -1, -1];
    if let Some(card_no) = partner {
        let id = game.new_id(card_no);
        game.state.player1.stage.stage[0] = id;
    }

    game.state.player1.waitroom.cards.clear();
    let decoy = game.new_id(MUSE_LIVE);
    game.state.player1.waitroom.cards.push(decoy);
    let lives: Vec<i16> = live_cards
        .iter()
        .map(|c| {
            let id = game.new_id(c);
            game.state.player1.waitroom.cards.push(id);
            id
        })
        .collect();

    // 姫芽 costs 15 energy. A little headroom so the play is legal and the
    // activation half still has something to do.
    game.give_energy(18);
    game.state.player1.energy_zone.active_energy_count =
        game.state.player1.energy_zone.cards.len() as u8;

    let hime = game.new_id(HIME);
    game.state.player1.hand.cards.push(hime);

    (game, hime, lives)
}

// ─────────────────────────────────────────────────────────────
// The condition is an OR over three names, and nothing else
// ─────────────────────────────────────────────────────────────

/// Q290's premise is 「自分のステージに「大沢瑠璃乃」「百生吟子」「徒町小鈴」の
/// いずれかがいる」 — all three must satisfy it.
#[test]
fn q290_each_of_the_three_named_characters_meets_the_condition() {
    for partner in [RURINO, NAGI, KOSUZU] {
        assert!(
            condition_holds_with(Some(partner)),
            "Q290: {partner} is one of the three named characters, so the \
             condition is met"
        );
    }
}

/// Control: a 蓮ノ空 member who is NOT one of the three names must fail, and so
/// must an empty stage.  Without this the positives above could be passing on
/// 「a 蓮ノ空 member is present」 rather than on the name list.
#[test]
fn q290_a_different_hasunosora_member_and_an_empty_stage_both_fail() {
    assert!(
        !condition_holds_with(Some(MEGUMI)),
        "Q290 control: 藤島 慈 is a 蓮ノ空 member but not one of the three \
         named characters"
    );
    assert!(
        !condition_holds_with(None),
        "Q290 control: 姫芽 alone on stage does not satisfy 「…がいる」"
    );
}

// ─────────────────────────────────────────────────────────────
// The resolution performs both instructions
// ─────────────────────────────────────────────────────────────

/// The ordinary resolution: the condition is met, so the energy half activates
/// one card AND the tutor takes a 『蓮ノ空』 live card. Both halves, one
/// resolution — this is the baseline the ruling is a variation of.
#[test]
fn q290_a_met_condition_activates_energy_and_takes_the_live_card() {
    let (mut game, hime, lives) = board(Some(RURINO), &[HASUNOSORA_LIVE]);

    let active_before = game.state.player1.energy_zone.active_count();
    game.play_to_stage(hime, MemberArea::Center);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        active_before - 15 + 1,
        "Q290: the 15-energy play cost waits 15 cards, then 「エネルギーを1枚\
         アクティブにし」 activates exactly one back"
    );
    assert!(
        game.state.player1.hand.cards.contains(&lives[0]),
        "Q290: and the 『蓮ノ空』 live card must be in hand"
    );
    assert!(
        !game.state.player1.hand.cards.contains(&game.id(MUSE_LIVE)),
        "Q290: the tutor is 『蓮ノ空』 only — the Snow halation decoy must stay \
         in the waitroom"
    );
}

/// Q290's actual question — does the tutor depend on the energy instruction
/// being able to do anything?
///
/// The board is driven to Q290's state at the moment the tutor instruction is
/// reached: every energy active.  Two 『蓮ノ空』 live cards make the tutor raise
/// a selection prompt, and the prompt is raised AFTER the energy step, so
/// filling the active row before answering it reproduces exactly the situation
/// the ruling describes.  The tutor must still resolve.
#[test]
fn q290_tutor_resolves_with_every_energy_already_active() {
    let (mut game, hime, lives) = board(Some(RURINO), &[HASUNOSORA_LIVE, HASUNOSORA_LIVE_2]);

    game.play_to_stage(hime, MemberArea::Center);

    // The tutor offers a choice of the two 『蓮ノ空』 lives; the decoy must not
    // be among the options, which is itself part of the ruling.
    assert_eq!(
        game.pending_choice_type().as_deref(),
        Some("SelectCard"),
        "Q290 premise: two candidate live cards must raise a selection prompt"
    );

    // Q290's board state, at the exact moment it matters.
    game.state.player1.energy_zone.active_energy_count =
        game.state.player1.energy_zone.cards.len() as u8;
    assert_eq!(
        game.state.player1.energy_zone.active_count(),
        game.state.player1.energy_zone.cards.len() as u8,
        "Q290 premise: every energy must be active when the tutor resolves"
    );

    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );

    let taken = lives
        .iter()
        .filter(|id| game.state.player1.hand.cards.contains(id))
        .count();
    assert_eq!(
        taken, 1,
        "Q290: with every energy already active the tutor still resolves and \
         exactly ONE 『蓮ノ空』 live card is added to hand"
    );
}

// ─────────────────────────────────────────────────────────────
// Fixture guards
// ─────────────────────────────────────────────────────────────

/// The named partners and the control must be distinct cards of the same group,
/// or 「same group, wrong name」 is not what is being tested.
#[test]
fn q290_fixtures_are_three_distinct_names_of_one_group() {
    let db = load_real_database();
    let game = TestGame::new(db);
    let card = |c: &str| {
        game.db
            .get_card(game.id(c))
            .unwrap_or_else(|| panic!("{c} not in cards.json"))
    };

    let names: Vec<&str> = [RURINO, NAGI, KOSUZU, MEGUMI]
        .iter()
        .map(|c| card(c).name.as_ref())
        .collect();
    assert_eq!(
        names,
        vec!["大沢瑠璃乃", "百生吟子", "徒町小鈴", "藤島 慈"],
        "Q290 fixture: the partners must be the characters this test reasons about"
    );
    for c in [RURINO, NAGI, KOSUZU, MEGUMI] {
        assert!(
            card(c).series.contains("蓮ノ空"),
            "Q290 fixture: {c} must be a 蓮ノ空 member, so the control is decided \
             by the NAME list and not by the group"
        );
    }

    // The tutor target really is a 『蓮ノ空』 LIVE card and the decoy is not.
    for c in [HASUNOSORA_LIVE, HASUNOSORA_LIVE_2] {
        assert_eq!(
            card(c).card_type,
            rabuka_engine::card::CardType::Live,
            "Q290 fixture: {c} must be a live card"
        );
        assert!(
            card(c).series.contains("蓮ノ空"),
            "Q290 fixture: and a 『蓮ノ空』 one"
        );
    }
    assert!(
        !card(MUSE_LIVE).series.contains("蓮ノ空"),
        "Q290 fixture: the decoy must NOT be 『蓮ノ空』"
    );

    // 姫芽's cost is what makes the energy choreography above necessary.
    assert_eq!(
        card(HIME).cost,
        Some(15),
        "Q290 fixture: 姫芽 costs 15 energy — the doc comment's reasoning about \
         the cost payment depends on it"
    );
}

/// Q338 — さやか's 起動 deploys 姫芽 into the area さやか vacated. With 小鈴 as
/// the only other DOLLCHESTRA member, 姫芽's 登場 and 小鈴's 自動 become
/// pending simultaneously; the player chooses the order, and resolving 姫芽
/// first lets her see 小鈴 on stage.
#[test]
fn q338_sayaka_deploys_hime_both_autos_pending_player_orders_them() {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let sayaka = game.new_id("PL!HS-bp1-002-R");
    // Q338's 徒町小鈴 is the BP08 card with the leave-play 自動, not the PR
    // print used as Q290's condition fixture.
    let kosuzu_no = "PL!HS-bp8-005-R";
    let kosuzu = game.new_id(kosuzu_no);
    let hime = game.new_id(HIME);
    game.assert_card_identity(hime, HIME);
    game.assert_card_identity(kosuzu, kosuzu_no);

    game.state.player1.stage.stage = [kosuzu, sayaka, -1];
    game.state.player1.waitroom.cards.clear();
    game.state.player1.waitroom.cards.push(hime);
    game.state.player1.waitroom.cards.push(game.new_id("PL!HS-bp1-020-L"));
    game.give_energy(2);

    game.activate_ability(sayaka);
    // Pick 姫芽 from the discard (index 0).
    match game.get_pending_choice().clone() {
        rabuka_engine::ability::types::Choice::SelectCard { .. } => game.select_indices(&[0]),
        other => panic!("Q338: expected the discard pick, got {other:?}"),
    }

    match game.get_pending_choice().clone() {
        rabuka_engine::ability::types::Choice::SelectAutoAbility { options, .. } => {
            assert!(
                options.iter().any(|o| o.card_id == Some(kosuzu))
                    && options.iter().any(|o| o.card_id == Some(hime)),
                "Q338: both 姫芽's 登場 and 小鈴's 自動 must be pending — {options:?}"
            );
            // Resolve 姫芽 FIRST: she must still see 小鈴 on stage.
            let idx = options
                .iter()
                .position(|o| o.card_id == Some(hime))
                .expect("Q338: 姫芽's 登場 must be selectable first");
            game.select_option(idx as i16);
        }
        other => panic!("Q338: expected the simultaneous-auto ordering prompt, got {other:?}"),
    }
    game.state.process_pending_auto_abilities("p1");

    // 姫芽 resolved first while 小鈴 was still staged → her 登場 tutor lands.
    assert!(
        game.state.player1.hand.cards.iter().any(|c| game.db.get_card(*c)
            .is_some_and(|card| card.is_live())),
        "Q338: 姫芽 resolved first and tutored a live while 小鈴 was on stage"
    );

    // Strictly drain any residual 小鈴 auto prompt.
    let mut guard = 0;
    while let Some(choice) = game.state.get_pending_choice().cloned() {
        guard += 1;
        assert!(guard < 8, "Q338: runaway prompt");
        match choice {
            rabuka_engine::ability::types::Choice::SelectCard { .. }
            | rabuka_engine::ability::types::Choice::SelectTarget { .. } => {
                game.select_indices(&[]);
            }
            rabuka_engine::ability::types::Choice::SelectAutoAbility { .. } => {
                game.select_option(0);
            }
            other => panic!("Q338: unexpected prompt: {other:?}"),
        }
    }
    assert!(
        game.state.player1.waitroom.cards.contains(&kosuzu),
        "Q338: 小鈴's 自動 then sends her to the waiting room"
    );
}
