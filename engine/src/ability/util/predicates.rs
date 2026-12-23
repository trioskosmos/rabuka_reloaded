//! Individual card predicates (E4 split from `util.rs` along its section
//! headers; re-exported from `util` so paths are unchanged).

#[cfg(feature = "no_std")]
use alloc::string::ToString;

use super::{compare_with_operator, CardDatabase};
use crate::ability::enums::ActionType;
use crate::card::{parse_heart_color, Card};
use crate::HashSet;
use smallvec::SmallVec;
#[cfg(feature = "no_std")]
use alloc::{borrow::Cow, string::String, vec::Vec};
#[cfg(not(feature = "no_std"))]
use std::borrow::Cow;

// ============== INDIVIDUAL CARD PREDICATES ==============

/// `_for` twin of [`card_matches_type`] taking the already-looked-up card.
///
/// `CardFilter::matches` tests up to ten filter fields against ONE candidate and
/// used to call `db.get_card(id)` inside each helper — ten SipHash computations
/// and ten dependent L1 misses for the same key. Looking the card up once and
/// threading it here removes nine of them.
///
/// `None` means no type was asked for, so nothing can fail to match. An
/// UNRECOGNISED string is a different thing: it used to take the same `_ => true`
/// arm, which made an unknown filter match EVERY card.
#[inline]
pub fn card_matches_type_for(
    card: Option<&crate::core::card::Card>,
    card_type_filter: Option<&str>,
) -> bool {
    // Normalise first. The canonical vocabulary written by the parser is
    // live_card / member_card / energy_card / card, but the value also arrives from
    // engine-synthesised filters and test fixtures, and the corpus is not the only
    // writer: observed spellings include "member", "Member" and "". Matching on the
    // exact string made every one of those a fall-through case, and the fall-through
    // decided whether they matched.
    let filter = card_type_filter.map(str::trim);
    match filter {
        Some(f) if f.eq_ignore_ascii_case("live_card") => card.is_some_and(|c| c.is_live()),
        Some(f) if f.eq_ignore_ascii_case("member_card") || f.eq_ignore_ascii_case("member") => {
            card.is_some_and(|c| c.is_member())
        }
        Some(f) if f.eq_ignore_ascii_case("energy_card") => card.is_some_and(|c| c.is_energy()),
        // 「カード」 names no restriction, so it matches whatever the card is. An
        // EMPTY string is the same statement written by a filter that was populated
        // but never filled in.
        Some(f) if f.eq_ignore_ascii_case("card") || f.is_empty() => true,
        None => true,
        Some(other) => {
            // Fail CLOSED, and say so.
            //
            // "I do not know what this means" is not "it matches", and a wrong
            // target is worse than no target: it yields a plausible-looking game
            // state that no assertion in the suite can distinguish from a correct
            // one. PL!N-bp7-028-L Cooking with Love's
            // 「自分のステージにいるすべてのグループのメンバーはheart01を得る」 reached
            // this arm as `card_type: "member"` and so applied to anything on the
            // stage, not just members.
            log::warn!("[CARD_TYPE] unrecognised card_type filter {other:?}; matching nothing");
            false
        }
    }
}

pub fn card_matches_type(
    card_db: &CardDatabase,
    card_id: i16,
    card_type_filter: Option<&str>,
) -> bool {
    card_matches_type_for(card_db.get_card(card_id), card_type_filter)
}

/// Whether a card whose current orientation modifier is `orientation` matches a
/// requested `state` ("active"/"wait"/"rest"). Cards with no modifier are
/// treated as active (the default orientation).
#[inline]
pub fn orientation_matches_state(orientation: Option<&str>, state: &str) -> bool {
    orientation.map_or(state == "active", |o| o == state)
}

/// Like `card_matches_group_str` but returns a vec of (reason, result) pairs
/// for each check so callers can log detailed diagnostics. Disabled by default;
/// enable via `RABUKA_DEBUG_GROUP=1`.
#[cfg(feature = "no_std")]
fn debug_group_match(
    _card_db: &CardDatabase,
    _card_id: i16,
    _group_name: Option<&str>,
    _result: bool,
) {
}

#[cfg(not(feature = "no_std"))]
fn debug_group_match(card_db: &CardDatabase, card_id: i16, group_name: Option<&str>, result: bool) {
    static DEBUG_GROUP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !log::log_enabled!(log::Level::Trace)
        || !*DEBUG_GROUP.get_or_init(|| std::env::var("RABUKA_DEBUG_GROUP").as_deref() == Ok("1"))
    {
        return;
    }
    let card = card_db.get_card(card_id);
    let card_name = card.as_ref().map(|c| c.name.as_ref()).unwrap_or("?");
    let series = card.as_ref().map(|c| c.series.as_ref()).unwrap_or("?");
    let unit = card.as_ref().and_then(|c| c.unit.as_deref()).unwrap_or("?");
    let checks = match group_name {
        Some(g) => {
            let gn = norm_group_name(g);
            card.as_ref()
                .map(|c| {
                    let unit_ok = norm_group_name(c.unit.as_deref().unwrap_or("")).as_ref() == gn.as_ref();
                    let group_ok = c.group.as_ref() == g;
                    let name_ok = card_db
                        .get_card_names(card_id)
                        .iter()
                        .any(|n| norm_group_name(n).as_ref().contains(gn.as_ref()));
                    let series_ok =
                        !c.series.contains('\n') && card_series_matches_group(&c.series, g);
                    format!(
                        "unit={} ser={} grp={:?} | unit_ok={} grp_ok={} name_ok={} series_ok={}",
                        unit, series, c.group, unit_ok, group_ok, name_ok, series_ok
                    )
                })
                .unwrap_or_default()
        }
        None => String::new(),
    };
    log::trace!(
        "[GROUP_MATCH] card={}[{}] group={:?} result={} {}",
        card_name,
        card_id,
        group_name,
        result,
        checks
    );
}

/// Normalize full-width/half-width exclamation marks so that group names like
/// "みらくらぱーく！" match unit fields using either ！(U+FF01) or !(U+0021).
/// Also normalize µ (micro sign U+00B5) to μ (mu U+03BC) for μ's group matching.
/// Single source of truth shared by group matching and its debug logger.
fn norm_group_name(s: &str) -> Cow<'_, str> {
    let has_ff01 = s.contains('\u{FF01}');
    let has_mu = s.contains('\u{00B5}');
    if has_ff01 || has_mu {
        let mut r = if has_ff01 {
            s.replace('\u{FF01}', "!")
        } else {
            s.to_string()
        };
        if has_mu {
            r = r.replace('\u{00B5}', "\u{03BC}");
        }
        Cow::Owned(r)
    } else {
        Cow::Borrowed(s)
    }
}

/// Whether two group-name spellings denote the same group: exactly the
/// comparison `card_matches_group_str` makes (full-width `!`, micro sign,
/// whitespace). Shared so callers like `AbilityEffect::excluded_matches`
/// cannot drift into a plain `==` while claiming this normalisation.
pub(crate) fn group_names_equal(a: &str, b: &str) -> bool {
    eq_ignoring_whitespace(&norm_group_name(a), &norm_group_name(b))
}

/// Compare two names ignoring whitespace, without allocating.
///
/// The corpus spells one unit group two ways — `lily white` on some cards and
/// `lilywhite` on others (e.g. `PL!-pb1-029-SRL` vs `PL!-PR-004-PR` 園田海未) — so a
/// raw `==` silently excluded every card with the unspaced spelling from any
/// `『lily white』` filter. `CardDatabase::normalize_name` already strips whitespace;
/// this is the allocation-free form of the same rule, for a hot path.
///
/// Full-width spaces and the `！`/`µ` variants are handled separately by
/// `norm_group_name`; this only covers spacing.
fn eq_ignoring_whitespace(a: &str, b: &str) -> bool {
    let mut ai = a.chars().filter(|c| !c.is_whitespace());
    let mut bi = b.chars().filter(|c| !c.is_whitespace());
    loop {
        match (ai.next(), bi.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x == y => {}
            _ => return false,
        }
    }
}

/// Allocation-free form of
/// `card_db.get_card_names(card_id).iter().any(|n| n.contains(gn) || <full-width fold>)`.
///
/// `get_card_names` costs 4+ heap allocations (a `String` from `normalize_name`, a
/// `String` from `.replace('＆', "&")`, a `Vec`, and one `String` per name part),
/// and this predicate sits in the FOURTH disjunct of `card_matches_group_str` —
/// so it is reached precisely when the cheaper unit/group/whitespace checks
/// missed, i.e. on the common scan path.
///
/// `get_card_names` computes `normalize_name(name).replace('＆', "&").split('&')`.
/// `normalize_name` returns the name UNCHANGED when it contains no whitespace,
/// and `.replace` is a no-op when there is no full-width '＆'. So whenever the
/// name has neither, the parts are exactly `name.split('&')` and the whole
/// construction collapses to a borrow. Anything else takes the original
/// allocating path so the semantics stay byte-identical.
///
/// `card` is passed in because the caller has already looked it up — this used
/// to be a second `get_card` hash probe per call.
#[inline]
pub fn card_name_matches_group(
    card_db: &CardDatabase,
    card: &crate::core::card::Card,
    card_id: i16,
    gn: &str,
) -> bool {
    let name = card.name.as_ref();
    if !name.contains(char::is_whitespace) && !name.contains('＆') {
        return name.split('&').any(|n| {
            n.contains(gn)
                || ((n.contains('\u{FF01}') || n.contains('\u{00B5}'))
                    && norm_group_name(n).as_ref().contains(gn))
        });
    }
    // Multi-name card: the parts are `name_key.split('&')`, which is
    // exactly what `get_card_names` returns — but it collects them
    // into a `Vec` first. Iterating the split directly is the same
    // predicate with no per-(card, group) allocation. `card_db` and
    // `card_id` stay in the signature: the caller already resolved
    // the card, so neither is needed to re-derive the parts.
    let _ = (card_db, card_id);
    card.name_key.split('&').any(|n| {
        n.contains(gn)
            || ((n.contains('\u{FF01}') || n.contains('\u{00B5}'))
                && norm_group_name(n).as_ref().contains(gn))
    })
}

pub fn card_matches_group_str(
    card_db: &CardDatabase,
    card_id: i16,
    group_name: Option<&str>,
) -> bool {
    let result = match group_name {
        Some(g) => card_db
            .get_card(card_id)
            .is_some_and(|c| card_matches_group_str_card(card_db, c, card_id, g)),
        None => true,
    };
    debug_group_match(card_db, card_id, group_name, result);
    result
}

/// Card-resolved form of [`card_matches_group_str`] for callers that
/// already hold the `Option<&Card>` from a single `get_card` probe
/// (`CardFilter::matches` binds it once for every field check).
/// Identical semantics — including the debug log — minus the per-group
/// hash probe of the same key, which `check_group` used to pay once
/// for `group`, once per `groups` entry and once per
/// `exclude_group_names` entry.
pub fn card_matches_group_str_with_card(
    card_db: &CardDatabase,
    card: Option<&Card>,
    card_id: i16,
    group_name: Option<&str>,
) -> bool {
    let result = match group_name {
        Some(g) => card.is_some_and(|c| card_matches_group_str_card(card_db, c, card_id, g)),
        None => true,
    };
    debug_group_match(card_db, card_id, group_name, result);
    result
}

/// Card-resolved form of [`card_matches_group_str`]: identical
/// matching, but the caller has already looked the card up.
///
/// `GameState::distinct_stage_groups` tests each of the three stage
/// members against all five canonical groups, so resolving the card
/// once per member (3 hash probes) instead of once per (member,
/// group) pair (15 probes) is the difference between 3 and 15
/// lookups per call — and that predicate sits on the action-generation
/// hot path (~52 calls per game).
#[inline]
pub fn card_matches_group_str_card(
    card_db: &CardDatabase,
    card: &crate::core::card::Card,
    card_id: i16,
    group_name: &str,
) -> bool {
    let gn = norm_group_name(group_name);
    let unit = card.unit.as_deref().unwrap_or("");
    let unit_match = unit == gn.as_ref()
        // Spacing-insensitive: the corpus spells some units both ways
        // (`lily white` / `lilywhite`), and a raw == made a
        // `『lily white』` filter skip every unspaced card.
        || eq_ignoring_whitespace(unit, gn.as_ref())
        || ((unit.contains('\u{FF01}') || unit.contains('\u{00B5}')) && norm_group_name(unit).as_ref() == gn.as_ref());
    unit_match
        || card.group.as_ref() == group_name
        || !card.group.is_empty() && eq_ignoring_whitespace(&card.group, group_name)
        || card_name_matches_group(card_db, card, card_id, gn.as_ref())
        // Multi-name cards (e.g. 渡辺曜&鬼塚夏美&大沢瑠璃乃) should match
        // group names through any of their constituent series (Q105).
        // Example: LL-bp2-001-R+ matches "Aqours" via ラブライブ！サンシャイン!!
        //
        // NOTE this is a MEMBERSHIP test, not an exclusivity test. A Saint Snow
        // card does belong to 『Aqours』 by this predicate (its series line says
        // so, and Q303 does not dispute membership — it disputes 「Aqoursのみ」).
        // The exclusivity half lives in `card_has_group_outside`, which the
        // 「〜のみ」 clause consults; see `evaluate_all_members_condition`.
        || card_series_matches_group(&card.series, gn.as_ref())
        // Constant `set_card_identity` ("treated as") abilities give the
        // card additional group memberships in all zones. Examples:
        //   AURORA FLOWER (PL!HS-bp5-018-L) is "スリーズブーケ" /
        //   "DOLLCHESTRA" / "みらくらぱーく！" everywhere.
        || card.abilities.iter().any(|ar| {
            // `peek()` first: this walk runs for every (card, group)
            // pair on the action-generation path, and `resolve()` costs
            // an `Arc::clone` (an atomic RMW on the decode slot shared
            // by every worker thread) purely to read a few fields. The
            // `resolve()` arm covers a not-yet-decoded slot.
            let owned;
            let ability = crate::resolve_ability!(ar, owned);
            ability.effect.as_ref().is_some_and(|eff| {
                eff.action == ActionType::SetCardIdentity
                    && eff.identities_any().as_ref().is_some_and(|ids| {
                        ids.iter().any(|id| id == gn.as_ref() || ((id.contains('\u{FF01}') || id.contains('\u{00B5}')) && norm_group_name(id).as_ref() == gn.as_ref()))
                    })
            })
        })
}

/// The five canonical groups `GameState::distinct_stage_groups` counts.
///
/// Defined here — beside the matching predicate and the load-time index
/// that both depend on it — so the runtime counter and the
/// [`CardDatabase::card_group_bits`] bitset can never drift apart.
pub const CANONICAL_GROUPS: [&str; 5] = ["μ's", "Aqours", "虹ヶ咲", "Liella!", "蓮ノ空"];

/// Dense per-card bitset over [`CANONICAL_GROUPS`]: bit `i` is set when
/// `card_matches_group_str_card` matches canonical group `i`.
///
/// `distinct_stage_groups` runs once per main-phase action generation and
/// once per activatable ability (via `effective_activation_cost` and the
/// mandatory-cost pre-check), and each call re-ran the full
/// `card_matches_group_str_card` match — string normalization plus a
/// `SetCardIdentity` ability walk — for every (stage member, group) pair.
/// Group membership is a pure function of the card's printed data (name,
/// unit, group, series, and its printed `SetCardIdentity` abilities; gained
/// abilities live in a separate `GameState` map this predicate never reads),
/// so it is computed once at load and stored as one byte per card id.
///
/// Built by calling the same `card_matches_group_str_card` the runtime used,
/// so the bitset is definitionally identical to the on-the-fly result —
/// `distinct_stage_groups` ORs these bytes instead of re-deriving them.
pub fn card_group_bits(
    card_db: &CardDatabase,
    card: &crate::core::card::Card,
    card_id: i16,
) -> u8 {
    let mut bits = 0u8;
    for (i, group) in CANONICAL_GROUPS.iter().enumerate() {
        if card_matches_group_str_card(card_db, card, card_id, group) {
            bits |= 1u8 << i;
        }
    }
    bits
}

/// Returns true if `card_id` matches ANY group in `groups`, or if `groups` is
/// empty (meaning no group filter). This replaces the repeated pattern:
///   `effect.group_names.as_ref().and_then(|gn| gn.first().map(|g| card_matches_group_str(...)))`
/// across ~35 handler call-sites.
pub fn card_matches_any_group(card_db: &CardDatabase, card_id: i16, groups: &[String]) -> bool {
    groups.is_empty()
        || groups
            .iter()
            .any(|g| card_matches_group_str(card_db, card_id, Some(g)))
}

/// Map an `activation_position` token ("left"/"left_side"/"center"/
/// "right"/"right_side") to the stage slot index. Single source of truth;
/// callers decide their own policy for unknown tokens.
pub fn activation_position_index(p: &str) -> Option<usize> {
    match p.trim() {
        "left" | "left_side" => Some(0),
        "center" => Some(1),
        "right" | "right_side" => Some(2),
        _ => None,
    }
}

/// A stage member's `cannot_baton_touch` restrictions, resolved once.
///
/// `has_cannot_baton_touch_protection` walks `resolved_abilities()`, and each
/// step calls `AbilityRef::resolve()`. On std builds that hits the per-slot
/// `OnceLock<Arc<Ability>>` cache, so a warm ability is an `Arc::clone` — but
/// that is still an atomic refcount bump plus a walk of the effect's fields,
/// and action generation paid it once per (hand card × stage slot). On `no_std`
/// builds there is no cache at all, so each step re-decodes the ability and
/// this hoist is worth more there.
///
/// Either way the question depends on the incoming card only through a
/// group-membership test, so the ability walk has no business being inside the
/// hand-card loop. This type splits the two halves: the walk runs once per
/// stage slot, and the per-hand-card step is a group lookup against pre-decoded
/// strings.
///
/// The group names are copied out because the `Arc` is dropped when the walk
/// ends; a card carries a handful of restrictions, so copying them is far
/// cheaper than re-walking.
///
/// Measured on `profile_target` (5000 seeded games, min of 3): 25.57 s → 24.57 s,
/// about 4% of total runtime. A `bench_micro` run on a single fixed state shows
/// a far larger ratio (~1203 ns → 807 ns on `generate_possible_actions`), but
/// that state is unrepresentative — it has an unusually small share of the work
/// — so the whole-program number is the one to believe.
#[derive(Debug, Clone, Default)]
pub struct BatonTouchProtection {
    /// A restriction with no `exclude_group_names` blocks every incoming card.
    unconditional: bool,
    /// Each conditional restriction's exclude groups. Such a restriction does
    /// NOT block an incoming card that matches its own groups.
    exclude_groups: Vec<Vec<String>>,
}

impl BatonTouchProtection {
    /// Decode this member's restrictions. The expensive step — call it once
    /// per stage slot, not once per candidate incoming card.
    pub fn of(existing_card: &crate::card::Card) -> Self {
        let mut unconditional = false;
        let mut exclude_groups = Vec::new();
        for ability in existing_card.resolved_abilities() {
            let Some(ef) = ability.effect.as_ref() else {
                continue;
            };
            if ef.restriction_type_any() != Some("cannot_baton_touch") {
                continue;
            }
            match ef.exclude_group_names_any() {
                Some(groups) => exclude_groups.push(groups.to_vec()),
                None => unconditional = true,
            }
        }
        Self {
            unconditional,
            exclude_groups,
        }
    }

    /// The empty set — for an empty stage slot, which cannot block anything.
    #[inline]
    pub fn none() -> Self {
        Self::default()
    }

    /// ver.1.09 / PL!HS-bp8-005 (徒町小鈴): a hand member carrying a 常時
    /// `restriction_type = "cannot_play"` effect cannot be played while that
    /// effect's condition holds (「自分のステージに『DOLLCHESTRA』のメンバーが
    /// いないかぎり、このカードをプレイできない」).
    ///
    /// True when this member carries no `cannot_baton_touch` restriction at
    /// all, which is the common case. Lets a caller skip the per-card test
    /// without touching `card_db`.
    #[inline]
    pub fn is_empty(&self) -> bool {
        !self.unconditional && self.exclude_groups.is_empty()
    }

    /// Does this member block an incoming card?
    ///
    /// Equivalent to `any(ability: is cannot_baton_touch ∧ incoming not in that
    /// ability's exclude groups)`, just with the ability walk hoisted out.
    #[inline]
    pub fn blocks(&self, card_db: &CardDatabase, incoming_card_id: i16) -> bool {
        if self.unconditional {
            return true;
        }
        self.exclude_groups
            .iter()
            .any(|groups| !card_matches_any_group(card_db, incoming_card_id, groups))
    }
}

/// ver.1.09 / PL!HS-bp8-005 (徒町小鈴): a hand member carrying a 常時
/// `restriction_type = "cannot_play"` effect cannot be played while that
/// effect's condition holds (「自分のステージに『DOLLCHESTRA』のメンバーが
/// いないかぎり、このカードをプレイできない」).
///
/// The restriction is printed ON THE CARD ITSELF, so it is in force while
/// that card is still in HAND. `recalculate_constants` derives
/// `GameState::constant_cannot_play_members` from STAGE SLOTS only, which
/// means a hand-resident 常時 never reaches that set: gating on it alone made
/// this card playable with an empty stage. The printed 常時 trigger is
/// therefore the authoritative source here; the registration set remains an
/// additional source for runtime-gained 常時 (`gain_ability`).
///
/// Either way the condition is re-evaluated against live state at gate time,
/// so staging or removing a 『DOLLCHESTRA』 member opens/closes the gate
/// immediately, without waiting for a constant pass. A `cannot_play` effect
/// without a condition is an unconditional gate.
pub fn is_constant_cannot_play(
    game_state: &crate::game_state::GameState,
    card_id: i16,
) -> bool {
    // O(1) dense array check: 99.9% of cards carry no `cannot_play` restriction,
    // so skip `get_card`, `hand.contains`, `ConditionContext`, and `resolved_abilities`.
    if !game_state.card_database.has_cannot_play_ability(card_id) {
        return false;
    }
    let Some(card) = game_state.card_database.get_card(card_id) else {
        return false;
    };
    let registered = game_state.constant_cannot_play_members.contains(&card_id);
    let self_player: Option<&crate::player::Player> =
        if game_state.player1.hand.cards.contains(&card_id) {
            Some(&game_state.player1)
        } else if game_state.player2.hand.cards.contains(&card_id) {
            Some(&game_state.player2)
        } else {
            None
        };
    let ctx = crate::ability::condition::ConditionContext::new_with_self(game_state, self_player);
    for ability in card.resolved_abilities() {
        let Some(ef) = ability.effect.as_ref() else {
            continue;
        };
        if ef.restriction_type_any() != Some("cannot_play") {
            continue;
        }
        // A printed 常時 restriction applies straight from the hand. Other
        // printed kinds still need an explicit constant registration.
        if !registered && !ability.has_trigger(crate::triggers::TriggerKind::Constant) {
            continue;
        }
        let holds = match ef.condition.as_deref() {
            Some(cond) => ctx.evaluate_condition(cond),
            None => true,
        };
        if holds {
            log::debug!(
                "[cannot_play] {} restriction holds (condition={:?} registered={})",
                card.card_no,
                ef.condition.as_deref(),
                registered
            );
            return true;
        }
    }
    false
}

/// ver.1.09 / PL!HS-bp8-007-P (セラス 柳田 リリエンフェルト):
/// 「自分のステージにアクティブ状態の「桂城 泉」がいるかぎり、自分と相手の
/// ステージにいるコスト4以下のメンバーの{{kidou.png|起動}}能力は起動できない」.
///
/// A 常時 `restriction_type = "block_start_abilities"` effect. Unlike the
/// `cannot_activate` family (a per-member AUTO-activation ban owned by the
/// constants pass), this is a live, conditional, stage-wide lock on MANUAL 起動
/// activations, bounded by a cost limit and applying to BOTH players' stages.
/// The printed condition is re-evaluated here against live state every time an
/// activation is offered or executed, so removing / waiting 桂城 泉 — or
/// swapping the cost-4 member — reopens the activations without waiting for a
/// `recalculate_constants` pass.
///
/// A 常時 can be live from the stage OR from hand in this ruleset (the hand cost
/// aura on PL!N-bp8-005-P is one), so both zones are scanned for sources.
/// Runtime-gained 常時 (`gain_ability`) count too.
pub fn start_ability_activation_suppressed(
    game_state: &crate::game_state::GameState,
    card_id: i16,
) -> bool {
    let db = &game_state.card_database;
    let Some(target_card) = db.get_card(card_id) else {
        return false;
    };
    if !target_card.is_member() {
        return false;
    }
    let p1 = &game_state.player1;
    let p2 = &game_state.player2;
    // 「自分と相手のステージにいる…メンバー」 — only stage members are locked.
    if !p1.stage.stage.contains(&card_id) && !p2.stage.stage.contains(&card_id) {
        return false;
    }

    let has_any_gained = !game_state.gained_card_abilities.is_empty();
    let locks = |ability: &crate::card::Ability, owner: Option<&crate::player::Player>| -> bool {
        if !ability.has_trigger(crate::triggers::TriggerKind::Constant) {
            return false;
        }
        let Some(ef) = ability.effect.as_ref() else {
            return false;
        };
        if ef.restriction_type_any() != Some("block_start_abilities") {
            return false;
        }
        // `self` inside the condition is the CONTROLLER of the restricting
        // card — 「自分のステージに…桂城 泉がいる」 belongs to its owner,
        // not to the player whose 起動 ability is being blocked.
        let ctx = crate::ability::condition::ConditionContext::new_with_self(game_state, owner);
        let holds = match ef.condition.as_deref() {
            Some(cond) => ctx.evaluate_condition(cond),
            None => true,
        };
        if !holds {
            return false;
        }
        let op = ef.cost_limit_operator_any().map(|o| o.as_str());
        card_matches_cost_limit_op(db, card_id, ef.cost_limit_any(), op)
    };

    for player in [p1, p2] {
        for source_cid in player.stage.stage.iter().chain(player.hand.cards.iter()).copied() {
            if source_cid == -1 {
                continue;
            }
            // O(1) dense array check: skip non-restricting cards without
            // allocating a `Vec` or resolving any abilities.
            let check_printed = db.has_block_start_ability(source_cid);
            let gained_slice = if has_any_gained {
                game_state.gained_card_abilities.get(&source_cid)
            } else {
                None
            };
            if !check_printed && gained_slice.is_none() {
                continue;
            }
            if check_printed {
                if let Some(source_card) = db.get_card(source_cid) {
                    for ability in source_card.resolved_abilities() {
                        if locks(&ability, Some(player)) {
                            return true;
                        }
                    }
                }
            }
            if let Some(gained) = gained_slice {
                for ability in gained {
                    if locks(ability, Some(player)) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// Returns true if `existing_card` (the member already on the stage area)
/// prevents a baton touch by `incoming_card_id` — i.e. it has a
/// `cannot_baton_touch` restriction that is not excluded by the incoming
/// card's groups. Single source of truth shared by hand-play validation,
/// double-baton play, and action generation.
///
/// Callers that test many incoming cards against the SAME member should build
/// a [`BatonTouchProtection`] once instead — see its docs for why.
pub fn has_cannot_baton_touch_protection(
    card_db: &CardDatabase,
    incoming_card_id: i16,
    existing_card: &crate::card::Card,
) -> bool {
    BatonTouchProtection::of(existing_card).blocks(card_db, incoming_card_id)
}

/// Canonical group list — exactly the groups recognized by
/// `card_series_matches_group`. ONE definition: probing loops (e.g. the
/// different_group_names filter in move_cards.rs) iterate this instead of
/// re-hardcoding the names.
pub const KNOWN_GROUPS: [&str; 5] = ["μ's", "Aqours", "虹ヶ咲", "Liella!", "蓮ノ空"];

/// Units that are a GROUP in their own right, and therefore do not inherit the
/// franchise group their `series` line names.
///
/// 『Saint Snow』 is the case the rulebook answers: official QA Q303 rules that
/// 「『Saint Snow』は『Aqours』ではないグループであるため」, yet every Saint Snow
/// card prints `series: ラブライブ！サンシャイン!!` — the same line
/// [`card_series_matches_group`] reads to answer 「Aqours」. A series-only
/// matcher cannot tell コワレヤスキ from SELF CONTROL!!.
///
/// Composite units are matched per component, so `Aqours/Saint Snow`
/// (PL!S-bp5-023-L Awaken the power) is a member too: the card is Aqours AND
/// Saint Snow, which makes it not 「Aqoursのみ」.
///
/// Deliberately a short explicit list rather than a heuristic. Every other
/// sub-unit in the corpus (Printemps, BiBi, lily white, CYaRon！, AZALEA,
/// Guilty Kiss, スリーズブーケ, DOLLCHESTRA, みらくらぱーく！, A-RISE) IS a
/// refinement of its franchise group — Q302 rules exactly that for Aqours —
/// and treating them as separate groups would break 「『Aqours』のみ」 for every
/// Aqours live card.
pub const STANDALONE_GROUP_UNITS: [&str; 1] = ["Saint Snow"];

/// Does this printed `unit` name a group of its own (see
/// [`STANDALONE_GROUP_UNITS`]) that is not in `allowed`?  Composite units
/// are split on `/` first. This is the unit half of
/// [`card_has_group_outside`]'s exclusivity test.
fn unit_names_own_group_outside(unit: &str, allowed: &[String]) -> bool {
    unit.split('/').map(str::trim).any(|part| {
        STANDALONE_GROUP_UNITS.contains(&part) && !allowed.iter().any(|a| a.as_str() == part)
    })
}

/// Does `card_id` belong to a group OUTSIDE `allowed`?
///
/// This is the exclusivity half of a 「〜のみ」 clause, and it is deliberately
/// separate from [`card_matches_group_str`] — which answers *membership*.
///
/// Official QA Q303: 「自分のライブカード置き場にあるカードが『Aqours』のみ」
/// is NOT satisfied when the zone holds `PL!S-bp5-023-L Awaken the power`
/// (unit `Aqours/Saint Snow`), because 「『Saint Snow』は『Aqours』ではない
/// グループである」.  Meanwhile Q302 says a 『Guilty Kiss』 live card DOES
/// satisfy it: a sub-unit is a refinement of its franchise group, not a second
/// group.
///
/// The two rulings therefore need a notion of "the groups a card belongs to":
///
/// * its canonical franchise groups ([`CANONICAL_GROUPS`], resolved through the
///   same series/name/unit matching every other group test uses), plus
/// * any group its printed `unit` names as a group of its own
///   ([`STANDALONE_GROUP_UNITS`]).
///
/// A sub-unit is NOT in that set — that is exactly what Q302 establishes — so
/// コワレヤスキ's group set is `{Aqours}` and it passes 「Aqoursのみ」, while
/// SELF CONTROL!!'s is `{Aqours, Saint Snow}` and it does not.
pub fn card_has_group_outside(
    card_db: &CardDatabase,
    card_id: i16,
    allowed: &[String],
) -> bool {
    let Some(card) = card_db.get_card(card_id) else {
        return false;
    };
    // Exclusivity is only meaningful when the clause names a FRANCHISE group or
    // a standalone group. 「すべて『Printemps』」 / 「すべて『BiBi』」 name a
    // sub-unit, and every card in a sub-unit clause is judged against that
    // sub-unit alone — asking whether it also belongs to μ's would reject every
    // Printemps card, which is not what those clauses say. The distinction is
    // exactly Q302's: a sub-unit refines its group rather than competing with it.
    let allowed_names_a_group = allowed.iter().any(|a| {
        CANONICAL_GROUPS.contains(&a.as_str()) || STANDALONE_GROUP_UNITS.contains(&a.as_str())
    });
    if !allowed_names_a_group {
        return false;
    }
    // Canonical franchise groups this card belongs to, minus the allowed ones.
    for g in CANONICAL_GROUPS {
        if !allowed.iter().any(|a| a.as_str() == g)
            && card_matches_group_str_card(card_db, card, card_id, g)
        {
            return true;
        }
    }
    // Units that are groups in their own right, likewise minus the allowed ones.
    unit_names_own_group_outside(card.unit.as_deref().unwrap_or(""), allowed)
}

fn card_series_matches_group(series: &str, group: &str) -> bool {
    if group == "μ's" {
        // For μ's, check each series line individually to handle multi-series
        // joint cards (e.g. LL-bp3-001-R+ 園田海未&津島善子&天王寺璃奈 whose
        // series includes a bare "ラブライブ！" line among other group lines).
        return series.split('\n').any(|line| {
            line.contains("ラブライブ！")
                && !line.contains("サンシャイン")
                && !line.contains("虹ヶ咲")
                && !line.contains("スーパースター")
                && !line.contains("蓮ノ空")
        });
    }
    match group {
        "Aqours" => series.contains("サンシャイン"),
        "虹ヶ咲" => series.contains("虹ヶ咲"),
        "Liella!" => series.contains("スーパースター"),
        "蓮ノ空" => series.contains("蓮ノ空"),
        _ => false,
    }
}

pub fn card_group_options(card_db: &CardDatabase, card_id: i16) -> Vec<String> {
    let Some(card) = card_db.get_card(card_id) else {
        return Vec::new();
    };
    let mut options = Vec::new();
    for group in KNOWN_GROUPS {
        if card_matches_group_str(card_db, card_id, Some(group)) {
            options.push(group.to_string());
        }
    }
    if !card.group.is_empty() && !options.iter().any(|g| g == card.group.as_ref()) {
        options.push(card.group.to_string());
    }
    for ability_ref in &card.abilities {
        // Borrow, don't own — read-only effect field checks.
        let ability_owned;
        let ability = crate::resolve_ability!(ability_ref, ability_owned);
        let Some(ref effect) = ability.effect else {
            continue;
        };
        if effect.action != ActionType::SetCardIdentity {
            continue;
        }
        let Some(identities) = effect.identities_any() else {
            continue;
        };
        for identity in identities {
            if !identity.is_empty() && !options.iter().any(|g| g == identity) {
                options.push(identity.clone());
            }
        }
    }
    options
}

pub fn max_distinct_group_names(
    card_db: &CardDatabase,
    cards: &[i16],
    allowed_groups: Option<&[String]>,
) -> usize {
    let group_sets: Vec<Vec<String>> = cards
        .iter()
        .filter_map(|&card_id| {
            let options = card_group_options(card_db, card_id)
                .into_iter()
                .filter(|_group| {
                    allowed_groups.is_none_or(|allowed| {
                        allowed.iter().any(|candidate| {
                            card_matches_group_str(card_db, card_id, Some(candidate.as_str()))
                        })
                    })
                });
            let options: Vec<String> = options.collect();
            (!options.is_empty()).then_some(options)
        })
        .collect();
    let distinct = max_distinct_names(&group_sets).distinct;
    log::debug!(
        "[DISTINCT_GROUPS] cards={:?} allowed={:?} options={:?} distinct={}",
        cards,
        allowed_groups,
        group_sets,
        distinct
    );
    distinct
}

pub fn card_matches_characters(
    card_db: &CardDatabase,
    card_id: i16,
    characters: Option<&[String]>,
) -> bool {
    card_matches_characters_for(card_db.get_card(card_id), characters)
}

/// `_for` twin of [`card_matches_characters`] taking the already-looked-up
/// card (E5): `CardFilter::matches` probes the DB once per candidate, so the
/// characters check must not re-probe by id. `card_name_parts` is exactly
/// `name_key.split('&')`, so splitting the threaded card is equivalent.
pub fn card_matches_characters_for(
    card: Option<&Card>,
    characters: Option<&[String]>,
) -> bool {
    match characters {
        Some(names) if !names.is_empty() => {
            // Needles are canonicalised once, at generation time
            // (`parser_utils.squash_name_needles`), and `get_card_names` returns
            // `name_key` parts, so both sides are raw strings. This used to run
            // `normalize_name` over every needle per call — one allocation each,
            // 3 names x 20 candidates = 60 allocations to filter one zone.
            card.is_some_and(|c| {
                names
                    .iter()
                    .any(|cn| c.name_key.split('&').any(|part| part.contains(cn.as_str())))
            })
        }
        _ => true,
    }
}

pub fn card_matches_cost_limit(
    card_db: &CardDatabase,
    card_id: i16,
    cost_limit: Option<u8>,
) -> bool {
    card_matches_cost_limit_op(card_db, card_id, cost_limit, None)
}

pub fn card_matches_cost_limit_op(
    card_db: &CardDatabase,
    card_id: i16,
    cost_limit: Option<u8>,
    comparison: Option<&str>,
) -> bool {
    card_matches_cost_limit_op_for(card_db.get_card(card_id), cost_limit, comparison)
}

/// `_for` twin of [`card_matches_cost_limit_op`] taking the already-looked-up
/// card — see [`card_matches_type_for`] for why. `matches` calls this three
/// times (`cost_limit`, `cost_limit_min`, `cost_limit_max`), so it was three
/// probes of the same key.
#[inline]
pub fn card_matches_cost_limit_op_for(
    card: Option<&crate::core::card::Card>,
    cost_limit: Option<u8>,
    comparison: Option<&str>,
) -> bool {
    card_matches_cost_limit_op_for_mods(card, 0, cost_limit, comparison, None)
}

/// [`card_matches_cost_limit_op_for`] with effective (modifier-applied) cost
/// when `mods` is supplied (E2): the same clause must answer the same way in
/// `CardFilter` and in the condition paths, so condition/effect callers that
/// hold the `GameModifiers` pass them instead of re-checking a gate after
/// the printed-cost match.
#[inline]
pub fn card_matches_cost_limit_op_for_mods(
    card: Option<&crate::core::card::Card>,
    id: i16,
    cost_limit: Option<u8>,
    comparison: Option<&str>,
    mods: Option<&crate::core::game_modifiers::GameModifiers>,
) -> bool {
    match cost_limit {
        Some(limit) => card
            .and_then(|c| {
                // Use score for live cards, cost for members
                c.cost.or(c.score)
            })
            .map(|value| {
                let value = mods.map_or(value, |m| m.effective_cost(id, value));
                compare_with_operator(comparison.unwrap_or("<="), value, limit)
                    // "min" is a card-text-only spelling of ">=" that the
                    // canonical table does not carry, so it is mapped here.
                    .or_else(|| (comparison == Some("min")).then_some(value >= limit))
                    // An operator this engine does not know keeps the `<=`
                    // reading: a cost cap defaults to a ceiling.
                    .unwrap_or(value <= limit)
            })
            .unwrap_or(false),
        None => true,
    }
}

pub fn card_matches_heart_colors(
    card_db: &CardDatabase,
    card_id: i16,
    heart_colors: &[String],
) -> bool {
    if heart_colors.is_empty() {
        return true;
    }
    let card = card_db.get_card(card_id);
    if card.is_none() {
        // Fail CLOSED for an id absent from the database (including the -1 empty-slot
        // sentinel): an unknown card cannot be shown to carry a printed heart, so it
        // must not satisfy a heart-colour predicate. The old `is_none_or` accepted it,
        // which let a stale/invalid id inflate any 「heartNNを持つ」 count.
        log::debug!(
            "[HEART_COLOR_MATCH] unknown card id={} -> false (fail closed)",
            card_id
        );
    }
    card_matches_heart_colors_for(card, heart_colors)
}

/// `_for` twin of [`card_matches_heart_colors`] taking the already-looked-up
/// card (E5). `None` (id absent) fails closed, matching the wrapper.
pub fn card_matches_heart_colors_for(card: Option<&Card>, heart_colors: &[String]) -> bool {
    if heart_colors.is_empty() {
        return true;
    }
    let Some(card) = card else {
        return false;
    };
    let result = heart_colors.iter().any(|color| {
        let hc = parse_heart_color(color);
        card.base_heart.as_ref().map_or(
            card.need_heart
                .as_ref()
                .is_some_and(|need| need.hearts.contains_key(&hc)),
            |base| base.hearts.contains_key(&hc),
        )
    });
    result
}

/// Does this card hold any of `wanted` as a PRINTED blade heart?
///
/// Blade hearts live in `Card::blade_heart`, which is a different pool from the
/// `base_heart` that `card_matches_heart_colors` reads. A condition naming a
/// blade-heart ICON — 「{{blade_heart05.png|b_heart05}}を持つカードが5枚以上」
/// (PL!-bp8-022-L) — must therefore NOT go through the ordinary heart filter:
/// `b_heart05` parses to `Heart05`, so the filter would silently count cards
/// with a printed BASE heart05 instead, and pass on the wrong set.
///
/// Orange (`b_heart08`) additionally has a GRANT path — Snow halation ab#0 hands
/// it to cost<=4 members that have no blade heart — so the caller passes
/// `orange_grant` for that colour only.
///
/// A card that prints a blade heart of a DIFFERENT colour never qualifies, and
/// never picks up the orange grant either: the grant only reaches members that
/// have no blade heart at all.
pub fn card_holds_blade_heart_color(
    card_db: &CardDatabase,
    card_id: i16,
    wanted: &[crate::card::HeartColor],
    orange_grant: bool,
) -> bool {
    let Some(card) = card_db.get_card(card_id) else {
        return false;
    };
    if let Some(ref bh) = card.blade_heart {
        return bh.hearts.keys().any(|c| wanted.contains(c));
    }
    orange_grant
        && wanted.contains(&crate::card::HeartColor::Orange)
        && card.is_member()
        && card.cost.unwrap_or(0) <= 4
}

/// ver.1.09 (PL!-bp8-023 Snow halation ab#0/ab#1): does this card count as
/// holding the orange blade heart (b_heart08)?
///
/// Kept as the named predicate the Snow halation tests call, but it is now a
/// thin wrapper: [`card_holds_blade_heart_color`] owns the rule, so the printed
/// case and the granted case can never drift apart from the other colours.
pub fn card_has_orange_blade_heart(
    card_db: &CardDatabase,
    card_id: i16,
    grant_active: bool,
) -> bool {
    card_holds_blade_heart_color(
        card_db,
        card_id,
        &[crate::card::HeartColor::Orange],
        grant_active,
    )
}

/// Rule 2.1.1.4 — the legal set for a player CHOOSING a heart colour is
/// 桃/赤/黄/緑/青/紫.  Orange can never be chosen, and the wildcard `all` icon
/// is not a colour to choose either (rule 8.3.16.1.1 converts it later).
///
/// Official QA **Q286**: 「能力で「好きなハートの色」を選ぶとき[橙ハート]を選ぶ
/// ことはできますか？」 → いいえ。
///
/// This is a filter, not a parser: every `SelectHeartColor` prompt funnels its
/// candidate list through it so no future card text can offer a colour the
/// rules forbid.
pub fn is_choosable_heart_color(token: &str) -> bool {
    matches!(
        parse_heart_color(token),
        crate::card::HeartColor::Heart01
            | crate::card::HeartColor::Heart02
            | crate::card::HeartColor::Heart03
            | crate::card::HeartColor::Heart04
            | crate::card::HeartColor::Heart05
            | crate::card::HeartColor::Heart06
    )
}

/// Like `card_matches_heart_colors` but uses AND logic: card must have ALL listed
/// heart colors, not just any one. Used when `require_all_heart_colors` is true.
pub fn card_matches_all_heart_colors(
    card_db: &CardDatabase,
    card_id: i16,
    heart_colors: &[String],
) -> bool {
    if heart_colors.is_empty() {
        return true;
    }
    let card = card_db.get_card(card_id);
    if card.is_none() {
        // Fail CLOSED, matching `card_matches_heart_colors`: an id absent from the
        // database cannot be shown to hold ALL named hearts. The old `is_none_or`
        // accepted it, so an unknown id satisfied every require-all predicate.
        log::debug!(
            "[ALL_HEART_COLOR_MATCH] unknown card id={} -> false (fail closed)",
            card_id
        );
    }
    card_matches_all_heart_colors_for(card, heart_colors)
}

/// `_for` twin of [`card_matches_all_heart_colors`] taking the
/// already-looked-up card (E5). `None` (id absent) fails closed.
pub fn card_matches_all_heart_colors_for(card: Option<&Card>, heart_colors: &[String]) -> bool {
    if heart_colors.is_empty() {
        return true;
    }
    let Some(card) = card else {
        return false;
    };
    let result = heart_colors.iter().all(|color| {
        let hc = parse_heart_color(color);
        card.base_heart.as_ref().map_or(
            card.need_heart
                .as_ref()
                .is_some_and(|need| need.hearts.contains_key(&hc)),
            |base| base.hearts.contains_key(&hc),
        )
    });
    result
}

/// Compare a canonical `name_key` against a possibly uncanonical name needle
/// without allocating. Whitespace and full-width '＆' are the only differences
/// the parser's `needle_key` canonicalisation can leave between the two sides.
pub(crate) fn eq_canonical_name(canonical: &str, needle: &str) -> bool {
    let mut a = canonical
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == '＆' { '&' } else { c });
    let mut b = needle
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| if c == '＆' { '&' } else { c });
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some(x), Some(y)) if x == y => {}
            _ => return false,
        }
    }
}

pub fn card_matches_name_constraint(
    card_db: &CardDatabase,
    card_id: i16,
    name_constraint: Option<&str>,
) -> bool {
    match name_constraint {
        Some(name) => {
            // `get_card_names` returns `name_key` parts and the needle is
            // canonicalised at generation time, so this is a raw comparison.
            // The needle used to be re-normalised here — one allocation per
            // call, rebuilding a string the corpus already had.
            card_db
                .get_card_names(card_id)
                .iter()
                .any(|cn| *cn == name)
        }
        None => true,
    }
}

/// Result of computing the maximum distinct name count across a set of cards,
/// where each multi-name card contributes exactly ONE of its constituent names
/// (the player chooses optimally).  Computed exactly via bitmask DP.
#[derive(Debug, Copy, Clone)]
pub struct DistinctNamesResult {
    /// Maximum number of distinct names achievable by choosing one name per card.
    pub distinct: usize,
    /// Whether a collision-free assignment exists (all cards can pick a unique name).
    pub collision: bool,
}

/// Optimal search for the best name assignment across cards.
///
/// Each entry in `name_sets` is the list of constituent names for one card
/// (multi-name cards produce multiple entries via get_card_names, single-name
/// cards produce one entry). Picks exactly one name per card.
///
/// Exact algorithm: layered bitmask DP over the deduplicated name universe
/// with domination pruning (a mask that is a superset of another always
/// yields an equal-or-better final count, so non-maximal masks are dropped).
/// This replaces the previous exhaustive DFS (exponential in cards, cloning a
/// HashSet per node) and the >12-card greedy fallback that provably
/// undercounted. Greedy survives only as a safety net for pathological
/// universes (> 128 unique names, where the bitmask no longer fits).
pub fn max_distinct_names<S: AsRef<str>, C: AsRef<[S]>>(name_sets: &[C]) -> DistinctNamesResult {
    if name_sets.is_empty() {
        return DistinctNamesResult {
            distinct: 0,
            collision: false,
        };
    }
    // A card with no names means no complete assignment exists — mirrors the
    // degenerate behavior of the old DFS (zero leaves reached).
    if name_sets.iter().any(|ns| ns.as_ref().is_empty()) {
        return DistinctNamesResult {
            distinct: 0,
            collision: true,
        };
    }

    // Map the name universe to bit positions; build each card's option mask.
    //
    // A `SmallVec` + linear find, not a `HashMap`: the caller is a condition
    // evaluation, the universe is at most (cards × names) = 9 entries on the
    // stage and 18 on a full board, so hashing every probe costs more than
    // scanning nine `&str`s — and this removed the map's allocation, which was
    // paid on every evaluation of a name-distinct condition.
    let mut ids: SmallVec<[(&str, u32); 16]> = SmallVec::new();
    let mut option_masks: SmallVec<[u128; 8]> = SmallVec::new();
    let mut universe_len = 0u32;
    for names in name_sets {
        let mut mask = 0u128;
        for name in names.as_ref() {
            let name = name.as_ref();
            let id = match ids.iter().find(|(n, _)| *n == name) {
                Some(&(_, id)) => id,
                None => {
                    // Checked BEFORE the shift: the 129th unique name would
                    // get id 128, and `1u128 << 128` panics in debug / aliases
                    // bit 0 in release - the post-loop guard could never see
                    // it.
                    if universe_len as usize >= u128::BITS as usize {
                        // Pathological universe — bitmask DP impossible.
                        // First-fit greedy keeps the engine running but MAY
                        // UNDERCOUNT; say so loudly.
                        log::warn!(
                            "max_distinct_names: more than {} unique names; \
                             falling back to greedy (result may undercount)",
                            u128::BITS
                        );
                        return max_distinct_names_greedy(name_sets);
                    }
                    let id = universe_len;
                    universe_len += 1;
                    ids.push((name, id));
                    id
                }
            };
            mask |= 1u128 << id;
        }
        option_masks.push(mask);
    }

    let n_cards = option_masks.len();
    // Frontier = antichain of maximal reachable picked-masks. Inline: a stage
    // name check is 3 cards × 3 names, so the frontier stays in the SmallVec.
    let mut frontier: SmallVec<[u128; 16]> = SmallVec::new();
    frontier.push(0u128);
    for mask in &option_masks {
        let mut next: SmallVec<[u128; 16]> = SmallVec::with_capacity(frontier.len());
        for &f in &frontier {
            // Each candidate extends the frontier mask by one of the card's names.
            let mut rest = *mask;
            while rest != 0 {
                let bit = rest & (!rest + 1); // lowest set bit
                rest &= !bit;
                next.push(f | bit);
            }
        }
        prune_dominated(&mut next);
        frontier = next;
    }

    let best = frontier
        .iter()
        .map(|m| m.count_ones() as usize)
        .max()
        .unwrap_or(0);
    let collision_free_exists = frontier
        .iter()
        .any(|m| m.count_ones() as usize == n_cards);
    DistinctNamesResult {
        distinct: best,
        collision: !collision_free_exists,
    }
}

/// Removes any mask that is a strict subset of another mask in the list.
/// Dominated masks can never lead to a better outcome (picking a superset now
/// dominates every future continuation), so they are safe to drop.
fn prune_dominated(masks: &mut SmallVec<[u128; 16]>) {
    masks.sort_unstable();
    masks.dedup();
    let mut kept: SmallVec<[u128; 16]> = SmallVec::with_capacity(masks.len());
    'outer: for &m in masks.iter() {
        for &k in kept.iter() {
            if k & m == m {
                continue 'outer; // m ⊆ k → dominated
            }
        }
        // m may dominate entries already kept.
        // SmallVec's `retain` hands the closure `&mut u128` (Vec hands `&u128`).
        kept.retain(|k| m & *k != *k);
        kept.push(m);
    }
    *masks = kept;
}

/// First-fit greedy fallback. Correct only when a collision-free assignment
/// exists trivially; otherwise the distinct count can be an undercount.
fn max_distinct_names_greedy<S: AsRef<str>, C: AsRef<[S]>>(name_sets: &[C]) -> DistinctNamesResult {
    let mut seen: HashSet<&str> = HashSet::default();
    let mut had_collision = false;
    for names in name_sets {
        let mut picked = false;
        for name in names.as_ref() {
            if seen.insert(name.as_ref()) {
                picked = true;
                break;
            }
        }
        if !picked {
            // All names already in set — take the first (already seen).
            if let Some(first) = names.as_ref().first() {
                seen.insert(first.as_ref());
            }
            had_collision = true;
        }
    }
    DistinctNamesResult {
        distinct: seen.len(),
        collision: had_collision,
    }
}

