//! Q342 / Q344 — the timing of a 登場 ability gained by 百生吟子
//! `PL!HS-bp8-004-R＋` ab#1, the 「その【登場】能力をコストを支払わずに発動させる」
//! half of
//!
//! 「手札を1枚控え室に置く：これにより控え室に置いたカードがコスト13以下の
//!   『蓮ノ空』のメンバーカードの場合、ライブ終了時まで、このメンバーは、
//!   そのカードが持つ【登場】能力1つを得る。その【登場】能力をコストを
//!   支払わずに発動させる。」
//!
//! * **Q342**: gaining and firing a 登場/ライブ開始時 ability through the 起動 is
//!   legal, but the SAME gained ability must not fire again at its own later
//!   timing. The fixture uses 村野さやか `PL!HS-pb1-010-R`, whose printed ability
//!   carries BOTH triggers, so a re-fire is observable (a second opponent member
//!   would be waited).
//! * **Q344**: 吟子 baton-touched in from a Hasunosora member other than 徒町小鈴;
//!   the 登場 ability copied from 小鈴 prints 「「徒町小鈴」以外の『蓮ノ空』の
//!   メンバーからバトンタッチして登場した場合」. That condition is false (the copy
//!   belongs to 小鈴, who never debuted by that baton touch), so nothing fires.

use crate::helpers::*;
use rabuka_engine::core::types::AbilityTrigger;
use rabuka_engine::triggers::TriggerKind;
use rabuka_engine::zones::MemberArea;

/// 百生吟子 `PL!HS-bp8-004-R＋` — the 起動 owner.
const NAGI: &str = "PL!HS-bp8-004-R＋";
/// 村野さやか `PL!HS-pb1-010-R` — cost 2, 蓮ノ空, 登場/ライブ開始時 dual trigger:
/// 「自分のステージにコスト10以上のメンバーがいる場合、相手のステージにいる
///   コスト4以下のメンバー1人をウェイトにする」. Q342's cost card.
const SAYAKA_DUAL: &str = "PL!HS-pb1-010-R";
/// 徒町小鈴 `PL!HS-sd1-005-SD` — cost 13, 蓮ノ空, 登場 with a baton-source
/// condition. Q344's cost card.
const KOZUZU: &str = "PL!HS-sd1-005-SD";
/// Hasunosora member that is NOT 小鈴 — 吟子's baton source in Q344.
const HANARU: &str = "PL!HS-sd1-001-SD";
/// Two cost-2 opponent members: one is waited by the fired 起動, the other is the
/// canary for an illegal second firing.
const CHEAP_A: &str = "PL!SP-bp7-002-R";
const CHEAP_B: &str = "PL!SP-sd1-006-SD";
/// A 『蓮ノ空』 live card for 小鈴's 「控え室からライブカードを1枚手札に加える」.
const LIVE: &str = "PL!HS-bp1-020-L";

fn is_wait(game: &TestGame, id: i16) -> bool {
    game.state.mods.get_orientation_modifier(id) == Some("wait")
}

// ─────────────────────────────────────────────────────────────
// Q342 — fired once via 起動, never at its own natural timing
// ─────────────────────────────────────────────────────────────

struct Q342Run {
    game: TestGame,
    nagi: i16,
    cheap_a: i16,
    cheap_b: i16,
    gained_idx: usize,
}

fn run_q342() -> Q342Run {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nagi = game.new_id(NAGI);
    let cost_card = game.new_id(SAYAKA_DUAL);
    let cheap_a = game.new_id(CHEAP_A);
    let cheap_b = game.new_id(CHEAP_B);
    game.assert_card_identity(nagi, NAGI);
    game.assert_card_identity(cost_card, SAYAKA_DUAL);

    game.state.player1.stage.stage = [-1, nagi, -1];
    game.state.player2.stage.stage = [cheap_a, -1, cheap_b];

    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(cost_card);
    game.give_energy(5);
    game.state.recalculate_constants();

    game.activate_ability(nagi);
    // 1. the 起動's own discard cost takes hand index 0 (さやか).
    game.drain_choices_strict(&["SelectCard"], &[0]);

    // The gained ability must now exist on 吟子 — the negative half of Q342 is
    // only meaningful if there is something that COULD fire again.
    // Identified by printed text, not by trigger: firing the copy consumes its
    // automatic triggers (the Q342 fix), so a trigger-based lookup here would
    // no longer find it.
    let gained_idx = game
        .state
        .gained_card_abilities
        .get(&nagi)
        .and_then(|list| {
            list.iter()
                .position(|a| a.full_text.contains("コスト10以上"))
        })
        .expect("Q342: the 起動 must have registered さやか's dual-trigger ability");

    Q342Run {
        game,
        nagi,
        cheap_a,
        cheap_b,
        gained_idx,
    }
}

/// Q342: 「得て発動させることはできます」 — the gained dual-trigger ability fires
/// through the 起動 and waits one opponent member with 吟子 (cost 17 ≥ 10) on stage.
#[test]
/// Q342 — gained 登場 fires once via the 起動.
fn q342_gained_ability_fires_once_through_kidou() {
    let run = run_q342();
    assert!(
        is_wait(&run.game, run.cheap_a) ^ is_wait(&run.game, run.cheap_b),
        "Q342: exactly one cost-4 opponent member is waited by the fired 登場; \
         cheap_a={} cheap_b={}",
        is_wait(&run.game, run.cheap_a),
        is_wait(&run.game, run.cheap_b)
    );
}

/// Q342: 「【ライブ開始時】のタイミングで同じ能力を発動させることはできません」.
/// The stored copy must no longer carry the ライブ開始時 trigger after it was
/// fired through the 起動 — otherwise the next trigger scan can fire it again.
#[test]
/// Q342 — fired copy loses its other trigger.
fn q342_fired_gained_ability_cannot_fire_at_live_start() {
    let mut run = run_q342();
    let ability = &run.game.state.gained_card_abilities[&run.nagi][run.gained_idx];
    assert!(
        !ability.has_trigger(TriggerKind::LiveStart),
        "Q342: 村野さやか's ability is printed 登場/ライブ開始時, but once fired via \
         吟子's 起動 the same copy must not remain live at ライブ開始時"
    );

    // Drive the natural-timing enqueue path directly with the gained id — this
    // is exactly what a live-start scan does for a gained ability that still
    // carries the LiveStart trigger. No card may be waited, and no prompt may
    // be raised, if the ruling is honored.
    let card_no = run.game.db.get_card(run.nagi).unwrap().card_no.to_string();
    let pid = run.game.state.player1.id.clone();
    let ability_id = format!("{}_gained_{}", card_no, run.gained_idx);
    run.game.state.trigger_auto_ability(
        ability_id,
        AbilityTrigger::LiveStart,
        pid.clone(),
        Some(card_no),
        Some(run.nagi),
        None,
        None,
    );
    run.game.state.process_pending_auto_abilities(&pid);
    run.game.drain_choices_strict(&[], &[]);
    assert!(
        !(is_wait(&run.game, run.cheap_a) && is_wait(&run.game, run.cheap_b)),
        "Q342: the ライブ開始時 timing must not fire the already-fired gained \
         ability — both opponent members waited means it fired twice"
    );
}

// ─────────────────────────────────────────────────────────────
// Q344 — the copied 小鈴 登場 condition is false, so nothing happens
// ─────────────────────────────────────────────────────────────

struct Q344Run {
    game: TestGame,
    nagi: i16,
    spare: i16,
    live: i16,
    hand_before: usize,
    deck_before: usize,
    waitroom_before: usize,
}

fn run_q344() -> Q344Run {
    let db = load_real_database();
    let mut game = TestGame::new(db);
    let nagi = game.new_id(NAGI);
    let hanaru = game.new_id(HANARU);
    let kozuzu = game.new_id(KOZUZU);
    let spare = game.new_id("PL!HS-bp5-008-R");
    let live = game.new_id(LIVE);
    game.assert_card_identity(nagi, NAGI);
    game.assert_card_identity(hanaru, HANARU);
    game.assert_card_identity(kozuzu, KOZUZU);

    // 吟子 debuts by baton-touching a Hasunosora member that is NOT 小鈴.
    game.state.player1.stage.stage = [-1, hanaru, -1];
    game.state.player1.hand.cards.push(nagi);
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }
    game.give_energy(25);
    game.play_to_stage_baton(nagi, MemberArea::Center);
    // 花帆's 自動 (activate 2 energy when baton-touched by a cost-10+ member)
    // and 吟子's own 登場 are queued together; answer the ordering prompt with
    // option 0 (花帆 first), then continue with 吟子's draw.
    game.drain_choices_strict(&["SelectAutoAbility", "SelectCard"], &[0]);

    assert_eq!(
        game.state.player1.stage.stage[1], nagi,
        "premise: 吟子 landed on 花帆's lane"
    );
    let replaced = game
        .state
        .baton_touch_replaced_member_id
        .expect("premise: a baton touch was recorded");
    assert_eq!(replaced, hanaru, "premise: the baton source is 花帆, not 小鈴");
    assert_ne!(replaced, kozuzu, "Q344 premise: the source is NOT 徒町小鈴");

    // 小鈴's 登場 would fetch this live card from the waitroom if it fired.
    game.state.player1.waitroom.cards.clear();
    game.state.player1.waitroom.cards.push(live);
    // Deterministic cost selection for the 起動: index 0 is 小鈴.
    game.state.player1.hand.cards.clear();
    game.state.player1.hand.cards.push(kozuzu);
    game.state.player1.hand.cards.push(spare);
    let hand_before = game.state.player1.hand.cards.len();
    let deck_before = game.state.player1.main_deck.cards.len();
    let waitroom_before = game.state.player1.waitroom.cards.len();

    game.activate_ability(nagi);
    // The 起動's own discard cost is the only prompt the ruling allows.
    game.select_indices(&[0]);
    game.drain_choices_strict(&[], &[]);

    Q344Run {
        game,
        nagi,
        spare,
        live,
        hand_before,
        deck_before,
        waitroom_before,
    }
}

/// Q344 premise: the 起動 DID copy 小鈴's 登場 ability onto 吟子. Without this
/// pin, "nothing happened" could just mean the gain never occurred.
#[test]
/// Q344 — cost card's 登場 is genuinely copied.
fn q344_the_kozuzu_debut_is_copied_onto_nagi() {
    let run = run_q344();
    let gained = run
        .game
        .state
        .gained_card_abilities
        .get(&run.nagi)
        .expect("Q344: the 起動 must copy the cost card's 登場 ability");
    assert!(
        gained
            .iter()
            .any(|a| a.has_trigger(TriggerKind::Debut)),
        "Q344: the copied ability must be a 登場 ability"
    );
}

/// Q344: 「【登場】能力は発動しません。」 — the hand keeps only the spare card
/// (one consumed by the 起動 cost), the deck is untouched, and the live card
/// stays in the waitroom.
#[test]
/// Q344 — false baton condition means no draw.
fn q344_kozuzu_debut_does_not_fire_and_hand_deck_are_unchanged() {
    let run = run_q344();
    assert_eq!(
        run.hand_before, 2,
        "premise: 小鈴 and one spare card in hand"
    );
    assert_eq!(
        run.game.state.player1.hand.cards.len(),
        1,
        "Q344: only the 起動's own cost may consume a hand card; the copied 登場 \
         must not fetch a live card into hand — got {:?}",
        run.game.state.player1.hand.cards
    );
    assert!(
        run.game.state.player1.hand.cards.contains(&run.spare),
        "Q344: the sole surviving hand card is the spare, not a fetched live card"
    );
    assert_eq!(
        run.game.state.player1.main_deck.cards.len(),
        run.deck_before,
        "Q344: the copied 登場 draws nothing from the deck"
    );
    assert_eq!(
        run.game.state.player1.waitroom.cards.len(),
        run.waitroom_before + 1,
        "Q344: only 小鈴 (the cost) joins the waitroom; the live card stays there"
    );
    assert!(
        run.game.state.player1.waitroom.cards.contains(&run.live),
        "Q344: the live card is still in the waitroom"
    );
}
