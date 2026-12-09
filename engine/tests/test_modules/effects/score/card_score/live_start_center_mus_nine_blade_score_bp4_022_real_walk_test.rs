//! `PL!-bp4-022-L` No brand girls ab#0 (ライブ開始時), driven through a REAL
//! live-start phase walk:
//!
//!   自分のセンターエリアにブレードを9つ以上持つ『μ's』のメンバーがいる場合、
//!   このカードのスコアを＋２する。
//!
//! The baseline listed idx 284 as covered-but-undriven: existing tests reach a
//! similar condition by calling `trigger_auto_ability` directly, never showing
//! that the live-start window hands this arm over from a real performance.
//!
//! Load-bearing clauses pinned here:
//!   * blade >= 9 — the inclusive boundary grants +2, blade 8 grants nothing;
//!   * センターエリア — the same 9-blade μ's member in a side slot grants nothing;
//!   * 『μ's』 — an equally high-blade 虹ヶ咲 member in center grants nothing;
//!   * the bonus is on THIS LIVE card's score, resolved from a real live start.
//!
//! @covers PL!-bp4-022 trigger = ライブ開始時
use crate::helpers::*;

const LIVE: &str = "PL!-bp4-022-L"; // No brand girls, score 7
const MUS: &str = "PL!-bp6-018-N"; // 矢澤にこ, μ's, ability-free, base blade 4
const LIELLA: &str = "PL!SP-sd1-004-SD"; // 平安名すみれ, Liella!
const FILLER: &str = "PL!-sd1-010-SD"; // ability-free μ's member

struct Walk {
    game: TestGame,
    live: i16,
}

/// Stage `center_card` in the center (or `side` when asked), set No brand girls
/// as the live, and walk Main → LiveCardSetP1 → FirstAttackerPerformance.
///
/// Need hearts are irrelevant for a ライブ開始時 score bonus — the card need not
/// succeed, only be performed.
fn walk_live_start(center_card: &str, in_center: bool, blade_mod: i16) -> Walk {
    let db = load_real_database();
    let mut game = TestGame::new(db);

    let filler = game.id(FILLER);
    for _ in 0..20 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.state.player2.hand.cards.push(filler);

    let member = game.new_id(center_card);
    // Base blade 4 + modifier = the tested blade total.
    game.state.mods.add_blade_modifier(member, blade_mod);
    game.state.player1.stage.stage = if in_center {
        [-1, member, -1]
    } else {
        [member, -1, -1]
    };

    let live = game.id(LIVE);
    game.assert_card_identity(live, LIVE);
    game.add_to_hand(live);
    for _ in 0..5 {
        game.pass();
    }
    game.set_live_card(live);
    game.state.player1.main_deck.cards.truncate(6);
    game.pass();
    game.pass();
    // The live-start scan enqueues the score arm at phase entry; process the
    // queue so its modifier is applied before we inspect the score.
    let pid = game.state.player1.id.clone();
    game.state.process_pending_auto_abilities(&pid);
    game.drain_auto_ability_choices();

    Walk { game, live }
}

fn score_bonus(game: &TestGame, live: i16) -> i16 {
    game.state.mods.get_score_modifier(live)
}

/// A center μ's member with exactly 9 blades grants +2 at the real live start.
#[test]
fn center_mus_nine_blade_grants_plus_two_at_real_live_start() {
    let w = walk_live_start(MUS, true, 5);
    let member = w.game.state.player1.stage.stage[1];
    w.game.assert_card_in_group(member, "μ's", "fixture: center member is μ's");
    assert_eq!(
        score_bonus(&w.game, w.live),
        2,
        "ブレードを9つ以上 — the inclusive boundary grants THIS live +2"
    );
}

/// Blade 8 is one short — no bonus.
#[test]
fn center_mus_eight_blade_grants_nothing() {
    let w = walk_live_start(MUS, true, 4); // base 4 + 4 = 8, one short of the gate
    assert_eq!(
        score_bonus(&w.game, w.live),
        0,
        "9つ以上 — 8 blades fails the gate"
    );
}

/// The high-blade μ's member in a SIDE slot grants nothing.
#[test]
fn side_slot_mus_grants_nothing() {
    let w = walk_live_start(MUS, false, 5);
    let member = w.game.state.player1.stage.stage[0];
    assert_eq!(
        score_bonus(&w.game, w.live),
        0,
        "センターエリア — a side-slot member does not qualify"
    );
}

/// A high-blade member of another group in center grants nothing.
#[test]
fn center_non_mus_member_grants_nothing() {
    let mut w = walk_live_start(LIELLA, true, 12); // lift to >= 9 total BEFORE the walk
    let member = w.game.state.player1.stage.stage[1];
    w.game.assert_card_in_group(member, "Liella!", "fixture: not a μ's member");
    assert_eq!(
        score_bonus(&w.game, w.live),
        0,
        "『μ's』 — a Liella! member, however high its blade, does not qualify"
    );
}
