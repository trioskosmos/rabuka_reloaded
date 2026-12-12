//! Q341 / Q343 — 百生吟子 `PL!HS-bp8-004-R＋` ab#1:
//! 「【起動】【ターン1回】手札を1枚控え室に置く：これにより控え室に置いた
//!   カードがコスト13以下の『蓮ノ空』のメンバーカードの場合、ライブ終了時まで、
//!   このメンバーは、そのカードが持つ【登場】能力1つを得る。その【登場】能力を
//!   コストを支払わずに発動させる。」
//!
//! This one ability raises a whole cluster of rulings, because "the 登場 ability
//! of the discarded card" is an ability that was written assuming its own card
//! had just entered the stage — its 「このメンバー」 is somebody else, its cost
//! has already been notionally paid, and its optional clauses are still optional.
//!
//! * **Q341** 「【登場】能力のコストとは何にあたりますか？」 → 「能力内の「:」の
//!   前にあたる内容」.  So "cost" is a SYNTACTIC property of the printed text,
//!   not a semantic one: whatever sits left of the colon. Everything after it is
//!   effect, including 「〜してもよい。そうした場合」 clauses that read like
//!   costs. Test 1 pins that against the parse, because every other ruling in
//!   this file is downstream of it.
//! * **Q343** 大沢瑠璃乃 `PL!HS-bp1-005-R` 「手札を3枚まで控え室に置いてもよい：
//!   これにより置いた枚数分カードを引く」 — with no cards in hand the cost
//!   cannot be paid at all, so nothing is drawn.
//!
//! Q345 and Q346 belong to the same family and are pinned in
//! `q345_q346_gained_debut_ability_without_cost_test.rs`: the 起動's second step
//! 「その【登場】能力をコストを支払わずに発動させる」 fires the gained ability with
//! its cost WAIVED. Q343's draw is the negative half of that waiver — the cost was
//! never paid, so the 「これにより置いた枚数分」 consequence is 0.

use crate::helpers::*;

/// 百生吟子 `PL!HS-bp8-004-R＋` — the 起動 that gains and fires a 登場 ability.
const NAGI: &str = "PL!HS-bp8-004-R＋";

/// 桂城 泉 `PL!HS-bp5-008-R` — 登場 with a 「このメンバーをウェイトにし、
/// 手札を1枚控え室に置いてもよい：」 cost. Q345's card.
const IZUMI: &str = "PL!HS-bp5-008-R";

/// 大沢瑠璃乃 `PL!HS-bp1-005-R` — 登場 whose cost is 「手札を3枚まで控え室に
/// 置いてもよい」. Q343's card.
const RURINO: &str = "PL!HS-bp1-005-R";

/// 百生吟子 `PL!HS-pb1-020-N` — 登場 whose hand discard sits AFTER the colon.
/// Q346's card.
const NAGI_PB: &str = "PL!HS-pb1-020-N";

/// A 『蓮ノ空』 live card, for Q346's 「控え室にライブカードが3枚以上」 gate.
const HASUNOSORA_LIVE: &str = "PL!HS-bp1-020-L";

/// A cost≥9 『蓮ノ空』 member — eligible target for 桂城 泉's post-colon look-5.
const HASUNOSORA_COST9: &str = "PL!HS-bp1-011-N";

/// A 『スリーズブーケ』 member — eligible target for 百生吟子 pb1-020's post-colon tutor.
const BOUQUET_MEMBER: &str = "PL!HS-pb1-001-R";

/// Stage 吟子 and put `target` in hand, then run the 起動 and answer every
/// prompt.  `live_in_waitroom` stocks the waitroom with that many 『蓮ノ空』 live
/// cards, which is Q346's gate.
fn run_kidou(target: &str, live_in_waitroom: usize) -> TestGame {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let nagi = game.new_id(NAGI);
    game.state.player1.stage.stage = [-1, nagi, -1];

    // A stocked deck so draws have somewhere to come from.
    let filler = game.id("PL!-sd1-010-SD");
    game.state.player1.main_deck.cards.clear();
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
    }

    game.state.player1.waitroom.cards.clear();
    for _ in 0..live_in_waitroom {
        let live = game.new_id(HASUNOSORA_LIVE);
        game.state.player1.waitroom.cards.push(live);
    }

    // The 起動's cost is 「手札を1枚控え室に置く」, and the card discarded is the
    // one whose 登場 ability is gained — so the hand holds exactly that card.
    game.state.player1.hand.cards.clear();
    let id = game.new_id(target);
    game.state.player1.hand.cards.push(id);

    game.activate_ability(nagi);
    let drained = game.drain_choices();
    assert!(
        drained.iter().all(|k| matches!(*k, "SelectCard")),
        "unexpected prompt kinds: {drained:?}"
    );
    game
}

// ─────────────────────────────────────────────────────────────
// Q341 — 「コスト」 is everything left of the colon
// ─────────────────────────────────────────────────────────────

/// Q341: 「能力内の「:」の前にあたる内容が該当します。」
///
/// Behavioural proof of the syntactic colon boundary through 百生吟子's 起動
/// (「その【登場】能力をコストを支払わずに発動させる」):
///
/// 1. **Left of the colon (`IZUMI`)**: 「このメンバーをウェイトにし、手札を1枚控え室に
///    置いてもよい：」 sits left of the colon, so the waiver skips BOTH the self-wait
///    and the hand discard, while the post-colon deck-top-5 optional take still runs.
/// 2. **Right of the colon (`NAGI_PB`)**: 「手札を2枚控え室に置いてもよい。そうした場合」
///    has no colon before it, so it is effect — NOT cost. The waiver does NOT skip it:
///    the optional 2-card hand discard prompt is still offered and, when paid, fetches
///    the 『スリーズブーケ』 member from the waitroom.
#[test]
fn q341_the_colon_decides_what_is_a_cost() {
    let db = load_real_database();

    // ── Half 1: Pre-colon clauses (IZUMI) are waived; post-colon effect runs ──
    {
        let mut game = TestGame::new(db.clone());
        let nagi = game.new_id(NAGI);
        let izumi = game.new_id(IZUMI);
        let spare1 = game.new_id("PL!-sd1-010-SD");
        let spare2 = game.new_id("PL!-sd1-010-SD");
        let target_member = game.new_id(HASUNOSORA_COST9);
        let filler = game.id("PL!-sd1-010-SD");

        game.assert_card_identity(nagi, NAGI);
        game.assert_card_identity(izumi, IZUMI);
        game.state.player1.stage.stage = [-1, nagi, -1];
        game.state.player1.main_deck.cards.clear();
        // Put the eligible cost≥9 蓮ノ空 member at top of deck, followed by 19 fillers.
        game.state.player1.main_deck.cards.push(target_member);
        for _ in 0..19 {
            game.state.player1.main_deck.cards.push(filler);
        }
        game.state.player1.waitroom.cards.clear();
        game.state.player1.hand.cards = vec![izumi, spare1, spare2].into();

        game.activate_ability(nagi);
        // 1) Pay the 起動's own cost by discarding IZUMI (index 0).
        game.assert_pending_choice_type("SelectCard", "Q341: 起動 cost discard prompt");
        game.select_indices(&[0]);
        // 2) IZUMI's pre-colon wait + hand-discard MUST be waived — the very next
        //    prompt must be the post-colon look-5 optional take (not a hand discard).
        assert_ne!(
            game.state.mods.get_orientation_modifier(nagi).as_deref(),
            Some("wait"),
            "Q341: IZUMI's pre-colon self-wait is a cost and must be waived"
        );
        assert_eq!(
            game.state.player1.hand.cards.as_slice(),
            &[spare1, spare2],
            "Q341: IZUMI's pre-colon hand discard is a cost and must be waived"
        );
        game.assert_pending_choice_type("SelectCard", "Q341: IZUMI post-colon look-5 prompt");
        game.select_indices(&[0]); // take target_member from the looked-at 5
        game.drain_choices_strict(&[], &[]);

        assert!(
            game.state.player1.hand.cards.contains(&target_member),
            "Q341: IZUMI's post-colon look-5 effect must still resolve and add the target to hand"
        );
        assert_eq!(
            game.state.player1.hand.cards.len(),
            3,
            "Q341: hand must hold both untouched spares plus the tutored cost≥9 member"
        );
    }

    // ── Half 2: Post-colon optional discard (NAGI_PB) is NOT a cost, NOT waived ──
    {
        let mut game = TestGame::new(db);
        let nagi = game.new_id(NAGI);
        let nagi_pb = game.new_id(NAGI_PB);
        let spare1 = game.new_id("PL!-sd1-010-SD");
        let spare2 = game.new_id("PL!-sd1-010-SD");
        let bouquet = game.new_id(BOUQUET_MEMBER);
        let filler = game.id("PL!-sd1-010-SD");

        game.assert_card_identity(nagi_pb, NAGI_PB);
        game.state.player1.stage.stage = [-1, nagi, -1];
        game.state.player1.main_deck.cards.clear();
        for _ in 0..10 {
            game.state.player1.main_deck.cards.push(filler);
        }
        game.state.player1.waitroom.cards.clear();
        for _ in 0..3 {
            let live = game.new_id(HASUNOSORA_LIVE);
            game.state.player1.waitroom.cards.push(live);
        }
        game.state.player1.waitroom.cards.push(bouquet);
        game.state.player1.hand.cards = vec![nagi_pb, spare1, spare2].into();

        game.activate_ability(nagi);
        // 1) Pay the 起動's own cost by discarding NAGI_PB (index 0).
        game.assert_pending_choice_type("SelectCard", "Q341: 起動 cost discard prompt");
        game.select_indices(&[0]);
        // 2) NAGI_PB's 「手札を2枚控え室に置いてもよい」 sits AFTER the colon (no colon),
        //    so it is NOT waived — the player is still prompted to discard 2 hand cards.
        game.assert_pending_choice_type(
            "SelectCard",
            "Q341: NAGI_PB post-colon optional 2-card discard prompt",
        );
        game.select_indices(&[0, 1]);
        // 3) Having paid the post-colon optional discard, the tutor prompts are offered
        //    (1 『スリーズブーケ』 member + 1 live card from waitroom).
        game.assert_pending_choice_type("SelectCard", "Q341: NAGI_PB follow-up member tutor prompt");
        game.select_indices(&[0]);
        game.assert_pending_choice_type("SelectCard", "Q341: NAGI_PB follow-up live tutor prompt");
        game.select_indices(&[0]);
        game.drain_choices_strict(&[], &[]);

        assert!(
            !game.state.player1.hand.cards.contains(&spare1)
                && !game.state.player1.hand.cards.contains(&spare2),
            "Q341: NAGI_PB's post-colon discard is NOT a cost, so paying it consumes both spares"
        );
        assert!(
            game.state.player1.hand.cards.contains(&bouquet),
            "Q341: after paying NAGI_PB's post-colon discard, the follow-up tutor must resolve"
        );
    }
}


// ─────────────────────────────────────────────────────────────
// Q343 — an unpayable cost means nothing happens
// ─────────────────────────────────────────────────────────────

/// Q343: 「手札を控え室に置くことができません。そのため、カードを引くことは
/// できません。」
///
/// 大沢瑠璃乃's 登場 cost is 「手札を3枚まで控え室に置いてもよい」.  After the
/// 起動's own cost has taken the only card in hand, there is nothing left to
/// discard, so the ability draws nothing.
#[test]
fn q343_unpayable_hand_cost_means_no_draw() {
    let game = run_kidou(RURINO, 0);

    assert!(
        game.state.player1.hand.cards.is_empty(),
        "Q343: the hand must be empty after the 起動 cost — that is the premise \
         the ruling turns on; hand = {}",
        game.state.player1.hand.cards.len()
    );
}

/// Q343 edge — the waitroom must have grown by exactly the ONE card the 起動's
/// own cost discarded.  A draw would have moved a card out of the deck, and the
/// ruling says the draw does not happen, so any second movement would show up
/// here as a wrong waitroom size.
#[test]
fn q343_the_only_card_moved_is_the_one_the_kidou_discarded() {
    let game = run_kidou(RURINO, 0);

    assert_eq!(
        game.state.player1.waitroom.cards.len(),
        1,
        "Q343: exactly one card — the one the 起動 cost discarded — reaches the \
         waitroom; the 登場 ability itself moves nothing"
    );
}
