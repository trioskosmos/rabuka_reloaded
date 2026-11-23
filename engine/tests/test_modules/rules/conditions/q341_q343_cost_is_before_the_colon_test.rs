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
    game.drain_choices();
    game
}

// ─────────────────────────────────────────────────────────────
// Q341 — 「コスト」 is everything left of the colon
// ─────────────────────────────────────────────────────────────

/// Q341: 「能力内の「:」の前にあたる内容が該当します。」
///
/// Pinned against the parse rather than against prose, because the four rulings
/// below all depend on where the boundary sits: 桂城 泉's wait-and-discard is
/// LEFT of the colon (a cost, so Q345 skips it), while 百生吟子 `pb1-020`'s
/// 「手札を2枚控え室に置いてもよい。そうした場合」 is RIGHT of it (not a cost,
/// so Q346 keeps it optional and keeps the ability resolving).
#[test]
fn q341_the_colon_decides_what_is_a_cost() {
    let db = load_real_database();
    let game = TestGame::new(db);

    let cost_text = |card_no: &str| -> Option<String> {
        let card = game
            .db
            .get_card(game.id(card_no))
            .unwrap_or_else(|| panic!("{card_no} not in cards.json"));
        for ability_ref in &card.abilities {
            let owned;
            let ability = rabuka_engine::resolve_ability!(ability_ref, owned);
            if !ability.has_trigger(rabuka_engine::triggers::TriggerKind::Debut) {
                continue;
            }
            let Some(effect) = ability.effect.as_ref() else {
                continue;
            };
            // The cost lives on the ABILITY, not the effect.
            if let Some(cost) = ability.cost.as_ref() {
                return Some(cost.text.to_string());
            }
            let _ = effect;
            return None;
        }
        panic!("{card_no} must print a 登場 ability");
    };

    // 桂城 泉: 「このメンバーをウェイトにし、手札を1枚控え室に置いてもよい：」
    // — both halves are LEFT of the colon, so both are cost.
    let izumi = cost_text(IZUMI).expect("桂城 泉 must print a 登場 cost");
    assert!(
        izumi.contains("ウェイト") && izumi.contains("手札を1枚控え室に置いてもよい"),
        "Q341: 桂城 泉's cost must be BOTH the self-wait and the hand discard — \
         they sit left of the colon; got {izumi:?}"
    );
    assert!(
        !izumi.contains("デッキの上からカードを5枚見る"),
        "Q341: the deck-top-5 instruction is RIGHT of the colon, so it is \
         effect, not cost; got {izumi:?}"
    );

    // 大沢瑠璃乃: 「手札を3枚まで控え室に置いてもよい：」 — a cost.
    let rurino = cost_text(RURINO).expect("大沢瑠璃乃 must print a 登場 cost");
    assert!(
        rurino.contains("手札を3枚まで控え室に置いてもよい"),
        "Q341: 大沢瑠璃乃's hand discard sits left of the colon, so it is a \
         cost; got {rurino:?}"
    );

    // 百生吟子 pb1-020: 「…手札を2枚控え室に置いてもよい。そうした場合、…」 —
    // NO colon, so there is no cost at all.
    assert!(
        cost_text(NAGI_PB).is_none(),
        "Q341: 百生吟子 pb1-020 prints no 「：」, so its hand discard is NOT a \
         cost — it is an optional instruction inside the effect"
    );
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
