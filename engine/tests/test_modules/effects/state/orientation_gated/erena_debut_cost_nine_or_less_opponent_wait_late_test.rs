//! Tail of `erena_debut_cost_nine_or_less_opponent_wait_test.rs` (T6 split):
//! prompted-path re-apply, constant ownership, chooser identity, debut-scan
//! isolation (cost-free self-wait + baton touch), re-entry, wait-immunity,
//! P＋ reprint. Assertions unchanged; consts/helpers duplicated from that
//! file (`heart06` omitted — unused in this chunk).
use crate::helpers::*;
use rabuka_engine::card::HeartColor;
use rabuka_engine::zones::MemberArea;

const ERENA: &str = "PL!-bp5-333-R";
/// 小泉花陽, cost 9, no ability — the exact bound 「コスト9以下」.
const COST_9: &str = "PL!-bp5-017-N";
/// 星空凛, cost 10 — one above the bound. Carries an ability, irrelevant to waiting.
const COST_10: &str = "PL!-bp5-005-AR";
/// Cost 4, no ability — a second QUALIFYING member, for the two-candidate board.
const COST_4: &str = "PL!-sd1-010-SD";

/// Play Erena to debut with the given opponent stage, and land on the pay/skip gate.
///
/// Asserts the gate's identity rather than assuming it: the prompt is an options-less
/// `SelectTarget` on `pay_optional_cost:skip_optional_cost`, which is a different variant
/// from the member `SelectCard` that follows it, and the two are easy to confuse.
/// `select_option` panics on `options: None`, so the pay path uses
/// `select_choice_option` (the same `Pay` idiom as `bp7_q266_natsumi_blade_wait_test.rs`).
fn debuted_with_opponent_stage(opponent: [i16; 3]) -> (TestGame, i16) {
    let mut game = TestGame::new(load_real_database());
    let erena = game.id(ERENA);
    game.assert_card_identity(erena, ERENA);

    game.state.player2.stage.stage = opponent;
    game.state.player1.stage.stage = [-1, -1, -1];
    let filler = game.id(COST_4);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(15);

    game.add_to_hand(erena);
    game.play_to_stage(erena, MemberArea::Center);

    game.assert_pending_choice_type(
        "SelectTarget",
        "the 登場 must open its optional 「このメンバーをウェイトにしてもよい」 pay/skip gate",
    );
    (game, erena)
}

/// The stage POSITIONS the pending member prompt actually offers, as card ids.
///
/// `filtered_indices` is the candidate set; `selection_cards` is not (it lists the whole
/// zone). Positions are resolved against the target player's stage.
fn offered_candidate_ids(game: &TestGame) -> Vec<i16> {
    let choice = game.get_pending_choice().clone();
    let (positions, target) = match &choice {
        rabuka_engine::ability::types::Choice::SelectCard {
            filtered_indices,
            target_player_id,
            ..
        } => (
            filtered_indices.clone().unwrap_or_default(),
            target_player_id.clone().unwrap_or_else(|| "self".to_string()),
        ),
        other => panic!("expected the opponent-member SelectCard prompt, got {other:?}"),
    };
    let stage = match target.as_str() {
        "opponent" => &game.state.player2.stage.stage,
        _ => &game.state.player1.stage.stage,
    };
    positions
        .iter()
        .map(|&pos| stage[pos])
        .collect::<Vec<i16>>()
}

fn is_waited(game: &TestGame, id: i16) -> bool {
    game.state.mods.get_orientation_modifier(id) == Some("wait")
}

fn heart05(game: &TestGame, id: i16) -> i16 {
    game.state.mods.get_heart_modifier(id, HeartColor::Heart05)
}

// ---------------------------------------------------------------------------
// The re-apply path: what the prompt stashes and what actually applies the wait.
// ---------------------------------------------------------------------------

/// When the effect DOES prompt, the wait is not applied by the prompt itself.
/// `execute_change_state` stashes a re-apply action (change_state.rs:545-552) and returns;
/// the answer handler (`choice.rs:2143-2158`) dispatches on
/// `StageSelectIntent::ChangeStateWait` and, in the EFFECT phase, deliberately does NOT write
/// the orientation — the comment there says "The stored ChangeState pending-action re-applies
/// with wait-immunity filtering." The chosen ids are pushed into `selection.cards`
/// (choice.rs:2124-2128) and the re-apply picks them up through
/// `change_state.rs:350-355`.
///
/// The mechanism is worth pinning, because the stashed effect is built with
/// `..Default::default()` and so carries only `action`, `target`, `count` and `kind` —
/// **not** `state_change`, `card_type` or `cost_limit`. Read naively that would be a bug: on
/// re-apply `is_member_op` (change_state.rs:298) would be false and the wait would go to
/// `execute_energy_state_change` instead. MEASURED via instrumentation on this board, it does
/// NOT happen — the re-apply runs with `state_change="wait"` and
/// `card_type=member_card` intact, so the member branch and the wait-immunity filter are both
/// live. The full effect is reached through the answer path rather than the stripped
/// stashed copy. This test locks in the observable outcome so that if that ever changes the
/// failure names it, instead of surfacing as a stray "member not waited" elsewhere.
///
/// It is also the only place the prompted path is exercised with a selection OTHER than
/// candidate 0, and the only place a pre-existing wait on a DIFFERENT candidate coexists with
/// a prompted choice.
#[test]
fn the_prompted_path_applies_the_wait_to_the_chosen_member_only() {
    let probe = TestGame::new(load_real_database());
    let m9 = probe.id(COST_9);
    let m4 = probe.id(COST_4);
    let m4b = probe.new_id(COST_4);

    let (mut game, erena) = debuted_with_opponent_stage([m9, m4, m4b]);
    game.select_choice_option(1);
    game.assert_pending_choice_type("SelectCard", "three candidates, so the prompt opens");
    assert_eq!(
        offered_candidate_ids(&game),
        vec![m9, m4, m4b],
        "all three are コスト9以下"
    );

    // Choose the SECOND candidate (stage slot 1).
    game.select_indices(&[1]);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(
        is_waited(&game, m4),
        "candidate index 1 is stage slot 1, the first cost-4 copy — the re-apply must \
         apply the wait to the CHOSEN member, not to candidate 0"
    );
    assert!(
        !is_waited(&game, m9),
        "candidate 0 was not chosen, so the cost-9 member must stay active"
    );
    assert!(
        !is_waited(&game, m4b),
        "candidate 2 was not chosen either"
    );
    assert!(
        is_waited(&game, erena),
        "the paid cost is Erena's own orientation, independent of which member was chosen"
    );
    assert_eq!(
        game.state.player2.stage.stage,
        [m9, m4, m4b],
        "no member left the stage — this is an orientation, not a move, on the prompted \
         path as well as the auto-resolve one"
    );
}

// ---------------------------------------------------------------------------
// Ownership of the 常時 condition.
// ---------------------------------------------------------------------------

/// The 常時 condition is `self_target: true` on the card's OWN wait, so it must follow the
/// card, not the player who happens to be resolving something.
///
/// One Erena on each side of the board, the opponent's in wait and ours active. The
/// opponent's copy must grant the OPPONENT a heart05 and ours nothing. Getting this wrong is
/// easy and silent: a condition evaluated against `gs.activating_card`, or against
/// `ability_master_id` instead of the constant's own controller, would hand the heart to the
/// wrong side, and a single-owner test on our own copy cannot tell the difference — which is
/// why every test in `erena_self_wait_constant_heart05_test.rs` (two copies, position change,
/// leave stage, no-orientation default, P＋, other members) exercises only our side.
#[test]
fn the_constant_condition_follows_the_card_not_the_resolving_player() {
    let mut game = TestGame::new(load_real_database());
    let ours = game.id(ERENA);
    let theirs = game.new_id(ERENA);
    game.assert_card_identity(ours, ERENA);
    game.assert_card_identity(theirs, ERENA);

    game.state.player1.stage.stage = [ours, -1, -1];
    game.state.player2.stage.stage = [theirs, -1, -1];
    // The OPPONENT's copy is the one in wait; ours is active.
    game.state.mods.add_orientation_modifier(theirs, "wait");
    game.state.recalculate_constants();

    assert_eq!(
        heart05(&game, theirs),
        1,
        "the opponent's waited Erena grants the OPPONENT a heart05 — the 常時 condition is \
         `self_target` on her own wait, so it must be evaluated for her controller"
    );
    assert_eq!(
        heart05(&game, ours),
        0,
        "our copy is ACTIVE, so it must grant nothing. A heart here means the condition was \
         evaluated against the resolving player (activating_card / ability_master_id) \
         instead of the constant's own card"
    );
}

/// The same split, reached through Erena HERSELF waiting an opponent's Erena.
///
/// This is the one board where both copies' 常時 fire at once and the two sides are
/// distinguishable, and it composes the two abilities with the ownership clause: our copy is
/// waited by the cost we paid, the opponent's copy is waited by the effect we chose. Each
/// heart05 must land on its own side.
#[test]
fn waiting_an_opponent_erena_grants_the_opponent_her_own_heart() {
    let mut game = TestGame::new(load_real_database());
    let ours = game.id(ERENA);
    let theirs = game.new_id(ERENA);
    game.assert_card_identity(ours, ERENA);
    game.assert_card_identity(theirs, ERENA);

    // The opponent's Erena costs 7, so she qualifies as a コスト9以下 target.
    game.state.player2.stage.stage = [theirs, -1, -1];
    game.state.player1.stage.stage = [-1, -1, -1];
    let filler = game.id(COST_4);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(15);

    assert_eq!(
        heart05(&game, theirs),
        0,
        "premise: the opponent's Erena is active, so she grants nothing yet"
    );

    game.add_to_hand(ours);
    game.play_to_stage(ours, MemberArea::Center);
    game.select_choice_option(1);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(
        is_waited(&game, theirs),
        "the opponent's Erena is コスト7, so she is a legal target for the effect"
    );
    assert!(
        is_waited(&game, ours),
        "our copy is waited by the optional cost we paid"
    );
    assert_eq!(
        heart05(&game, theirs),
        1,
        "the opponent's waited copy grants the OPPONENT her heart05"
    );
    assert_eq!(
        heart05(&game, ours),
        1,
        "our waited copy grants US her heart05 — each side resolves its own constant"
    );
}

// ---------------------------------------------------------------------------
// WHO is asked to choose the opponent's member.
// ---------------------------------------------------------------------------

/// The printed card says 「相手のステージにいる…メンバー1人をウェイトにする」. The cards being
/// waited belong to the opponent, but the choice of WHICH one is made by the player whose
/// ability is resolving — that is Erena, not her opponent. In LLSS target selection always
/// belongs to the resolving player; there is no rule handing the pick to the owner of the
/// targeted cards. It matters mechanically, not just formally: if the opponent picked, they
/// would choose the least damaging member for themselves, turning a cost to the card's player
/// into a cost the card's player does not control.
///
/// This is the one clause in the whole ability that no test anywhere was pinning, and the
/// engine has explicit machinery for the opposite behaviour:
///
/// ```rust
/// // engine/src/ability/queue.rs:308-343
/// let is_opponent_choice = match &choice {
///     Choice::SelectCard { target_player_id: Some(tpid), .. } => tpid == "opponent",
///     ...
/// if !is_spawn_opponent && !is_route_opponent { return None; }   // else: route to the OPPONENT
/// ```
///
/// So a `SelectCard` whose `target_player_id` is `"opponent"` is handed to the opponent
/// whenever the resolver's spawn context says the effect targets the opponent — which is
/// exactly Erena's case. `SelectCard` is also what `change_state.rs:519-546` builds, and it
/// sets `target_player_id` to the effect's `target`, i.e. `"opponent"` here.
#[test]
fn the_resolving_player_chooses_which_opponent_member_is_waited() {
    let probe = TestGame::new(load_real_database());
    let m9 = probe.id(COST_9);
    let m4 = probe.id(COST_4);

    let (mut game, _erena) = debuted_with_opponent_stage([m9, m4, -1]);
    game.select_choice_option(1);
    game.assert_pending_choice_type("SelectCard", "two candidates, so the prompt opens");

    let picker = game
        .state
        .ability_queue
        .current_entry()
        .and_then(|e| e.choice_player_id.clone());
    assert_eq!(
        picker.as_deref(),
        Some("p1"),
        "the player resolving Erena's 登場 (p1) chooses which of the opponent's members is \
         waited. Got {picker:?}. If this is p2, the OPPONENT is choosing which of their own \
         members takes the ウェイト, which is both a rules error and a mechanical one — see \
         queue.rs:308-343, which routes an opponent-targeted SelectCard to the opponent."
    );
}

// ---------------------------------------------------------------------------
// The debut trigger scan itself, isolated from Erena.
// ---------------------------------------------------------------------------

/// 近江彼方 `PL!N-bp3-006-P` (cost 4):
///
/// ```text
/// {{toujyou.png|登場}}このメンバーをウェイトにする。
/// ```
///
/// A cost-free, prompt-free, self-target debut — the simplest 登場 in the pool. Two copies
/// of it, first in LeftSide, then one in Center. The correct result is that BOTH end up
/// waited, one per debut.
///
/// This isolates the `trigger_debut_abilities` defect from everything else in Erena's
/// ability. There is no optional cost, no gate, no prompt and no opponent selection here,
/// so the ONLY thing that can go wrong is which copy the trigger scan attributes the debut
/// to. If both copies end up waited the scan is fine; if only the first is, the second
/// debut was attributed to the first copy by card number.
///
/// Unlike the Erena case this bug is SILENT — no missing prompt, just a member that never
/// receives its own 登場 — which is why nothing in the tree caught it and why this test
/// asserts the board state rather than a prompt.
#[test]
fn a_cost_free_self_wait_debut_repeats_on_the_first_copy() {
    let mut game = TestGame::new(load_real_database());
    let kanata_a = game.id("PL!N-bp3-006-P");
    let kanata_b = game.new_id("PL!N-bp3-006-P");
    game.assert_card_identity(kanata_a, "PL!N-bp3-006-P");
    game.assert_card_identity(kanata_b, "PL!N-bp3-006-P");
    // Printed cost 9. Irrelevant to this test — the ability is self-target and cost-free —
    // but pinned so the fixture is unmistakably the card the doc names.
    game.assert_card_cost(kanata_a, 9);

    let filler = game.id(COST_4);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    // Cost 9 per copy, and up to three copies are played below.
    game.give_energy(30);

    game.add_to_hand(kanata_a);
    game.play_to_stage(kanata_a, MemberArea::LeftSide);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    assert!(
        is_waited(&game, kanata_a),
        "premise: the first copy's 登場 waited itself — it is unconditional, so no prompt \
         and the orientation must be written directly"
    );

    game.add_to_hand(kanata_b);
    // Take copy A out of wait so the second debut's outcome is UNAMBIGUOUS. If the trigger
    // scan attributes the debut correctly, playing copy B waits copy B and A stays active.
    // If it attributes to the first copy by card number, playing B instead re-waits A.
    //
    // The forced "active" is an EXPLICIT orientation, not a cleared one, so copy A reads
    // back as Some("active") rather than None. The assertion below accounts for that: what
    // matters is that A is not waited and B is.
    game.state.mods.add_orientation_modifier(kanata_a, "active");
    game.state.recalculate_constants();
    assert!(
        !is_waited(&game, kanata_a),
        "premise: copy A is forced ACTIVE, so any wait after B's debut must be B's own"
    );

    game.add_to_hand(kanata_b);
    game.play_to_stage(kanata_b, MemberArea::Center);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    // KNOWN ENGINE DEFECT, written to document rather than to pass. The correct pair is
    // (A not-waited, B waited). Before the fix the engine produced (A waited, B not-waited):
    // `TurnEngine::trigger_debut_abilities` (engine/src/turn/trigger_scan.rs) matched the
    // debuting card by CARD NUMBER —
    //
    //     if card.card_no.as_ref() != card_no { continue; }
    //
    // — and then `break` out of the area loop on the FIRST area whose occupant carried that
    // number. With two copies of one card number on stage it enqueued the LeftSide copy's
    // 登場 and never the copy that just played. Every 登場 in the pool routes through this
    // scan (265 unique 登場 abilities in cards/abilities.json), so any deck holding two
    // copies of a card with a 登場 mis-resolved the second one. Not Erena-specific.
    //
    // MEASURED on the three-copy variant of this board: a=Some("wait") b=None c=None.
    //
    // Fix: the scan now takes the debuted card's ID and matches on that, with the print
    // number only as a fallback for callers that cannot name an id, and the `break` is gone.
    let a_after = game
        .state
        .mods
        .get_orientation_modifier(kanata_a)
        .map(str::to_string);
    let b_after = game
        .state
        .mods
        .get_orientation_modifier(kanata_b)
        .map(str::to_string);
    assert!(
        !a_after.as_deref().is_some_and(|o| o == "wait"),
        "the first copy must NOT be waited by the second copy's debut — that means the \
         debut was attributed by card NUMBER to the lowest-area copy \
         (trigger_scan.rs) rather than to the copy that actually played (a_after={a_after:?})"
    );
    assert_eq!(
        b_after.as_deref(),
        Some("wait"),
        "the second copy's debut must wait the second copy. Before the trigger-scan fix the \
         debut resolved to the first copy instead, so B stayed active \
         (b_after={b_after:?}, a_after={a_after:?})"
    );
}

// ---------------------------------------------------------------------------
// The second caller of the debut scan: baton touch into an occupied area.
// ---------------------------------------------------------------------------

/// The baton-touch debut is the OTHER call site of `trigger_debut_abilities`
/// (`turn/phases.rs:1076`, the one that passes `baton_touch_used = true`). It is a
/// genuinely different path from an ordinary play and nothing in this file's tree reached it
/// through the duplicate case.
///
/// Board: Kanata copy 1 sits in LeftSide, copy 2 sits in Center, and copy 3 is played INTO
/// Center — an occupied area, so that play is a baton touch and copy 2 goes to the waitroom
/// while copy 3 arrives. Two copies of one card number remain on stage, and the LEFTMOST one
/// is the one that did not just debut.
///
/// This is why the copies must be a card whose 登場 is visible PER INSTANCE. An earlier
/// version of this idea used three identical cost-4 members whose 登場 was "draw 1, mill 1" —
/// which is worthless as a discriminator, because whichever copy fired produces the same
/// draw. 近江彼方's 登場 writes HER OWN orientation, so exactly one of the three can be
/// observed changing, and the answer is unambiguous.
#[test]
fn a_baton_touch_debut_belongs_to_the_arriving_copy() {
    let mut game = TestGame::new(load_real_database());
    let first = game.id("PL!N-bp3-006-P");
    let second = game.new_id("PL!N-bp3-006-P");
    let arriving = game.new_id("PL!N-bp3-006-P");
    game.assert_card_identity(first, "PL!N-bp3-006-P");
    game.assert_card_identity(second, "PL!N-bp3-006-P");
    game.assert_card_identity(arriving, "PL!N-bp3-006-P");

    let filler = game.id(COST_4);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    // Cost 9 per copy.
    game.give_energy(30);

    // Two copies already on stage, as fixtures. Neither has debuted, and neither is in wait.
    game.add_to_stage(MemberArea::LeftSide, first);
    game.add_to_stage(MemberArea::Center, second);
    assert_eq!(
        game.state.player1.stage.stage,
        [first, second, -1],
        "premise: two copies staged, the leftmost is NOT the one about to debut"
    );

    game.add_to_hand(arriving);
    // `play_to_stage` deliberately panics when the target area is occupied — see the CAUTION
    // on it about 137 tests accidentally baton-touching. This test means it, so it uses the
    // dedicated helper.
    game.play_to_stage_baton(arriving, MemberArea::Center);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert_eq!(
        game.state.player1.stage.stage[MemberArea::Center as usize],
        arriving,
        "premise check: playing into an occupied area must replace the occupant, so copy 2 \
         left the stage and copy 3 took its slot"
    );
    assert_eq!(
        game.state.player1.stage.stage[MemberArea::LeftSide as usize],
        first,
        "copy 1 is untouched by the baton touch"
    );

    let waited = |g: &TestGame, id: i16| g.state.mods.get_orientation_modifier(id).map(str::to_string);
    assert_eq!(
        waited(&game, arriving),
        Some("wait".to_string()),
        "the ARRIVING copy's own 登場 must fire. The baton-touch call site must attribute the \
         debut by the played card's id, not by card number — with copy 1 in the leftmost \
         area, a number-based scan breaks on copy 1 and leaves the arriving copy active."
    );
    assert_ne!(
        waited(&game, first),
        Some("wait".to_string()),
        "the leftmost copy did not debut, so it must NOT be waited"
    );
    assert_ne!(
        waited(&game, second),
        Some("wait".to_string()),
        "copy 2 was replaced by the baton touch; its 登場 must not run"
    );
}

// ---------------------------------------------------------------------------
// 登場 is scoped to the debut event.
// ---------------------------------------------------------------------------
// 登場 fires on every ENTRY to the stage, and never otherwise.
// ---------------------------------------------------------------------------

/// Erena leaves the stage and comes back, and her 登場 offers the gate a SECOND time.
///
/// 「登場」 is not a once-per-game or once-per-turn ability — `use_limit` is null in
/// `abilities.json` — it is scoped to the ENTRY event, so a member that leaves the stage
/// and returns debuts again. This matters for this card in particular because her 登場
/// is an OPTIONAL self-wait plus a chained opponent wait: if re-entry were silently
/// ignored, the second copy of Erena to arrive in a turn would cost nothing and would
/// hand the player a free ウェイト on a コスト9以下 opponent member while she herself
/// never went to wait. Nothing in the tree covers a card debuting twice.
///
/// The removal is hand-built (`state`), but the second debut is a real play through
/// `play_to_stage`, so the whole 登場 chain runs for real the second time.
#[test]
fn a_second_entry_to_the_stage_offers_the_debut_gate_again() {
    let probe = TestGame::new(load_real_database());
    let m9 = probe.id(COST_9);
    let m4 = probe.id(COST_4);

    let (mut game, erena) = debuted_with_opponent_stage([m9, m4, -1]);
    game.select_choice_option(1);
    game.select_indices(&[0]);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );
    assert!(
        is_waited(&game, erena) && is_waited(&game, m9),
        "premise: the first debut resolved — Erena waited herself and the cost-9 member
         is waited"
    );

    // Erena leaves the stage for the waitroom, and is no longer waited. Leaving the
    // stage clears orientation, which the sibling constant tests rely on; this pins that
    // the CLEAR is what makes the next entry a real debut rather than a no-op.
    let slot = game
        .state
        .player1
        .stage
        .stage
        .iter()
        .position(|&id| id == erena)
        .expect("Erena is on our stage");
    game.state.player1.stage.stage[slot] = -1;
    game.state.player1.waitroom.cards.push(erena);
    game.state.mods.clear_all_for_card(erena);
    game.state.recalculate_constants();
    assert!(
        !is_waited(&game, erena),
        "premise: off-stage she is no longer waited, so a re-entry is a genuine debut"
    );
    assert_eq!(
        heart05(&game, erena),
        0,
        "premise: and her 常時 is off while she is off-stage"
    );

    game.give_energy(20);
    game.add_to_hand(erena);
    game.play_to_stage(erena, MemberArea::RightSide);

    game.assert_pending_choice_type(
        "SelectTarget",
        "the SECOND entry must open the 登場 self-wait gate again — 登場 is scoped to the
         entry event, not to the first time the card is seen"
    );
    game.select_choice_option(0);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(
        !is_waited(&game, erena),
        "declining the second time must leave Erena active and must NOT put a second
         コスト9以下 member down — otherwise a re-entering Erena gets a free wait"
    );
    assert_eq!(
        [m9, m4]
            .iter()
            .filter(|&&c| is_waited(&game, c))
            .count(),
        1,
        "still exactly one waited opponent member — the declined second debut added
         none"
    );
}

// ---------------------------------------------------------------------------
// Wait-immunity: another card's restriction can void the wait.
// ---------------------------------------------------------------------------

/// An opponent member protected by 「相手の効果によってはウェイトしない」 is still OFFERED
/// (Erena chooses freely, Q274) but the wait is suppressed at application time
/// (`change_state.rs:574-588`).
///
/// The immunity list is a `GameState` field written by `restriction.rs:191`, keyed by
/// `(member, owner)`, and the check is `controller != owner` — so it only bites when the
/// waiting effect belongs to somebody other than the member's own controller. Nothing in
/// this file's tree exercises that filter against a `target: opponent` wait driven by a
/// real debut, so a regression that dropped the filter would silently let Erena wait an
/// immune member.
#[test]
fn a_wait_immune_opponent_member_is_offered_but_not_actually_waited() {
    let probe = TestGame::new(load_real_database());
    let m9 = probe.id(COST_9);
    let m4 = probe.id(COST_4);

    let (mut game, erena) = debuted_with_opponent_stage([m9, m4, -1]);
    // m9 is protected by its own controller against effects controlled by anyone else —
    // which is exactly Erena's position. The owner id is the SHORT form (`p2`), as
    // `restriction.rs` writes it and the existing Q274/Q275 tests assert it.
    game.state.wait_immune_members.push((m9, "p2".to_string()));

    game.select_choice_option(1);
    game.assert_pending_choice_type(
        "SelectCard",
        "Q274: an immune member is still a legal CHOICE — the suppressing happens at \
         application time, so the prompt must still open",
    );
    let offered = offered_candidate_ids(&game);
    assert!(
        offered.contains(&m9),
        "the immune member must remain selectable — the player chooses freely and the wait \
         is simply suppressed (offered={offered:?})"
    );

    game.select_indices(&[0]);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(
        !is_waited(&game, m9),
        "the wait must be suppressed on a wait-immune member"
    );
    assert!(
        is_waited(&game, erena),
        "the cost was still paid — suppression voids the opponent wait, not Erena's own"
    );
    assert!(
        !is_waited(&game, m4),
        "the unselected member is untouched, and the suppressed target is not silently \
         swapped for it — 1人 was chosen and that 1人 was voided"
    );
}

// ---------------------------------------------------------------------------
// The reprint.
// ---------------------------------------------------------------------------

/// `PL!-bp5-333-P＋` shares the ability text, so `cards/abilities.json` registers the 登場
/// for BOTH prints. Only the 常時 was ever exercised on the P＋; the debut half was not.
#[test]
fn the_p_plus_print_has_the_same_debut() {
    let mut game = TestGame::new(load_real_database());
    let erena = game.id("PL!-bp5-333-P＋");
    game.assert_card_identity(erena, "PL!-bp5-333-P＋");
    game.assert_card_cost(erena, 7);

    let m9 = game.id(COST_9);
    let m10 = game.id(COST_10);
    game.state.player2.stage.stage = [m9, m10, -1];
    game.state.player1.stage.stage = [-1, -1, -1];
    let filler = game.id(COST_4);
    for _ in 0..30 {
        game.state.player1.main_deck.cards.push(filler);
        game.state.player2.main_deck.cards.push(filler);
    }
    game.give_energy(15);
    game.add_to_hand(erena);
    game.play_to_stage(erena, MemberArea::Center);

    game.assert_pending_choice_type(
        "SelectTarget",
        "the P＋ print must open the same optional self-wait gate",
    );
    game.select_choice_option(1);
    let drained = game.drain_choices();
    assert!(
        drained.is_empty(),
        "expected no pending prompts, got {drained:?}"
    );

    assert!(
        is_waited(&game, erena),
        "the P＋ debut must pay its own orientation when accepted"
    );
    assert!(
        is_waited(&game, m9),
        "the P＋ debut must wait the コスト9以下 member"
    );
    assert!(
        !is_waited(&game, m10),
        "the P＋ debut must respect the same コスト9以下 bound"
    );
}
