//! Shared scaffolding for the strategy bot generations (v1–v5).
//!
//! Decision logic lives in `strategy*.rs`; this module only holds plumbing
//! every generation used to duplicate: per-color heart accounting, rule
//! satisfaction checks, legal-action filtering, and the live-set / mulligan
//! select-deselect-confirm emission chains.
//!
//! Fallback policy: every generation used to end its emission chain with
//! `.expect("live set actions non-empty")` (and the mulligan equivalent).
//! An empty legal-action list is an engine edge case, not a bot decision —
//! instead of panicking we now `log::warn!` and return a synthetic skip/pass
//! action so the caller's `execute_action` reports the illegal move without
//! aborting the process. For all inputs where the old code did not panic,
//! decisions are byte-for-byte unchanged.

use crate::card::{CardDatabase, HeartColor, HeartMap};
use crate::game_setup::{Action, ActionType};
use crate::game_state::GameState;
use crate::player::Player;

/// Per-color heart accumulator. Index space matches `HeartColor` variant
/// order (Heart00..Heart06, BAll, Draw, Score, All).
///
/// `i16`, not `i32`: **44 bytes → 22**. A per-colour heart total, summed over
/// a stage of at most 3 members or a multi-turn supply ladder, never needs 32
/// bits — and `Acc` is carried by value in `LiveCandidate`, `HandContext`
/// (`board` + `best_need: Option<Acc>`), `Forward.hearts`, and several `Vec`s`,
/// so every holder halves.
///
/// It was `[i32; 11]` — and defined in FOUR other places besides this one
/// (`strategy_v2`, `strategy_v3`, `strategy_v4`, `bin/calibrate`), each with
/// its own byte-identical copy of `acc_slot` and `acc_add`. Those four now
/// import from here, which is what makes the narrowing a one-line edit instead
/// of five, and removes four copies that could drift from this one.
pub type Acc = [i16; 11];

/// An 8-bucket heart pool: indices 0..=6 are Heart01..06, 7 is the ALL
/// wildcard.
///
/// `i16`, not `i32`: **32 bytes → 16.** A pool entry is a per-colour heart
/// total, and the hottest container of these is `sample_pools`, which builds
/// `SAMPLES` (256) of them per live-candidate set — so at `i32` that one
/// vector is 8 KB of heap and at `i16` it is 4 KB, halved again for the
/// `Vec`s of categories that hold them.
///
/// The bound is generous: a pool sums at most `blades` (≤ 30) yell-revealed
/// cards' blade-hearts into each colour, each card contributing single digits,
/// so a per-colour total is well inside 127 even in the worst case. `i8` would
/// not be, which is why this is `i16`.
///
/// The engine's own counterpart — `turn::live::process_yell_revealed_card_icons`
/// — takes `&mut [u8; 8]`. This is where that `u8` array gets widened for
/// sampling, and the width is now named in one place rather than spelled
/// `[i32; 8]` at a dozen call sites that could each drift.
pub type Pool = [i16; 8];

/// Slot in the bot's 11-wide `Acc` heart space.
///
/// A DIFFERENT index space from `HeartColor::index()` (the engine's 8-bucket
/// `[u8; 8]` arrays): this one keeps BAll(7)/Draw(8)/Score(9)/All(10) apart and
/// folds Orange into the grey bucket. It is a REFINEMENT of the engine index -
/// `heart_project(acc_slot(c)) == c.index()` for every variant with an Acc
/// slot (Orange has none; it is folded here) - pinned by
/// `unit_tests::heart_index_spaces_tests`. The two meet in
/// `v8_model::feasible(pool, need)`, where `pool` is built with `index()`
/// (`board_pool`) and `need` with this function (`life_need`), so the
/// projection must agree.
pub fn acc_slot(c: HeartColor) -> usize {
    match c {
        HeartColor::Heart00 => 0,
        HeartColor::Heart01 => 1,
        HeartColor::Heart02 => 2,
        HeartColor::Heart03 => 3,
        HeartColor::Heart04 => 4,
        HeartColor::Heart05 => 5,
        HeartColor::Heart06 => 6,
        HeartColor::BAll => 7,
        HeartColor::Draw => 8,
        HeartColor::Score => 9,
        HeartColor::All => 10,
        // ver.1.09 rule 2.1.1.1: 橙 is a seventh heart COLOUR, so an orange
        // heart is still a heart icon under 8.3.15/2.11.3. Rule 2.1.1.4 says
        // it can never be chosen and no 必要ハート note ever requires it, so
        // it can only ever land in the "total / colourless" bucket (2.11.3
        // bullet 2) — never a specific colour and never a wildcard. Folding it
        // into index 0 is exactly that: `requirements_met` counts index 0 as
        // leftover hearts but never lets it cover a Heart01-06 deficit.
        HeartColor::Orange => 0,
    }
}

pub fn acc_add(acc: &mut Acc, hearts: &HeartMap) {
    for (c, v) in hearts.iter() {
        acc[acc_slot(*c)] = acc[acc_slot(*c)].saturating_add(i16::from(*v));
    }
}

/// Project an `Acc` slot back onto the engine's 8-bucket heart index.
///
/// The inverse of [`acc_slot`] cannot exist in general - the engine bucket
/// space folds BAll/Draw/Score together - which is exactly why the two spaces
/// are named separately. This is the documented conversion:
/// `heart_project(acc_slot(c)) == c.index()` for every `HeartColor` except
/// Orange, which has no Acc slot (it is folded in `acc_slot`).
pub fn heart_project(slot: usize) -> usize {
    match slot {
        0..=6 => slot,
        // BAll / Draw / Score: all live in the engine's colourless bucket.
        7 | 8 | 9 => 0,
        // All: the engine's wildcard bucket.
        10 => 7,
        _ => 0,
    }
}

/// Sum of stage members' base hearts (all members; wait state only affects
/// blades per Q133).
pub fn stage_base_hearts(p: &Player, db: &CardDatabase) -> Acc {
    let mut acc = [0i16; 11];
    for &cid in p.stage.stage.iter() {
        if cid < 0 {
            continue;
        }
        if let Some(card) = db.get_card(cid) {
            if let Some(bh) = &card.base_heart {
                acc_add(&mut acc, &bh.hearts);
            }
        }
    }
    acc
}

/// Rule-faithful satisfaction check.
/// - Specific colors (Heart01-06) must be met exactly; `All` supply and
///   `BAll` blade-hearts are wildcards for specific colors.
/// - `Heart00` requirement is the "any color" total bucket (rule 2.1.1.2 /
///   2.11.3): filled by colorless hearts and any leftover hearts.
/// - Draw/Score icons are not heart requirements.
pub fn requirements_met(have: &Acc, need: &Acc) -> bool {
    let mut wildcard = have[10].saturating_add(have[7]); // All + BAll
    let mut specific_surplus = 0i16;
    for c in 1..=6 {
        let deficit = need[c] - have[c];
        if deficit > 0 {
            wildcard -= deficit;
            if wildcard < 0 {
                return false;
            }
        } else {
            specific_surplus += -deficit;
        }
    }
    // Heart00 bucket: colorless hearts, plus any leftover specific/wild hearts.
    let leftover = specific_surplus + wildcard.max(0) + have[0];
    leftover >= need[0]
}

/// Narrow a wide `i32` heart term to an [`Acc`] element.
///
/// Same clamping contract as `core::constants::score_to_i32`, one level down:
/// per-colour heart terms are single-digit units in every reachable state, and
/// clamping beats a wrapping `as` cast if one ever is not. Used by the call
/// sites that compute a term in `i32` (f64 truncation, summed modifiers) and
/// then fold it into an `i16` accumulator.
#[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
#[inline]
pub fn narrow_hearts(v: i32) -> i16 {
    v.clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

/// Graceful replacement for the old `.expect("… actions non-empty")`.
pub(crate) fn empty_action_fallback(context: &str, fallback_type: ActionType) -> Action {
    log::warn!(
        "bot strategy: no legal actions available at {}; returning {:?} fallback",
        context,
        fallback_type
    );
    Action {
        description: format!("fallback ({})", context),
        description_ja: None,
        action_type: fallback_type,
        parameters: None,
        selected: None,
    }
}

/// Find the toggle action selecting/deselecting a hand-indexed card during
/// Live Card Set.
pub fn find_live_select(
    actions: &[Action],
    hand_index: usize,
    want_selected: bool,
) -> Option<Action> {
    actions
        .iter()
        .find(|a| {
            a.action_type == ActionType::SelectLiveCard
                && a.selected == Some(want_selected)
                && a.parameters.as_ref().and_then(|p| p.card_index) == Some(hand_index)
        })
        .cloned()
}

/// Find the toggle action selecting/deselecting a hand-indexed card during
/// Mulligan.
pub fn find_mulligan_select(
    actions: &[Action],
    hand_index: usize,
    want_selected: bool,
) -> Option<Action> {
    actions
        .iter()
        .find(|a| {
            a.action_type == ActionType::SelectMulligan
                && a.selected == Some(want_selected)
                && a.parameters.as_ref().and_then(|p| p.card_index) == Some(hand_index)
        })
        .cloned()
}

pub fn live_selected_indices(gs: &GameState) -> Vec<usize> {
    gs.live_card_selected_indices
        .iter()
        .map(|&i| i as usize)
        .collect()
}

pub fn mulligan_selected_indices(gs: &GameState) -> Vec<usize> {
    gs.mulligan_selected_indices
        .iter()
        .map(|&i| i as usize)
        .collect()
}

/// Confirm-or-first terminal step of a Live Card Set emission chain.
pub fn confirm_live_set(actions: &[Action]) -> Action {
    actions
        .iter()
        .find(|a| a.action_type == ActionType::ConfirmLiveCardSet)
        .or_else(|| actions.first())
        .cloned()
        .unwrap_or_else(|| empty_action_fallback("live set", ActionType::Pass))
}

/// Emit ONE live-set action toward `desired`: select the first desired-but-
/// unselected card, else deselect any selected-but-not-desired card, else
/// confirm. Stable across calls within a phase.
pub fn emit_live_set(gs: &GameState, actions: &[Action], desired: &[usize]) -> Action {
    let selected = live_selected_indices(gs);
    for &hi in desired {
        if !selected.contains(&hi) {
            if let Some(a) = find_live_select(actions, hi, false) {
                return a;
            }
        }
    }
    for &hi in &selected {
        if !desired.contains(&hi) {
            if let Some(a) = find_live_select(actions, hi, true) {
                return a.clone();
            }
        }
    }
    confirm_live_set(actions)
}

/// Emit ONE mulligan action toward `discard`: select the first discard-but-
/// unselected card, else deselect any selected-but-not-discarded card, else
/// confirm/skip.
pub fn emit_mulligan(gs: &GameState, actions: &[Action], discard: &[usize]) -> Action {
    let selected = mulligan_selected_indices(gs);
    for &hi in discard {
        if !selected.contains(&hi) {
            if let Some(a) = find_mulligan_select(actions, hi, false) {
                return a;
            }
        }
    }
    for &hi in &selected {
        if !discard.contains(&hi) {
            if let Some(a) = find_mulligan_select(actions, hi, true) {
                return a.clone();
            }
        }
    }
    actions
        .iter()
        .find(|a| {
            matches!(
                a.action_type,
                ActionType::ConfirmMulligan | ActionType::SkipMulligan
            )
        })
        .or_else(|| actions.first())
        .cloned()
        .unwrap_or_else(|| empty_action_fallback("mulligan", ActionType::SkipMulligan))
}

// ── Transplanted from strategy_v4/v5 in B2 (dead generations deleted;
// v7 + observation still consume these helpers) ─────────────────────────

/// Active blades and own-deck blade-heart density (fair info). Yell hits are
/// a BINOMIAL draw, not a guarantee — portfolio sizing must budget variance.
pub(crate) fn flip_stats(gs: &GameState, me_player: u8, db: &CardDatabase) -> (i32, f64) {
    let p = if me_player == 0 { &gs.player1 } else { &gs.player2 };
    let mut blades = 0i32;
    for &cid in p.stage.stage.iter() {
        if cid < 0 {
            continue;
        }
        let waiting = gs.mods.get_orientation_modifier(cid) == Some("wait");
        if let Some(card) = db.get_card(cid) {
            if !waiting {
                blades += i32::from(card.blade);
            }
        }
    }
    let deck_len = p.main_deck.cards.len().max(1);
    let density = p
        .main_deck
        .cards
        .iter()
        .filter(|&&cid| db.get_card(cid).is_some_and(|c| c.blade_heart.is_some()))
        .count() as f64
        / deck_len as f64;
    (blades, density)
}

/// Per-Acc-index chance that ONE random deck flip yields a unit of each
/// kind (own decklist = fair information). Index layout matches Acc.
pub(crate) fn blade_unit_densities(
    gs: &GameState,
    me_player: u8,
    db: &CardDatabase,
) -> [f64; 11] {
    let p = if me_player == 0 { &gs.player1 } else { &gs.player2 };
    let deck_len = p.main_deck.cards.len().max(1) as f64;
    let mut units = [0f64; 11];
    for &cid in p.main_deck.cards.iter() {
        if let Some(card) = db.get_card(cid) {
            if let Some(bh) = &card.blade_heart {
                for (color, v) in bh.hearts.iter() {
                    units[acc_slot(*color)] += *v as f64;
                }
            }
        }
    }
    for u in units.iter_mut() {
        *u /= deck_len;
    }
    units
}

/// Stage base hearts + expected yell hits granted PER COLOR.
pub(crate) fn expected_flip_units(
    gs: &GameState,
    me_player: u8,
    db: &CardDatabase,
) -> [f64; 11] {
    let (blades, _density) = flip_stats(gs, me_player, db);
    expected_flip_units_with_blades(gs, me_player, db, blades)
}

/// [`expected_flip_units`] with the blade count supplied by the caller.
pub(crate) fn expected_flip_units_with_blades(
    gs: &GameState,
    me_player: u8,
    db: &CardDatabase,
    blades: i32,
) -> [f64; 11] {
    let mut out = blade_unit_densities(gs, me_player, db);
    for u in out.iter_mut() {
        *u *= blades as f64;
    }
    out
}

/// Stage base hearts + expected yell hits granted per printed color.
/// `confidence` scales the flip contribution: 1.0 = full mean (main-phase
/// coverage metric), <1.0 = conservative for all-or-nothing portfolio
/// decisions, since a portfolio sized exactly to the mean fails ~half the
/// time (binomial variance around the hit count).
pub(crate) fn heart_pool_inner(gs: &GameState, me_player: u8, db: &CardDatabase, confidence: f64) -> Acc {
    let p = if me_player == 0 { &gs.player1 } else { &gs.player2 };
    let mut acc: Acc = [0i16; 11];
    for &cid in p.stage.stage.iter() {
        if cid < 0 {
            continue;
        }
        if let Some(card) = db.get_card(cid) {
            if let Some(bh) = &card.base_heart {
                acc_add(&mut acc, &bh.hearts);
            }
        }
    }
    // Expected yell hits, per printed color (Draw/Score icons don't feed checks).
    let expected = expected_flip_units(gs, me_player, db);
    for idx in (0..=7).chain(std::iter::once(10)) {
        acc[idx] += narrow_hearts(crate::constants::score_to_i32(
            (expected[idx] * confidence).floor(),
        ));
    }
    acc
}

pub(crate) fn heart_pool(gs: &GameState, me_player: u8, db: &CardDatabase) -> Acc {
    heart_pool_inner(gs, me_player, db, 1.0)
}

/// All heart colors in Acc-index order (matches `acc_slot`).
const ALL_COLORS: [HeartColor; 11] = [
    HeartColor::Heart00,
    HeartColor::Heart01,
    HeartColor::Heart02,
    HeartColor::Heart03,
    HeartColor::Heart04,
    HeartColor::Heart05,
    HeartColor::Heart06,
    HeartColor::BAll,
    HeartColor::Draw,
    HeartColor::Score,
    HeartColor::All,
];

/// Buff hearts currently modifying my stage members (activation/constant
/// effects, e.g. "until live end +1 heart"). These are PUBLIC engine state
/// and genuinely feed the yell check, but every bot generation before v7
/// read only printed `base_heart` and priced buff-granting abilities at ~0
/// (or negative, when granting the buff waits a member and costs blades).
pub(crate) fn stage_buff_hearts(gs: &GameState, me_player: u8) -> Acc {
    let p = if me_player == 0 { &gs.player1 } else { &gs.player2 };
    let mut acc: Acc = [0i16; 11];
    for &cid in p.stage.stage.iter() {
        if cid < 0 {
            continue;
        }
        for (idx, color) in ALL_COLORS.iter().enumerate() {
            // Draw/Score buffs never feed heart checks; skip them so the
            // pool stays in heart units.
            if idx == 8 || idx == 9 {
                continue;
            }
            // The per-term modifier is an `i16` but a per-colour buff total
            // accumulates across stage members, so the term is widened to
            // `i32` and clamped back into the `i16` `Acc` element.
            acc[idx] += narrow_hearts(i32::from(gs.mods.get_heart_modifier(cid, *color)));
        }
    }
    acc
}

/// `heart_pool_inner` plus buff hearts (v7 accounting).
pub(crate) fn heart_pool_buffed(
    gs: &GameState,
    me_player: u8,
    db: &CardDatabase,
    confidence: f64,
) -> Acc {
    let mut acc = heart_pool_inner(gs, me_player, db, confidence);
    let buffs = stage_buff_hearts(gs, me_player);
    for i in 0..11 {
        acc[i] += buffs[i];
    }
    acc
}

/// Try allocating `need` from `pool`; returns None if impossible, else the
/// remaining pool. Specific colors first, All/BAll cover deficits, grey
/// bucket takes colorless + leftovers (rule 2.11.3).
pub(crate) fn alloc(pool: &Acc, need: &Acc) -> Option<Acc> {
    let mut p = *pool;
    // `wildcard_used`/`take` stay `i32`: they accumulate the deficits over all
    // six specific colors, so the terms widen out of the `i16` `Acc` and only
    // clamp back in at the two `-=` sites below (both are `min`-bounded, so
    // the result is always in range).
    let mut wildcard_used = 0i32;
    for c in 1..=6 {
        let have = p[c];
        let want = need[c];
        if have >= want {
            p[c] = have - want;
        } else {
            let deficit = want - have;
            wildcard_used += i32::from(deficit);
            if wildcard_used > i32::from(p[7]) + i32::from(p[10]) {
                return None;
            }
            p[c] = 0;
        }
    }
    let mut take = wildcard_used;
    let b = take.min(i32::from(p[7]));
    p[7] -= narrow_hearts(b);
    take -= b;
    p[10] -= narrow_hearts(take.min(i32::from(p[10])));
    // Grey bucket: colorless + leftover specifics + remaining wildcards.
    let mut grey = need[0];
    let g0 = grey.min(p[0]);
    p[0] -= g0;
    grey -= g0;
    for c in (1..=6).rev() {
        if grey <= 0 {
            break;
        }
        let t = grey.min(p[c]);
        p[c] -= t;
        grey -= t;
    }
    if grey > 0 {
        let w = p[7] + p[10];
        if grey > w {
            return None;
        }
        let b2 = grey.min(p[7]);
        p[7] -= b2;
        p[10] -= grey - b2;
    }
    Some(p)
}

pub(crate) fn hand_lives(
    p: &crate::player::Player,
    db: &CardDatabase,
    need_mods: &std::collections::HashMap<i16, std::collections::HashMap<HeartColor, crate::core::game_modifiers::ModifierEntry>>,
) -> Vec<(usize, i16, Acc)> {
    let mut out = Vec::new();
    for (hand_index, &cid) in p.hand.cards.iter().enumerate() {
        if let Some(card) = db.get_card(cid) {
            if !matches!(card.card_type, crate::card::CardType::Live) {
                continue;
            }
            let mut need: Acc = [0i16; 11];
            // ONE requirement model for the whole bot: the printed
            // need_heart with the same need-heart modifiers the live phase
            // applies (`effective_need_heart`). Reading the printed value
            // here made the Main phase and the live set disagree whenever a
            // live-start reduction was active.
            if let Some(effective) = crate::core::stats_pipeline::effective_need_heart(
                card.need_heart.as_ref(),
                cid,
                need_mods,
            ) {
                acc_add(&mut need, &effective.hearts);
            }
            out.push((hand_index, cid, need));
        }
    }
    out
}

/// How many Lives are in hand. (B2: re-export of the single definition in
/// `v8_model`, as strategy_v4 did before its deletion.)
pub(crate) use crate::bot::v8_model::lives_in_hand;

/// P(Bin(n, p) >= k), exact for small n (blade counts stay ≤ ~20).
pub(crate) fn binom_ge(n: i32, k: i32, p: f64) -> f64 {
    if k <= 0 {
        return 1.0;
    }
    if n <= 0 || k > n {
        return 0.0;
    }
    if p >= 1.0 {
        return 1.0;
    }
    if p <= 0.0 {
        return 0.0;
    }
    let q = 1.0 - p;
    // term_i = C(n,i) p^i q^(n-i)
    let mut term = q.powi(n);
    let mut prob = 0.0f64;
    for i in 0..=n {
        if i >= k {
            prob += term;
        }
        if i == n || term < 1e-12 {
            break;
        }
        term *= (n - i) as f64 / (i + 1) as f64 * (p / q);
    }
    prob.clamp(0.0, 1.0)
}

/// Opponent's achievable live score this turn, from their PUBLIC board
/// (S2: median hearts ≁E2·score + 1..2). Own deck density proxies their
/// flips — fair information only.
pub(crate) fn estimate_opp_score(gs: &GameState, me: u8, db: &CardDatabase) -> i32 {
    let (_, opp) = gs.seated_pair(me);
    let mut pool = 0i32;
    for &cid in opp.stage.stage.iter() {
        if cid < 0 {
            continue;
        }
        if let Some(c) = db.get_card(cid) {
            if let Some(bh) = &c.base_heart {
                pool += i32::from(bh.hearts.values_sum());
            }
        }
    }
    let (_, density) = flip_stats(gs, me, db);
    let mut blades = 0i32;
    for &cid in opp.stage.stage.iter() {
        if cid < 0 {
            continue;
        }
        let waiting = gs.mods.get_orientation_modifier(cid) == Some("wait");
        if !waiting {
            if let Some(c) = db.get_card(cid) {
                blades += i32::from(c.blade);
            }
        }
    }
    pool += crate::constants::score_to_i32((blades as f64 * density).floor());
    if pool < 3 {
        0
    } else {
        ((pool - 1) / 2).min(12)
    }
}

/// v4's curve mulligan (transplanted in B2): keep up to 3 lives, dump the
/// most expensive members. v7's mulligan falls back to it when its own
/// keep-set is empty.
pub(crate) fn choose_mulligan_v4(gs: &GameState, actions: &[Action], db: &CardDatabase) -> Action {
    let me = gs.active_player();
    let mut discard: Vec<usize> = Vec::new();
    let mut lives_seen = 0usize;
    let mut members: Vec<(usize, u8)> = Vec::new();
    for (hand_index, &cid) in me.hand.cards.iter().enumerate() {
        let Some(card) = db.get_card(cid) else {
            continue;
        };
        match card.card_type {
            crate::card::CardType::Live => {
                lives_seen += 1;
                if lives_seen > 3 {
                    discard.push(hand_index); // only 3 lives are usable per turn
                }
            }
            crate::card::CardType::Member => members.push((hand_index, card.cost.unwrap_or(0))),
            crate::card::CardType::Energy => {}
        }
    }
    // Dump the most expensive members first (they're furthest from playable).
    members.sort_by_key(|&(_, c)| std::cmp::Reverse(c));
    for &(hi, _c) in &members {
        if discard.len() >= 3 {
            break;
        }
        if !discard.contains(&hi) {
            discard.push(hi);
        }
    }

    let selected: Vec<usize> = gs
        .mulligan_selected_indices
        .iter()
        .map(|&i| usize::from(i))
        .collect();
    for &hi in &discard {
        if !selected.contains(&hi) {
            if let Some(a) = actions.iter().find(|a| {
                a.action_type == ActionType::SelectMulligan
                    && a.selected == Some(false)
                    && a.parameters.as_ref().and_then(|p| p.card_index) == Some(hi)
            }) {
                return a.clone();
            }
        }
    }
    for &hi in &selected {
        if !discard.contains(&hi) {
            if let Some(a) = actions.iter().find(|a| {
                a.action_type == ActionType::SelectMulligan
                    && a.selected == Some(true)
                    && a.parameters.as_ref().and_then(|p| p.card_index) == Some(hi)
            }) {
                return a.clone();
            }
        }
    }
    actions
        .iter()
        .find(|a| {
            matches!(
                a.action_type,
                ActionType::ConfirmMulligan | ActionType::SkipMulligan
            )
        })
        .or_else(|| actions.first())
        .cloned()
        // An EMPTY action list is an engine edge case, not a bot decision:
        // this used to `.expect(...)` and panic (a machine halt in no_std),
        // which is exactly what the module doc says was replaced.
        .unwrap_or_else(|| empty_action_fallback("mulligan v4", ActionType::SkipMulligan))
}
