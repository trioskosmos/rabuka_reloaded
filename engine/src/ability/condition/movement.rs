use super::ConditionContext;
use crate::ability::enums::ZoneId;
use crate::ability::util::{self, compare_counts};
use crate::card::{CardProperty, Condition, HeartColor, TriggerEvent};
use crate::core::constants::CountCast;
use crate::HashSet;
use smallvec::SmallVec;
#[cfg(feature = "no_std")]
use alloc::{
    string::{String, ToString},
    vec::Vec,
};

/// One turn-movement event vs a movement condition's zone/cause asks (E1).
/// Was hand-copied in three filters in `resolve_moved_cards_source` with one
/// deliberate divergence: the fallback `result` filter passes
/// `empty_src_ok=false` (an empty requested source matches nothing there),
/// the primary filters pass `true`. Cause rule is identical everywhere:
/// a self-target condition without self-effect-only accepts any cause.
fn tm_event_matches(
    m: &crate::types::MovementEvent,
    source_zone: &str,
    dest_zone: &str,
    self_target: bool,
    require_self_effect: bool,
    target_id: Option<&str>,
    empty_src_ok: bool,
) -> bool {
    let src_ok = (empty_src_ok && source_zone.is_empty()) || m.source_zone.matches_source(source_zone);
    let cause_ok = (self_target && !require_self_effect)
        || target_id.is_some_and(|tid| m.cause_player_id == tid);
    src_ok && cause_ok && m.dest_zone.matches_dest(dest_zone)
}

/// Which leg of the preceding-moved pool chain produced the cards
/// (X6 typed evidence — was the `source_leg` string re-derived from
/// the same three sources at each reader).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MovedPoolLeg {
    /// Resolver trigger context (`moved_cards`), live first.
    Ctx,
    /// Enqueue-time snapshot (`entry_trigger_moved_cards`), terminal
    /// even when empty (A8/D105).
    Snapshot,
    /// Global live batch (`recently_moved_cards`), snapshot absent.
    Global,
    /// No source had anything recorded.
    None,
}

impl MovedPoolLeg {
    /// Stable names for the `[MOVED_SOURCE]` trace (unchanged).
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            MovedPoolLeg::Ctx => "ctx",
            MovedPoolLeg::Snapshot => "snapshot",
            MovedPoolLeg::Global => "global",
            MovedPoolLeg::None => "none",
        }
    }
}

/// The preceding-moved pool, captured once with its provenance (X6).
#[derive(Debug, Clone)]
pub(crate) struct MovedPoolEvidence {
    pub cards: SmallVec<[i16; 8]>,
    pub leg: MovedPoolLeg,
    /// An enqueue snapshot was recorded (terminal even when empty).
    /// Distinct from the leg: with ctx cards live the leg is `Ctx`
    /// whether or not a snapshot also exists, and the M1d gate in
    /// `resolve_moved_cards_source` needs the snapshot fact itself.
    pub has_snapshot: bool,
}

/// Per-card filter inputs for the moved-source predicate (X7): the
/// closure in `resolve_moved_cards_source` captured all of these;
/// bundling them lets the predicate live in `moved_card_passes`.
pub(crate) struct MovedCardFilter<'a> {
    pub condition: &'a Condition,
    pub card_type: &'a str,
    pub hc: &'a [String],
    pub negate: bool,
    pub wants_blade_heart_prop: bool,
    pub wants_no_blade_heart: bool,
    pub is_new_movement: bool,
    pub dest_zone: &'a Option<String>,
    pub placement_only_zone: Option<&'a str>,
    pub moved_group_name: Option<&'a str>,
}

impl<'a> ConditionContext<'a> {
    /// Typed fact about `cid` from the current `recently_moved` batch.
    ///
    /// This is the read side of the separation: the batch records
    /// `(card_id, owner_seat, from, to)` when the move happens, so a watcher
    /// asks "did SEAT's card go TO the waitroom" instead of inferring either
    /// half from where the card happens to sit now. That inference is what let
    /// P1's 葉月恋 fire on a P2 card, and on a card placed into the SUCCESS
    /// LIVE ZONE.
    ///
    /// `None` when the batch has no entry (a fixture that seeded ids without
    /// moving anything); the last entry wins, because a copy id can
    /// legitimately move more than once in a batch.
    ///
    /// A8/D106: a present enqueue snapshot is terminal — `cid` absent from
    /// it yields `None` without consulting the global batch, whose facts
    /// may describe a later batch. The global fallback now only serves
    /// entries with no typed snapshot recorded (fixture/manual setups),
    /// mirroring `preceding_moved_pool`'s `Some`-terminal rule (D105).
    fn moved_fact(&self, cid: i16) -> Option<crate::types::MovedCard> {
        // Enqueue-time snapshot first: when two watchers (e.g. 2x 葉月恋)
        // trigger on the same mill and the first returns a card to hand, the
        // live batch now describes a hand move — the second watcher MUST still
        // see the typed fact from when it triggered.
        if let Some(entries) = self
            .game_state
            .ability_queue
            .current_entry()
            .and_then(|e| e.trigger_moved_typed.as_ref())
        {
            return entries.iter().rev().find(|m| m.card_id == cid).copied();
        }
        self.game_state
            .recently_moved_typed()
            .and_then(|entries| entries.iter().rev().find(|m| m.card_id == cid).copied())
    }

    /// E1: THE preceding-moved pool resolution, shared by every
    /// `preceding_moved` reader (this file's legacy branch, `moved_card_pool`
    /// in card.rs, and the card_count preceding-moved count). Was hand-copied
    /// in three places with one divergence: when BOTH the enqueue snapshot
    /// and the global batch were present, card.rs/card_count.rs preferred the
    /// global while this file preferred the snapshot. The snapshot wins —
    /// it is the batch that ENQUEUED this entry; the global may already
    /// describe a later batch (two watchers on one mill: the first watcher's
    /// return overwrites the global before the second resolves — the same
    /// hazard `moved_fact` above documents).
    pub(crate) fn preceding_moved_pool(&self) -> SmallVec<[i16; 8]> {
        self.preceding_moved_pool_evidence().cards
    }

    /// The pool chain captured ONCE as typed evidence (X6): which leg
    /// produced the cards, plus whether an enqueue snapshot exists at
    /// all — the M1d gate in `resolve_moved_cards_source` needs the
    /// snapshot fact even when the leg is `Ctx` (ctx cards live, a
    /// snapshot may or may not also be recorded), which the leg alone
    /// cannot express. Replaces the `source_leg` string re-derived
    /// from the same three sources at each reader.
    pub(crate) fn preceding_moved_pool_evidence(&self) -> MovedPoolEvidence {
        if !self.moved_cards.is_empty() {
            return MovedPoolEvidence {
                cards: self.moved_cards.iter().copied().collect(),
                leg: MovedPoolLeg::Ctx,
                has_snapshot: self.game_state.entry_trigger_moved_cards().is_some(),
            };
        }
        let enqueued = self.game_state.entry_trigger_moved_cards();
        match &enqueued {
            // A8/D105: `Some` is terminal, even when empty — the entry
            // recorded its trigger batch, and an empty one means no card
            // moved for THIS entry. Resurrecting the global batch here
            // read a later, unrelated batch (the divergence
            // `resolve_moved_cards_source` already refused for its
            // new-movement path). `None` (no entry / no batch recorded —
            // fixture and manual setups) keeps the global fallback.
            Some(ev) => MovedPoolEvidence {
                cards: ev.iter().copied().collect(),
                leg: MovedPoolLeg::Snapshot,
                has_snapshot: true,
            },
            None => match self.game_state.recently_moved_cards() {
                Some(g) => MovedPoolEvidence {
                    cards: g.iter().copied().collect(),
                    leg: MovedPoolLeg::Global,
                    has_snapshot: false,
                },
                None => MovedPoolEvidence {
                    cards: SmallVec::new(),
                    leg: MovedPoolLeg::None,
                    has_snapshot: false,
                },
            },
        }
    }

    pub(crate) fn resolve_moved_cards_source(
        &self,
        condition: &Condition,
        is_new_movement: bool,
        card_type: &str,
        hc: &[String],
        count: u8,
    ) -> bool {
        let card_db = &self.game_state.card_database;
        let negate = condition.get_negation().unwrap_or(false);
        let card_prop = condition.get_card_property();
        let wants_blade_heart_prop = card_prop == Some(CardProperty::HasBladeHeart);
        // 「ブレードハートを持たない」 is a PROPERTY (∃¬prop), not the clause
        // negation `negate` encodes (¬∃prop). It used to be invisible here
        // because only `HasBladeHeart` was recognised, so a no-blade-heart
        // filter on the moved set rejected nothing (PL!N-bp8-030-L).
        let wants_no_blade_heart = card_prop == Some(CardProperty::NoBladeHeart);
        // Source of moved card IDs: for the new format (source=zone+dst),
        // query turn_movements for all matching zone-transition events
        // this turn. For the old format (preceding_moved), use the
        // enqueue-time snapshot or recently_moved_cards.
        let source_zone = condition.get_source().unwrap_or("");
        // Build moved_source: for new format (source=zone+dst), prefer
        // turn_movements (has zone/player metadata for filtering).  When
        // turn_movements has any data, trust its filtered result (empty
        // means no matching events for this player/zone — still correct).
        // Only fall back to the trigger-context card IDs when
        // turn_movements is completely empty (e.g. manual test setup).
        let moved_source: SmallVec<[i16; 8]> = if is_new_movement {
            self.moved_source_new_format(condition, source_zone)
        } else {
            self.preceding_moved_pool()
        };
        // When self_target, restrict to the activating card only —
        // don't check ALL moved cards. Applies to all source formats.
        let moved_source = self.restrict_self_target(condition, moved_source);
        // Owner gate for 「自分のカードが…」 / 「相手のカードが…」
        // (full rationale in `apply_moved_owner_gate`).
        let moved_source = self.apply_moved_owner_gate(condition, moved_source);
        // Determine destination zone for zone-transition filtering.
        let dest_zone: Option<String> = Self::moved_dest_zone(condition);
        let moved_group_name = condition
            .get_group_names()
            .and_then(|g| g.first().map(|s| s.as_str()));
        // 「〜に置かれる」 placement-only zone (full rationale in
        // `placement_only_zone_of`).
        let placement_only_zone: Option<&str> = Self::placement_only_zone_of(condition);
        let moved_filter = MovedCardFilter {
            condition,
            card_type,
            hc,
            negate,
            wants_blade_heart_prop,
            wants_no_blade_heart,
            is_new_movement,
            dest_zone: &dest_zone,
            placement_only_zone,
            moved_group_name,
        };
        let moved_ids = moved_source
            .iter()
            .filter(|&&cid| self.moved_card_passes(cid, &moved_filter))
            .copied()
            .collect::<Vec<i16>>();
        // unit:"types" → count DISTINCT blade-heart colors among the moved member
        // cards (G18: "…の中に2種類以上のブレードハートの色がある場合"), not card count.
        let unit_is_types = condition.get_unit() == Some("types");
        let actual: u8 = if unit_is_types {
            let mut colors: HashSet<HeartColor> = HashSet::default();
            for &cid in &moved_ids {
                if let Some(card) = card_db.get_card(cid) {
                    if let Some(ref bh) = card.blade_heart {
                        for color in bh.hearts.keys() {
                            colors.insert(*color);
                        }
                    }
                }
            }
            colors.len().u8_count()
        } else {
            moved_ids.len().u8_count()
        };
        // negation for the count comparison only applies when card_property is not
        // driving the per-card filter (handled above). For pure count negation
        // ("ない場合" style), flip the compare result.
        let op = condition.get_operator().unwrap_or(">=");
        let passed = compare_counts(Some(op), actual, count);
        let result = if wants_blade_heart_prop {
            // Per-card negation already applied in the filter above
            passed
        } else if negate {
            !passed
        } else {
            passed
        };
        log::debug!(
                "[PRECEDING_MOVED] target={:?} card_type={:?} prop={:?} hc={:?} negate={} actual={} ids={:?} op={:?} count={} -> {}",
                condition.get_target(),
                card_type,
                condition.get_card_property(),
                hc,
                negate,
                actual,
                moved_ids,
                condition.get_operator(),
                count,
                result
            );
        result
    }

    /// New-format moved-source selection (X7 extraction): the
    /// evidence-backed event-cards branch (turn-log single pass +
    /// M1d gate) and the turn-wide fallback when the pool is empty
    /// but the turn log is populated.
    fn moved_source_new_format(
        &self,
        condition: &Condition,
        source_zone: &str,
    ) -> SmallVec<[i16; 8]> {
        let dest_zone = condition.get_destination().unwrap_or("");
        let target = condition.get_target().unwrap_or("self");
        let target_id = self
            .try_resolve_condition_player(target)
            .map(|p| p.id.as_str());
        // Single sourcing chain captured once as typed evidence
        // (X6): ctx → enqueue snapshot (terminal, even empty —
        // A8/D105, so an empty snapshot yields empty event_cards
        // and falls through to the turn-wide branch below,
        // exactly as the old special case arranged) → global
        // batch. The leg feeds the [MOVED_SOURCE] trace and the
        // M1d gate; `has_snapshot` is the gate's snapshot fact.
        let MovedPoolEvidence {
            cards: event_cards,
            leg: source_leg,
            has_snapshot,
        } = self.preceding_moved_pool_evidence();
        if !event_cards.is_empty() {
            let require_self_effect = condition.get_self_effect_only().unwrap_or(false);
            let self_target = condition.get_self_target().unwrap_or(false);
            // Single pass over `turn_movements` replacing the old
            // per-event-card rescan (which also allocated a SmallVec
            // of that card's events per pooled id): `from_tm` (lenient
            // source match; event order and duplicates preserved) and
            // the per-card strict-match verdict for `result` are both
            // aggregated here. A pooled id with no turn-log event at
            // all records no verdict — the M1d gate in the `result`
            // filter below decides those, exactly as the old
            // empty-`tm` branch did.
            let mut from_tm: SmallVec<[i16; 8]> = SmallVec::new();
            let mut tm_any: SmallVec<[(i16, bool); 8]> = SmallVec::new();
            for m in &self.game_state.turn_movements {
                if !event_cards.contains(&m.moved_card_id) {
                    continue;
                }
                if tm_event_matches(m, source_zone, dest_zone, self_target, require_self_effect, target_id, true) {
                    from_tm.push(m.moved_card_id);
                }
                let strict = tm_event_matches(m, source_zone, dest_zone, self_target, require_self_effect, target_id, false);
                match tm_any.iter_mut().find(|(cid, _)| *cid == m.moved_card_id) {
                    Some(slot) => {
                        if strict {
                            slot.1 = true;
                        }
                    }
                    None => tm_any.push((m.moved_card_id, strict)),
                }
            }
            let result: SmallVec<[i16; 8]> = event_cards
                .iter()
                .filter(|&&cid| {
                    match tm_any.iter().find(|(c, _)| *c == cid) {
                        Some((_, any)) => *any,
                        None => {
                            // M1d gate: a pooled id with no typed movement
                            // fact is fixture seeding, not a placement —
                            // reject it when the turn log is populated.
                            // Production ids still pass via: the enqueue
                            // SNAPSHOT leg (ids snapshotted from typed facts
                            // at enqueue time — the batch itself is cleared
                            // after the first watcher resolves, Q358), a
                            // live typed-batch entry (facts may carry
                            // Unknown zones for unlogged post-live
                            // placements), or an entirely empty turn log
                            // (the fixture world).
                            // A8/D110: the typed-batch leg is now scoped to
                            // "no snapshot recorded" — with a snapshot the
                            // snapshot leg above is the terminal evidence
                            // source, so a later global batch cannot rescue
                            // an id the snapshot never recorded.
                            return source_leg == MovedPoolLeg::Snapshot
                                || self.game_state.turn_movements.is_empty()
                                || (!has_snapshot
                                    && self
                                        .game_state
                                        .recently_moved_typed
                                        .as_ref()
                                        .is_some_and(|typed| {
                                            typed.iter().any(|m| m.card_id == cid)
                                        }));
                        }
                    }
                })
                .copied()
                .collect();
            log::debug!(
                "[MOVED_SOURCE] new_format leg={} event_cards={} from_tm={} result={} source_zone={} dest_zone={} target={}",
                source_leg.as_str(), event_cards.len(), from_tm.len(), result.len(), source_zone, dest_zone, target_id.unwrap_or("<unresolvable>")
            );
            if !from_tm.is_empty() {
                from_tm
            } else {
                result
            }
        } else if !self.game_state.turn_movements.is_empty() {
            let require_self_effect = condition.get_self_effect_only().unwrap_or(false);
            let self_target = condition.get_self_target().unwrap_or(false);
            self.game_state
                .turn_movements
                .iter()
                .filter(|m| {
                    tm_event_matches(m, source_zone, dest_zone, self_target, require_self_effect, target_id, true)
                })
                .map(|m| m.moved_card_id)
                .collect()
        } else {
            SmallVec::new()
        }
    }

    /// Self-target restriction (X7 extraction): when `self_target`,
    /// restrict to the activating card only — don't check ALL moved
    /// cards. Applies to all source formats.
    fn restrict_self_target(
        &self,
        condition: &Condition,
        moved_source: SmallVec<[i16; 8]>,
    ) -> SmallVec<[i16; 8]> {
        if condition.get_self_target().unwrap_or(false) {
            self.activating_card_id
                .filter(|id| moved_source.contains(id))
                .map_or(smallvec::SmallVec::new(), |id| smallvec::smallvec![id])
        } else {
            moved_source
        }
    }

    /// Owner gate for 「自分のカードが…」 / 「相手のカードが…」 (X7
    /// extraction; long-form rationale lives on in the fn body).
    fn apply_moved_owner_gate(
        &self,
        condition: &Condition,
        moved_source: SmallVec<[i16; 8]>,
    ) -> SmallVec<[i16; 8]> {
        // The legacy `preceding_moved` path takes EVERY card that moved this
        // turn (the enqueue snapshot, else `recently_moved_cards`) and never
        // looked at `target`, so an 自動 watcher on `CardMoved → waitroom`
        // fired for the OPPONENT's card as well. Observed on the real-deck
        // arena sweep: the Q213 live-card eviction moved a p2 live card into
        // p2's waitroom, p1's 葉月恋 (PL!SP-bp5-005-R＋, 「自分のカードが1枚
        // 以上いずれかの領域から控え室に置かれるたび…それらのカードの中から1
        // 枚手札に加える」) was enqueued with `trigger_moved_cards=[<p2 card>]`,
        // this condition counted it as "moved", and the following
        // those_cards→hand move placed it into p1's hand — while
        // `remove_card_from_any_zone(p1, …)` found nothing to remove, because
        // the card was in p2's zones. The same physical card then sat in
        // `p1.hand` AND `p2.waitroom`.
        //
        // Only a POSITIVE ownership match on the OTHER player filters a card
        // out: `owner_of_card` returns None for an in-flight card (or one in a
        // deck), and those keep the historic behaviour. The anonymous `-1`
        // energy pseudo-card has no owner either and is skipped explicitly.
        if matches!(condition.get_target(), Some("self") | Some("opponent")) {
            // "opponent" derives from the ctx-known self seat (not ambient
            // gs master state, which is unset in plain ctx evaluation).
            let target_name = condition.get_target().unwrap_or("self");
            let target_player = if target_name == "opponent" {
                self.try_resolve_condition_opponent()
            } else {
                self.try_resolve_condition_player(target_name)
            };
            // Scratch (unresolvable) has no seat: `None` excludes every
            // card below instead of reading as seat 1 (the old ptr-eq
            // `else` branch) or passing the fixture-world unknown-owner
            // allowance (empty turn log) / the `-1` energy pseudo-card.
            let target_seat = target_player
                .and_then(|p| self.game_state.try_seat_index_by_id(&p.id));
            moved_source
                .into_iter()
                .filter(|&cid| {
                    let Some(target_seat) = target_seat else {
                        return false;
                    };
                    if cid < 0 {
                        // The anonymous energy pseudo-card has no owner.
                        return true;
                    }
                    // Typed fact first: the batch recorded WHOSE card this was
                    // at the moment it moved. Falling back to "where does it
                    // sit now" is only for fixtures that seed ids without
                    // moving anything.
                    self.moved_fact(cid)
                        .and_then(|m| m.owner_seat)
                        .or_else(|| self.game_state.locate_card(cid).map(|(seat, _)| seat))
                        .map_or_else(
                            // Unknown owner passes only in the fixture
                            // world (empty turn log). With a populated log
                            // an ownerless pooled id is seeding, not a
                            // placement — it must not satisfy either side's
                            // 「自分のカード」/「相手のカード」 gate.
                            || self.game_state.turn_movements.is_empty(),
                            |owner| owner == target_seat,
                        )
                })
                .collect::<SmallVec<[i16; 8]>>()
        } else {
            moved_source
        }
    }

    /// Destination zone for zone-transition filtering (X7 extraction).
    /// Prefer the explicit `destination` field (new pattern), then fall back
    /// to inferring from locations (old pattern: location=source, locations contains dest).
    fn moved_dest_zone(condition: &Condition) -> Option<String> {
        condition
            .get_destination()
            .map(|s| s.to_string())
            .or_else(|| {
                condition.get_location().and_then(|src| {
                    condition
                        .get_locations()
                        .and_then(|locs| locs.iter().find(|l| l.as_str() != src).cloned())
                })
            })
    }

    /// 「〜に置かれる」 with ONLY `location` and no `locations` pair (X7
    /// extraction): the parser recorded the zone the card ENTERED. That
    /// reading is only sound for zones a card can be *placed into* —
    /// `discard`/`waitroom` and `energy_zone` (see the full rationale
    /// that lived inline in `resolve_moved_cards_source`: PL!S-bp7-021-L
    /// `location: "stage"` is a state check, not a placement).
    fn placement_only_zone_of(condition: &Condition) -> Option<&str> {
        condition
            .get_locations()
            .is_none()
            .then_some(())
            .and_then(|()| condition.get_location())
            .filter(|z| matches!(*z, "discard" | "waitroom" | "energy_zone"))
            .filter(|_| super::is_moved_source(condition.get_source().unwrap_or("")))
    }

    /// Per-card moved-source predicate (X7 extraction of the inline
    /// filter closure): energy pseudo-card, group/type/blade-heart,
    /// cost, hearts, characters, zone-transition and placement-only
    /// zone checks, in the original order.
    fn moved_card_passes(&self, cid: i16, f: &MovedCardFilter<'_>) -> bool {
        let condition = f.condition;
        let card_db = &self.game_state.card_database;
        // Energy is tracked as an anonymous `-1` resource for
        // energy_zone↔energy_deck moves. Count it only when the
        // condition is a zone-change on energy (source+dest) and skip
        // all card-id-dependent filters (there is no real card).
        if cid == -1 {
            return f.is_new_movement && condition.get_resource_type() == Some("energy");
        }
        if let Some(gn) = f.moved_group_name {
            if !util::card_matches_group_str(card_db, cid, Some(gn)) {
                return false;
            }
        }
        let type_ok =
            f.card_type.is_empty() || util::card_matches_type(card_db, cid, Some(f.card_type));
        let has_bh = card_db.get_card(cid).is_some_and(|c| c.has_blade_heart());
        let bh_reject = (f.wants_blade_heart_prop
            && ((f.negate && has_bh) || (!f.negate && !has_bh)))
            || (f.wants_no_blade_heart && has_bh);
        if !type_ok || bh_reject {
            return false;
        }
        // Printed cost bound over the moved set. 「コスト9以上」 used to
        // be ignored entirely on this path, so any member of the right
        // group/type satisfied the clause.
        if let Some(limit) = condition.get_cost_limit() {
            let cost = card_db
                .get_card(cid)
                .and_then(|c| c.cost)
                .unwrap_or(0);
            let op = condition
                .get_cost_limit_operator()
                .map(|o| o.as_str())
                .unwrap_or(">=");
            if !compare_counts(Some(op), cost, limit) {
                return false;
            }
        }
        if !f.hc.is_empty() && !util::card_matches_heart_colors(card_db, cid, f.hc) {
            return false;
        }
        if !util::card_matches_characters(card_db, cid, condition.get_characters()) {
            return false;
        }
        // Zone-transition filter:
        // - For `preceding_moved` / `recently_moved` (`!is_new_movement`, e.g.
        //   葉月 恋, 大沢瑠璃乃), trust the typed destination recorded at move
        //   time (so a second copy firing on the same mill isn't blocked by
        //   the first copy returning a card to hand).
        // - For `source` + `destination` (`is_new_movement`, e.g. Mia Q277,
        //   Stay), the card must STILL occupy `dest` at resolution time (a
        //   mid-mill deck refresh moving Mia back to deck invalidates it).
        if let Some(dest) = f.dest_zone {
            let typed_dest = if !f.is_new_movement {
                self.moved_fact(cid)
                    .map(|m| m.to)
                    .filter(|z| *z != crate::types::ZoneId::Unknown)
            } else {
                None
            };
            let zone_match = if let Some(actual) = typed_dest {
                actual.matches_dest(dest)
            } else {
                match ZoneId::from_str(dest) {
                    Some(ZoneId::Discard) | Some(ZoneId::Waitroom) => {
                        self.game_state.player1.waitroom.cards.contains(&cid)
                            || self.game_state.player2.waitroom.cards.contains(&cid)
                            || (!f.is_new_movement
                                && self.game_state.locate_card(cid).is_none()
                                && (self.game_state.turn_movements.is_empty()
                                    || self.moved_fact(cid).is_some()))
                    }
                    Some(ZoneId::Stage) => {
                        self.game_state.player1.stage.stage.contains(&cid)
                            || self.game_state.player2.stage.stage.contains(&cid)
                    }
                    Some(ZoneId::Hand) => {
                        self.game_state.player1.hand.cards.contains(&cid)
                            || self.game_state.player2.hand.cards.contains(&cid)
                    }
                    Some(ZoneId::EnergyZone) | Some(ZoneId::Energy) => {
                        self.game_state.player1.energy_zone.cards.contains(&cid)
                            || self.game_state.player2.energy_zone.cards.contains(&cid)
                    }
                    Some(ZoneId::Deck) | Some(ZoneId::DeckTop) | Some(ZoneId::DeckBottom) => {
                        self.game_state.player1.main_deck.cards.contains(&cid)
                            || self.game_state.player2.main_deck.cards.contains(&cid)
                    }
                    Some(ZoneId::LiveCardZone) => {
                        self.game_state.player1.live_card_zone.cards.contains(&cid)
                            || self.game_state.player2.live_card_zone.cards.contains(&cid)
                    }
                    Some(ZoneId::SuccessLiveZone) => {
                        self.game_state
                            .player1
                            .success_live_card_zone
                            .cards
                            .contains(&cid)
                            || self
                                .game_state
                                .player2
                                .success_live_card_zone
                                .cards
                                .contains(&cid)
                    }
                    Some(ZoneId::EnergyDeck) => {
                        self.game_state.player1.energy_deck.cards.contains(&cid)
                            || self.game_state.player2.energy_deck.cards.contains(&cid)
                    }
                    Some(ZoneId::UnderMember) => {
                        self.game_state
                            .locate_card(cid)
                            .is_some_and(|(_, zone)| {
                                zone == crate::types::ZoneId::UnderMember
                            })
                    }
                    _ => {
                        // Corpus destinations audited (discard/
                        // energy_deck/under_member/hand/live_card_zone
                        // + the arms above); anything else reaching
                        // here is a parser gap, not a pass.
                        log::warn!(
                            "[MOVEMENT_DEST] unknown destination '{dest}' — failing closed"
                        );
                        false
                    }
                }
            };
            if !zone_match {
                return false;
            }
            // Source-zone verification: also check that the card
            // moved from the expected source zone, not just that
            // it's currently in the destination zone. Catches
            // cases like deck→waitroom when trigger expects
            // stage→waitroom.
            let expected_source = condition.get_location().or_else(|| {
                condition
                    .get_source()
                    .filter(|s| !super::is_moved_source(s))
            });
            if let Some(src_zone) = expected_source {
                let card_movements: Vec<_> = self
                    .game_state
                    .turn_movements
                    .iter()
                    .filter(|m| m.moved_card_id == cid)
                    .collect();
                if !card_movements.is_empty() {
                    let src_match = card_movements.iter().any(|m| {
                        let src_ok = m.source_zone.matches_source(src_zone);
                        src_ok
                              && m.dest_zone.matches_dest(dest)
                    });
                    if !src_match {
                        return false;
                    }
                } else {
                    // No turn-log entry: fall back to the typed
                    // batch fact's recorded source. A known source
                    // must match; an absent fact with a populated
                    // log is fixture seeding — reject. (Derived
                    // Unknown-zone facts carry no source evidence
                    // either way and pass, as unlogged placements.)
                    match self.moved_fact(cid) {
                        Some(fact)
                            if fact.from != crate::types::ZoneId::Unknown =>
                        {
                            if !fact.from.matches_source(src_zone) {
                                return false;
                            }
                        }
                        Some(_) => {}
                        None => {
                            if !self.game_state.turn_movements.is_empty() {
                                return false;
                            }
                        }
                    }
                }
            }
        }
        // 「…控え室に置かれる」 must mean the card IS IN the waitroom.
        // Read the destination the batch recorded; fall back to the
        // zone the card occupies only when the batch carries none.
        // "Unknown" is not "not there".
        if let Some(placed) = f.placement_only_zone {
            let dest = self
                .moved_fact(cid)
                .map(|m| m.to)
                .filter(|z| *z != crate::types::ZoneId::Unknown)
                .or_else(|| self.game_state.locate_card(cid).map(|(_, zone)| zone));
            if let Some(actual) = dest {
                let in_place = match placed {
                    "discard" | "waitroom" => matches!(
                        actual,
                        crate::types::ZoneId::Waitroom | crate::types::ZoneId::Discard
                    ),
                    other => actual == crate::types::ZoneId::from_source_str(other),
                };
                if !in_place {
                    log::debug!(
                        "[PRECEDING_MOVED] reject card={} placed_zone={} but dest={:?}",
                        cid,
                        placed,
                        actual
                    );
                    return false;
                }
            } else if self.moved_fact(cid).is_none()
                && !self.game_state.turn_movements.is_empty()
            {
                // No typed fact and unlocatable: nothing evidences
                // this id was placed into `placed` — fixture
                // seeding must not satisfy 「控え室に置かれる」.
                log::debug!(
                    "[PRECEDING_MOVED] reject card={} placed_zone={} but no typed fact and unlocatable",
                    cid,
                    placed
                );
                return false;
            }
        }

        true
    }

    /// Evaluate movement condition — matches jidou auto trigger types:
    ///   on_area_move     ("エリアを移動したとき/するたび")  → movement: "moved"/"moves"
    ///   on_discard_from_stage ("ステージから控え室に置かれたとき") → preceding_moved path
    ///   on_baton_touch    ("バトンタッチして控え室に置かれた") → movement: "baton_touch"
    ///   on_move_or_energy ("エリアを移動するかエネルギーが置かれた") → movement: "moves" + energy check
    ///   on_appear_or_move ("登場か、エリアを移動するたび") → movement: "moves" + appearance check
    /// Core helper: given a slice of PositionChangeEvents, check if any event
    /// matches the condition's filters (self_target, group_names, position).
    /// Used by "position_change", "moved", and "moves" (via entry snapshot).
    fn position_event_matches_filters(
        &self,
        events: &[crate::types::PositionChangeEvent],
        condition: &Condition,
    ) -> bool {
        if events.is_empty() {
            return false;
        }
        let card_db = &self.game_state.card_database;
        let pos_names = ["left_side", "center", "right_side"];
        let is_from = condition.get_area_direction() == Some("from");
        events.iter().any(|event| {
            if condition.get_self_target().unwrap_or(false)
                && self.activating_card_id != Some(event.moved_card_id)
            {
                return false;
            }
            if let Some(groups) = condition.get_group_names() {
                if !groups.is_empty()
                    && !groups.iter().any(|g| {
                        crate::ability::util::card_matches_group_str(
                            card_db,
                            event.moved_card_id,
                            Some(g),
                        )
                    })
                {
                    return false;
                }
            }
            if let Some(req_pos) = condition.get_position().and_then(|p| p.get_position()) {
                let check_pos = if is_from {
                    event.old_position
                } else {
                    event.new_position
                };
                if (check_pos as usize) >= pos_names.len()
                    || pos_names[check_pos as usize] != req_pos
                {
                    return false;
                }
            }
            true
        })
    }

    /// A cost-limited 「〜何人かのカードが動いた場合」 condition is satisfied
    /// when at least one recently moved card's cost compares as the limit says.
    /// A missing move log fails the condition rather than passing it: a
    /// condition about movement cannot be true when nothing moved.
    fn moved_cards_match_cost_limit(&self, condition: &Condition) -> bool {
        let Some(cost_limit) = condition.get_cost_limit() else {
            return true;
        };
        let op = condition
            .get_cost_limit_operator()
            .map(|o| o.as_str())
            .unwrap_or(">=");
        let owned_moved = self.game_state.recently_moved_cards();
        let Some(moved) = owned_moved.as_ref() else {
            return false;
        };
        moved.iter().any(|&cid| {
            self.game_state
                .card_database
                .get_card(cid)
                .is_some_and(|c| c.cost.is_some_and(|cost| compare_counts(Some(op), cost, cost_limit)))
        })
    }

    /// A 「バトンタッチした」 condition.
    ///
    /// The condition is written from the point of view of ONE member — the
    /// one whose own ability declares the trigger. Which card the group's
    /// qualifier (group_names / cost_limit / card_property) applies to depends
    /// on where that member ended up: replaced members sit in a waitroom, so a
    /// waitroom `location` means the qualifier describes the ARRIVING member,
    /// `true` only when `ABILITY_DEBUG_BATON_TOUCH` is set.
    ///
    /// These traces are load-bearing for whoever is debugging the baton-touch
    /// condition and must not be removed — but they cannot be left on by
    /// default. `evaluate_baton_touch_condition` runs from the condition
    /// evaluator, so an unconditional `eprintln!` here fires on every ability
    /// check in every game and dumps the entire waitroom each time. That makes
    /// the engine **UNTRACED**: `BOT_STRATEGY.md` section 8.4 records that
    /// logging perturbs allocation layout and changes outcomes, and a harness
    /// that measured a run with this on was measuring the logging. It is
    /// roughly 40 lines of stderr per game, which also buries the `--brief`
    /// verdict line the sweeps read.
    ///
    /// So: off unless asked for, and the flag is in the `ARENA --env` form so a
    /// run that needs it can record that it used it.
    #[cfg(not(feature = "no_std"))]
    fn baton_touch_trace() -> bool {
        // Cached. This is called from `evaluate_baton_touch_condition`, i.e. once per
        // baton-touch condition evaluation, and `std::env::var_os` linearly scans the
        // process environment on every call — a real cost on a path the doc above already
        // records as sensitive ("logging perturbs allocation layout and changes
        // outcomes"). The flag is supplied before the process starts, via `ARENA --env`,
        // so reading it once is behaviourally identical.
        static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *TRACE.get_or_init(|| std::env::var_os("ABILITY_DEBUG_BATON_TOUCH").is_some())
    }

    /// `no_std` console targets have no process environment to probe, so the
    /// trace gate is hard-wired off there. Every `if trace { .. }` body in
    /// `evaluate_baton_touch_condition` is empty, so returning `false` here is
    /// behaviourally identical to a host build run without the flag set — the
    /// debug block is simply gated out on the targets that cannot reach it.
    #[cfg(feature = "no_std")]
    fn baton_touch_trace() -> bool {
        false
    }

    /// while a stage `location` means it describes the REPLACED one.
    fn evaluate_baton_touch_condition(
        &self,
        condition: &Condition,
        te: Option<&TriggerEvent>,
        location: &str,
        player: &crate::player::Player,
    ) -> bool {
            let triggered = condition.get_baton_touch_trigger().unwrap_or(false);
            let trace = Self::baton_touch_trace();
            if trace {
            }
            if !triggered {
                return false;
            }
            // Check per-player baton touch count
            let player_id = player.id.as_str();
            let bt_count = self.game_state.get_baton_touch_count(player_id);
            if trace {
            }
            if bt_count == 0 {
                if trace {
                }
                return false;
            }
            if let Some(min_count) = condition
                .get_min_baton_touch_count()
                .or_else(|| te.and_then(|t| t.min_count))
            {
                if bt_count < min_count {
                    return false;
                }
            }
            // Multi-member gates (「メンバー2人からバトンタッチして登場」,
            // PL!S-pb2-000): the singular replaced-member check below only
            // ever sees the LAST replaced member, so a mixed touch (one
            // matching + one not, matching second) would pass. When this
            // arrival recorded its replaced set, that set is authoritative
            // for the count and group checks.
            let loc_is_discard = matches!(
                ZoneId::from_str(location),
                Some(ZoneId::Discard | ZoneId::Waitroom)
            );
            if !loc_is_discard {
                if let Some(min2) = condition
                    .get_min_baton_touch_count()
                    .or_else(|| te.and_then(|t| t.min_count))
                {
                    if min2 >= 2 {
                        if let Some((_, replaced)) = self
                            .game_state
                            .baton_touch_arrivals
                            .iter()
                            .find(|(arr, _)| self.game_state.activating_card == Some(*arr))
                        {
                            let count_ok = replaced.len() >= min2 as usize;
                            let group_ok = match condition.get_group_names() {
                                Some(groups) if !groups.is_empty() => {
                                    replaced.iter().all(|&r| {
                                        groups.iter().any(|g| {
                                            crate::ability::util::card_matches_group_str(
                                                &self.game_state.card_database,
                                                r,
                                                Some(g),
                                            )
                                        })
                                    })
                                }
                                _ => true,
                            };
                            log::debug!(
                                "[BATON_ARRIVAL] activating={:?} replaced={:?} min={} count_ok={} group_ok={}",
                                self.game_state.activating_card,
                                replaced,
                                min2,
                                count_ok,
                                group_ok
                            );
                            if !count_ok || !group_ok {
                                return false;
                            }
                        }
                    }
                }
            }
            let replaced_id = match self.game_state.baton_touch_replaced_member_id {
                Some(id) => id,
                None => {
                    if trace {
                    }
                    return false;
                }
            };
            // Verify the baton touch belongs to this player: the replaced
            // card must be in this player's waitroom (baton touch always
            // moves the replaced member to the owner's waitroom).
            let own_waitroom = if player_id == self.game_state.player1.id {
                &self.game_state.player1.waitroom.cards
            } else {
                &self.game_state.player2.waitroom.cards
            };
            if !own_waitroom.contains(&replaced_id) {
                return false;
            }
            if !location.is_empty()
                && (ZoneId::from_str(location) == Some(ZoneId::Discard)
                    || ZoneId::from_str(location) == Some(ZoneId::Waitroom))
                {
                    let in_discard = self
                        .game_state
                        .player1
                        .waitroom
                        .cards
                        .contains(&replaced_id)
                        || self
                            .game_state
                            .player2
                            .waitroom
                            .cards
                            .contains(&replaced_id);
                    if !in_discard {
                        return false;
                    }
                }
            if condition.get_exclude_self().unwrap_or(false)
                && self.game_state.activating_card == Some(replaced_id)
            {
                return false;
            }
            // group_names and cost_limit may describe the arriving member
            // ("baton touch WITH a X member") or the replaced member
            // ("baton touch FROM a X member"). The location field determines
            // which: if self is in discard (location=discard), self is the
            // replaced member, so group/cost describe the ARRIVING member.
            // If self is on stage (location=stage), self is the arriving
            // member, so group/cost describe the REPLACED member.
            let arriving_id = self.game_state.baton_touch_arriving_card_id;
            let loc_discard = matches!(
                ZoneId::from_str(location),
                Some(ZoneId::Discard | ZoneId::Waitroom)
            );
            let check_id_for_group = if loc_discard {
                // Self is replaced: group/cost describe the arriving member
                arriving_id
            } else {
                // Self is arriving: group/cost describe the replaced member
                Some(replaced_id)
            };
            if let Some(groups) = condition.get_group_names() {
                if !groups.is_empty() {
                    if let Some(check_card) = check_id_for_group {
                        let group_ok = groups.iter().any(|g| {
                            crate::ability::util::card_matches_group_str(
                                &self.game_state.card_database,
                                check_card,
                                Some(g),
                            )
                        });
                        if !group_ok {
                            return false;
                        }
                    } else {
                        return false;
                    }
                }
            }
            // ability_filter + card_type: apply to the same check_id as
            // group_names (arriving or replaced member depending on location).
            if let Some(check_card) = check_id_for_group {
                if let Some(card) = self.game_state.card_database.get_card(check_card) {
                    if let Some(af) = condition.get_ability_filter() {
                        match &**af {
                            "no_ability" => {
                                if !card.abilities.is_empty() {
                                    return false;
                                }
                            }
                            "has_ability"
                                if card.abilities.is_empty() => {
                                    return false;
                                }
                            _ => {
                                log::warn!(
                                    "[BATON_TOUCH_FILTER] unknown ability_filter — failing closed"
                                );
                                return false;
                            }
                        }
                    }
                    if let Some(ct) = condition.get_card_type() {
                        let card_type_ok = match ct.as_str() {
                            "member_card" | "member" => card.is_member(),
                            "live_card" => {
                                matches!(card.card_type, crate::card::CardType::Live)
                            }
                            _ => {
                                log::warn!(
                                    "[BATON_TOUCH_FILTER] unknown card_type '{ct:?}' — failing closed"
                                );
                                false
                            }
                        };
                        if !card_type_ok {
                            return false;
                        }
                    }
                } else {
                    return false;
                }
            }
            let bt_source = condition
                .get_baton_touch_source()
                .or_else(|| te.and_then(|t| t.source_character.as_deref()));
            if let Some(source_name) = bt_source {
                if let Some(card) = self.game_state.card_database.get_card(replaced_id) {
                    // `source_name` (`baton_touch_source` / `source_character`) is
                    // squashed by the parser; `name_key` is the card side.
                    if !card.name_key.contains(source_name) {
                        return false;
                    }
                } else {
                    return false;
                }
            }
            // 「「X」以外の…からバトンタッチして登場した場合」 — the REPLACED
            // member must NOT be X. The parser emits `exclude_characters`, but
            // this evaluator used to ignore it, so a baton touch FROM X still
            // satisfied the clause (PL!HS-sd1-005-SD 徒町小鈴).
            if let Some(excluded) = condition.get_exclude_characters() {
                if crate::ability::util::card_matches_characters(
                    &self.game_state.card_database,
                    replaced_id,
                    Some(excluded),
                ) {
                    log::debug!(
                        "[BATON_TOUCH] replaced={} is in exclude_characters {:?} — verdict=FAIL",
                        replaced_id,
                        excluded
                    );
                    return false;
                }
            }
            if let Some(cost_limit) = condition.get_cost_limit() {
                if let Some(check_card) = check_id_for_group {
                    if let Some(card) = self.game_state.card_database.get_card(check_card) {
                        let op = condition
                            .get_cost_limit_operator()
                            .map(|o| o.as_str())
                            .unwrap_or(">=");
                        // Q304/Q319 — 「コスト15以上のメンバーとバトンタッチした」 is
                        // about the cost AT THE TIME, which a 常時 ability may have
                        // set or shifted. Reading the printed cost made a member
                        // reduced from 15 to 13 (or set to 10) look like 15.
                        let effective_cost = self
                            .game_state
                            .mods
                            .effective_cost(check_card, card.cost.unwrap_or(0));
                        if !compare_counts(Some(op), effective_cost, cost_limit) {
                            return false;
                        }
                    } else {
                        return false;
                    }
                } else {
                    return false;
                }
            }
            if let Some(prop) = condition.get_card_property() {
                if let Some(check_card) = check_id_for_group {
                    let has_prop = match prop {
                        CardProperty::HasBladeHeart => self
                            .game_state
                            .card_database
                            .get_card(check_card)
                            .is_some_and(|c| c.has_blade_heart()),
                        _ => false,
                    };
                    if condition.get_negation().unwrap_or(false) == has_prop {
                        return false;
                    }
                }
            }
            let has_cost_comparison = condition.get_comparison_type() == Some("cost")
                || te.is_some_and(|t| t.cost_comparison.is_some());
            if has_cost_comparison {
                if let Some(replaced_cost) = self.game_state.baton_touch_replaced_member_cost {
                    if let Some(activating_id) = self.game_state.activating_card {
                        if let Some(card) =
                            self.game_state.card_database.get_card(activating_id)
                        {
                            if let Some(current_cost) = card.cost {
                                let op = condition.get_operator().or_else(|| {
                                    te.and_then(|t| {
                                        t.cost_comparison
                                            .as_ref()
                                            .and_then(|cc| cc.operator.map(|o| o.as_str()))
                                    })
                                });
                                if !compare_counts(op, replaced_cost, current_cost) {
                                    return false;
                                }
                            }
                        }
                    }
                }
            }
            true
    }

    /// 「エールによって公開された自分のカードが、自分のカードの効果によって
    /// いずれかの領域に移動したとき」 (PL!HS-bp8-018-L Holiday∞Holiday).
    ///
    /// The subject is a card revealed by THIS player's yell, not the live card
    /// carrying the ability, and the cause must be one of this player's CARD
    /// EFFECTS (`effect_only`). Require a real zone transition (source != dest)
    /// so a stage reposition with no area change cannot arm it. The batch
    /// guard keeps stale turn-scoped events from matching a later turn.
    fn evaluate_revealed_card_moved(&self, player: &crate::player::Player) -> bool {
        let gs = self.game_state;
        // E9: one canonical history union (owner-filtered live segment);
        // the cause-player + batch gates below remain the strict scoping.
        let Some(seat) = gs.try_seat_index_by_id(&player.id) else {
            return false;
        };
        let revealed = crate::ability::util::revealed_history_for_seat(gs, Some(seat));
        if revealed.is_empty() {
            return false;
        }
        let in_current_batch = |cid: i16| {
            self.moved_cards.contains(&cid)
                || gs
                    .recently_moved_cards()
                    .as_ref()
                    .is_some_and(|v| v.contains(&cid))
                || gs
                    .entry_trigger_moved_cards()
                    .is_some_and(|v| v.contains(&cid))
        };
        let matches = |m: &crate::types::MovementEvent| {
            m.effect_only
                && m.source_zone != m.dest_zone
                && revealed.contains(&m.moved_card_id)
                && m.cause_player_id == player.id.as_str()
                && in_current_batch(m.moved_card_id)
        };
        // Pre-enqueue scans have no current entry; post-enqueue the durable
        // snapshot is the surviving evidence (the live batch may be cleared).
        // A8/D107: a present entry's snapshot is terminal — batch/turn are
        // only consulted when there is no current entry, mirroring
        // preceding_moved_pool/moved_fact (D105/D106) instead of OR-ing
        // live evidence from a possibly later batch.
        let snapshot = gs
            .ability_queue
            .current_entry()
            .map(|e| e.snapshot_movements.iter().any(|m| matches(m)));
        let batch = gs.batch_movements().iter().any(|m| matches(m));
        let turn = gs.turn_area_movements().any(|m| matches(m));
        let verdict = snapshot.unwrap_or_else(|| batch || turn);
        log::debug!(
            "[REVEALED_MOVE] player={} revealed={:?} snapshot={} batch={} turn={} verdict={}",
            player.id.as_str(),
            revealed,
            snapshot.unwrap_or(false),
            batch,
            turn,
            verdict
        );
        verdict
    }

    pub(crate) fn evaluate_movement_condition(&self, condition: &Condition) -> bool {
        let movement = condition.get_movement().unwrap_or("");
        let te = condition.get_trigger_event();
        let location = condition
            .get_location()
            .or_else(|| te.and_then(|t| t.location.as_deref()))
            .unwrap_or("");
        let target = condition.get_target().unwrap_or("self");
        let player = self.try_resolve_condition_player(target);

        match movement {
            "moved" => {
                self.evaluate_has_moved(condition, player)
                    && self.moved_cards_match_cost_limit(condition)
            }
            "position_change" => {
                let pce_match = self.position_event_matches_filters(
                    &self.game_state.position_change_events,
                    condition,
                );
                let tm_match = if !pce_match && self.activating_card_id.is_some() {
                    // Cross-player watcher entries (「対戦相手のカードの効果でも
                    // 発動する。」) are enqueued by fire_opponent_cause_watchers
                    // with a trigger_moved_cards SNAPSHOT, but the enqueuing
                    // player's batch loop clears recently_moved /
                    // position_change_events before the other seat's queue
                    // resolves. The entry snapshot is the surviving evidence.
                    let entry_snapshot = self.game_state.entry_trigger_moved_cards();
                    log::debug!(
                        "[POS_CHANGE_EVAL] activating={:?} pce_match={} entry_snapshot={:?} recently={:?}",
                        self.activating_card_id,
                        pce_match,
                        entry_snapshot.as_ref().map(|v| v.to_vec()),
                        self.game_state.recently_moved_cards().as_ref().map(|v| v.to_vec()),
                    );
                    // A8/D109: with a current entry present the snapshot
                    // leg is terminal — the global recently_moved batch
                    // (possibly a later batch) no longer rescues a cid
                    // absent from both ctx and the trigger snapshot.
                    // No entry (pre-enqueue scans) keeps the global leg.
                    let entry_present = self.game_state.ability_queue.current_entry().is_some();
                    let in_current_batch = |cid: i16| {
                        cid == self.activating_card_id.unwrap_or(-1)
                            && (self.moved_cards.contains(&cid)
                                || entry_snapshot.as_ref().is_some_and(|v| v.contains(&cid))
                                || (!entry_present
                                    && self
                                        .game_state
                                        .recently_moved_cards()
                                        .as_ref()
                                        .is_some_and(|v| v.contains(&cid))))
                    };
                    self.game_state.turn_area_movements().any(|m| {
                        self.activating_card_id == Some(m.moved_card_id)
                            && m.effect_only
                            && in_current_batch(m.moved_card_id)
                    })
                } else {
                    false
                };
                (pce_match || tm_match) && self.moved_cards_match_cost_limit(condition)
            }
            "has_moved" => {
                self.evaluate_has_moved(condition, player)
                    && self.moved_cards_match_cost_limit(condition)
            }
            // Same semantics as the temporal (this_turn) twin in state.rs:
            // the activating card itself has not moved this turn. Was an
            // unconditional `true` for the "notmoved" spelling and fell
            // through to the occupancy fallback for "not_moved".
            "not_moved" | "notmoved" => match self.activating_card_id {
                Some(cid) => !self.game_state.has_card_moved_this_turn(cid),
                None => true,
            },
            "live_success" => self.game_state.live_success_triggered_this_turn,
            "baton_touch" => player.is_some_and(|p| {
                self.evaluate_baton_touch_condition(condition, te, location, p)
            }),
            "moves" => {
                // PL!HS-bp8-018-L Holiday∞Holiday watches the YELL-REVEALED
                // cards, not this live card. The generic `this_card_moved` path
                // below cannot express that (it requires the activating card to
                // be the one that moved), so take the dedicated branch first.
                // `location: "revealed_cards"` is unique to this condition in
                // the corpus, so no other watcher changes behaviour.
                if location == "revealed_cards" {
                    return player.is_some_and(|p| self.evaluate_revealed_card_moved(p));
                }
                let self_effect_only = condition
                    .get_self_effect_only()
                    .or_else(|| te.and_then(|t| t.self_effect_only));
                let energy_placed = condition
                    .get_energy_placed()
                    .or_else(|| te.and_then(|t| t.energy_placed));

                let snapshot_area = self.game_state.entry_snapshot_last_area_move_card_id();
                let snapshot_area_player =
                    self.game_state.entry_snapshot_last_area_move_by_player();

                // Sources: position_change_events (batch-scoped, from position
                // change executors) + turn_area_movements() (turn-scoped derived
                // view over turn_movements) with a batch-scoped guard using the
                // event's moved_cards or recently_moved_cards.
                // This prevents stale turn-scoped data from matching when
                // the card did not actually move in the current batch.
                let this_card_moved = self.activating_card_id.is_some_and(|cid| {
                    let in_pce = self
                        .game_state
                        .position_change_events
                        .iter()
                        .any(|e| e.moved_card_id == cid);
                    let in_tam = self
                        .game_state
                        .turn_area_movements()
                        .any(|m| m.moved_card_id == cid);
                    let in_current_batch = self.moved_cards.contains(&cid)
                        || self
                            .game_state
                            .recently_moved_cards()
                            .as_ref()
                            .is_some_and(|v| v.contains(&cid));
                    // Deferred cross-seat resolutions run AFTER the movement
                    // batch is cleared; the enqueue-time snapshot of the
                    // triggering batch is the durable record that THIS card's
                    // move caused this very trigger.
                    let in_trigger_batch = self
                        .game_state
                        .entry_trigger_moved_cards()
                        .is_some_and(|tm| tm.contains(&cid));
                    in_pce || (in_tam && in_current_batch) || in_trigger_batch
                });
                let area_ok = if !this_card_moved {
                    // "このメンバーがエリアを移動する" — THIS card must have moved.
                    // The area_ok shortcut (self_effect_only=None) does NOT apply
                    // because a different card moving does not satisfy "this member".

                    false
                } else {
                    self_effect_only.is_none_or(|_| {
                        let area_id = snapshot_area.or(self.game_state.last_area_move_card_id());
                        let area_by = snapshot_area_player
                            .as_deref()
                            .or_else(|| self.game_state.last_area_move_by_player());
                        area_id.is_some()
                            && player.is_some_and(|p| area_by == Some(p.id.as_str()))
                    })
                };
                let energy_ok = energy_placed.is_none_or(|_| {
                    // Optional destination constraint (e.g. "メンバーの下に置かれた").
                    let want_dest = condition
                        .get_destination()
                        .or_else(|| te.and_then(|t| t.destination.as_deref()))
                        .unwrap_or("");
                    // Dest-aware placement match: a bare "置き場に置かれた"
                    // watches ONLY energy/energy_zone arrivals. A
                    // zone->under_member move satisfies ONLY an explicit
                    // want_dest=="under_member" watcher (and vice versa), so
                    // effects parking energy under a member never arm Ren.
                    let is_watched_placement = |m: &crate::types::MovementEvent| {
                        let dz_ok = if want_dest.is_empty() {
                            m.dest_zone == "energy" || m.dest_zone == "energy_zone"
                        } else {
                            m.dest_zone == want_dest
                        };
                        dz_ok && m.effect_only
                    };
                    let snapshot_has = self
                        .game_state
                        .ability_queue
                        .current_entry()
                        .map(|e| e.snapshot_movements.iter().any(&is_watched_placement))
                        .unwrap_or(false);
                    let live_has = self
                        .game_state
                        .batch_movements()
                        .iter()
                        .any(&is_watched_placement);
                    // Pre-enqueue scans have no current entry yet, so the live
                    // batch governs; post-enqueue the durable snapshot does.
                    // A8/D108: that comment is now the code — all three
                    // legs below (has/dest/player) are snapshot-terminal
                    // when an entry exists, live only when there is none.
                    let has_entry = self.game_state.ability_queue.current_entry().is_some();
                    let energy_val = if has_entry { snapshot_has } else { live_has };
                    // Verify the placed energy's destination matches, when constrained.
                    // Entry snapshot when present (persistent), else the live batch.
                    let dest_ok = if want_dest.is_empty() {
                        true
                    } else {
                        let snapshot_dest_ok = self
                            .game_state
                            .ability_queue
                            .current_entry()
                            .map(|e| {
                                e.snapshot_movements.iter().any(|m| {
                                    (m.dest_zone == "energy"
                                        || m.dest_zone == "energy_zone"
                                        || m.dest_zone == "under_member")
                                        && m.dest_zone == want_dest
                                })
                            })
                            .unwrap_or(false);
                        let live_dest_ok = self.game_state.batch_movements().iter().rev().any(|m| {
                            (m.dest_zone == "energy"
                                || m.dest_zone == "energy_zone"
                                || m.dest_zone == "under_member")
                                && m.dest_zone == want_dest
                        });
                        if has_entry { snapshot_dest_ok } else { live_dest_ok }
                    };
                    let snapshot_player = self
                        .game_state
                        .ability_queue
                        .current_entry()
                        .and_then(|e| {
                            e.snapshot_movements
                                .iter()
                                .rev()
                                .find(|m| is_watched_placement(m))
                                .map(|m| m.cause_player_id.clone())
                        });
                    let live_player = self
                        .game_state
                        .batch_movements()
                        .iter()
                        .rev()
                        .find(|m| is_watched_placement(m))
                        .map(|m| m.cause_player_id.clone());
                    // Most-recent watched placement wins: a mixed batch whose
                    // latest placement is opponent-caused must NOT satisfy
                    // self_effect_only (the old first-match lookup did).
                    // Snapshot-terminal when an entry exists (A8/D108):
                    // no snapshot placement means no live fallback.
                    let energy_player = if has_entry { snapshot_player } else { live_player };
                    let player_ok = !self_effect_only.unwrap_or(false)
                        || player
                            .is_some_and(|p| energy_player.as_deref() == Some(p.id.as_str()));
                    let verdict = energy_val && dest_ok && player_ok;
                    log::debug!(
                        "[ENERGY_PLACED_VERDICT] want_dest='{}' snapshot={} live={} val={} dest_ok={} player={:?} self_only={:?} verdict={}",
                        want_dest,
                        snapshot_has,
                        live_has,
                        energy_val,
                        dest_ok,
                        energy_player,
                        self_effect_only,
                        verdict
                    );
                    verdict
                });
                // watches_area_move disambiguates pure-energy texts (Ren
                // bp7-005 ab#1 — no move language, flag absent because the
                // pipeline normalizer strips False) from 〜か compounds
                // (Sumire bp5-004 ab#0: True — either disjunct arms it).
                // Fallback preserves legacy behavior: an energy watcher
                // without the flag watches no area move; anything else keeps
                // the old formula (including the vacuous-true for triggers
                // like baton_touch that check neither).
                let watches_area = condition
                    .get_watches_area_move()
                    .or_else(|| te.and_then(|t| t.watches_area_move));
                let has_area_check = watches_area.unwrap_or(false)
                    || (energy_placed.is_none()
                        && (self_effect_only.is_some()
                            || condition.get_movement().unwrap_or("") == "moves"));
                let has_energy_check = energy_placed.is_some();
                log::debug!(
                    "[MOVES_VERDICT] watches_area={:?} has_area={} has_energy={} area_ok={} energy_ok={}",
                    watches_area, has_area_check, has_energy_check, area_ok, energy_ok
                );
                if !has_area_check && !has_energy_check {
                    true
                } else if has_area_check && has_energy_check {
                    area_ok || energy_ok
                } else if has_area_check {
                    area_ok
                } else {
                    energy_ok
                }
            }
            _ => match ZoneId::from_str(location) {
                Some(ZoneId::Stage) => player.is_some_and(|p| {
                    p.stage.stage[0] != -1 || p.stage.stage[1] != -1 || p.stage.stage[2] != -1
                }),
                Some(ZoneId::Hand) => {
                    player.is_some_and(|p| !p.hand.cards.is_empty())
                }
                Some(ZoneId::Discard) => {
                    player.is_some_and(|p| !p.waitroom.cards.is_empty())
                }
                _ => {
                    log::warn!(
                        "[MOVEMENT_COND] unknown movement '{movement}' location '{location}' — failing closed"
                    );
                    false
                }
            },
        }
    }

    /// Evaluate whether the activating card changed its stage position by
    /// checking the explicit PositionChangeEvent list. Replaces the fragile
    /// snapshot-based detection with direct event lookups.
    ///
    /// Per Q126: ステージに登場しているこの能力を持つメンバーが、
    /// レフトサイドエリア、センターエリア、ライトサイドエリアの
    /// いずれかのエリアに移動したときに発動する自動能力です。
    /// (Triggers when a member on stage moves between left/center/right areas,
    /// NOT on zone changes like hand→stage or stage→discard.)
    ///
    /// Per Q220: 他のメンバーがポジションチェンジしたことにより、
    /// ポジションチェンジ先のこのメンバーが移動した場合、自動能力は発動する。
    /// (If another member's position change causes this member to move,
    /// the auto ability does trigger.)
    ///
    /// Japanese text forms that map to this evaluation:
    ///   移動したとき (past tense) — "has_moved" standalone
    ///   登場か、エリアを移動したとき — "has_moved" with appearance OR
    /// Subject resolution (mirrors the temporal twin in condition/state.rs;
    /// the parser stamps `self_target` for 「このメンバーが…移動」 subjects):
    ///   * `exclude_self` — 「ほかのメンバーが…移動している場合」: any OTHER
    ///     stage member moved this turn.
    ///   * `position` (+ `group_names`) — the member CURRENTLY at the named
    ///     slot matching the group filter moved (empty slot never widens).
    ///   * `self_target` — the activating/triggering member itself moved.
    ///   * `group_names` only — any group-matching stage member moved.
    ///   * no qualifiers — triggering member, else activating card, via
    ///     position_change_events (watcher semantics, unchanged).
    /// Behavioural pins: Chisato PL!SP-sd2-003-SD2 (self subject),
    /// PL!SP-bp5-014-N (other-member), Special Color PL!SP-bp4-025-L
    /// (positioned centre subject) in the has_moved subject tests.
    fn evaluate_has_moved(
        &self,
        condition: &Condition,
        player: Option<&crate::player::Player>,
    ) -> bool {
        let gs = self.game_state;
        let exclude_self = condition.get_exclude_self().unwrap_or(false);
        let groups = condition.get_group_names().map(|g| g.to_vec());
        let card_db = &gs.card_database;
        let in_group = |cid: i16| {
            groups.as_ref().is_none_or(|g| {
                g.iter().any(|name| {
                    crate::ability::util::card_matches_group_str(card_db, cid, Some(name))
                })
            })
        };
        if exclude_self {
            return player.is_some_and(|p| {
                p.stage.stage.iter().any(|&cid| {
                    cid != -1
                        && Some(cid) != self.activating_card_id
                        && in_group(cid)
                        && gs.has_card_moved_this_turn(cid)
                })
            });
        }
        if let Some(idx) = condition
            .get_position()
            .and_then(|p| p.get_position())
            .and_then(crate::ability::util::stage_position_index)
        {
            let Some(player) = player else {
                return false;
            };
            if idx >= player.stage.stage.len() {
                return false;
            }
            let cid = player.stage.stage[idx];
            return cid != -1 && in_group(cid) && gs.has_card_moved_this_turn(cid);
        }
        if condition.get_self_target().unwrap_or(false) {
            return gs
                .ability_queue
                .current_entry()
                .and_then(|entry| entry.triggering_member_id)
                .or(self.activating_card_id)
                .is_some_and(|cid| gs.has_card_moved_this_turn(cid));
        }
        if groups.is_some() {
            return player.is_some_and(|p| {
                p.stage
                    .stage
                    .iter()
                    .any(|&cid| cid != -1 && in_group(cid) && gs.has_card_moved_this_turn(cid))
            });
        }
        gs.ability_queue
            .current_entry()
            .and_then(|entry| entry.triggering_member_id)
            .or(self.activating_card_id)
            .is_some_and(|cid| {
                gs.position_change_events
                    .iter()
                    .any(|event| event.moved_card_id == cid)
            })
    }

}
