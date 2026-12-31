//! Superlative ("most hearts" / "greater than all") comparison evaluators and
//! their shared card-total helpers, split out of `comparison.rs`. Methods are
//! on `ConditionContext`.

use super::super::ConditionContext;
use crate::ability::util::{self, compare_counts};
use crate::card::{Condition, HeartColor};
#[cfg(feature = "no_std")]
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeartTotal {
    None,
    All,
    Value(u8),
}

/// Typed dispatch classification for `comparison_condition` nodes.
///
/// Replaces the ad-hoc `if` cascade in `evaluate_comparison_condition` so every
/// specialised comparison subject has an explicit variant and a single
/// `classify_comparison` priority table.

impl<'a> ConditionContext<'a> {
    fn get_card_total_hearts(&self, card_id: i16) -> HeartTotal {
        let card = match self.game_state.card_database.get_card(card_id) {
            Some(c) => c,
            None => return HeartTotal::None,
        };
        let base = match card.base_heart.as_ref() {
            Some(b) => b,
            None => return HeartTotal::None,
        };

        if base.hearts.contains_key(&HeartColor::Heart00)
            || base.hearts.contains_key(&HeartColor::All)
        {
            return HeartTotal::All;
        }

        let base_sum: u8 = base.hearts.values_sum();

        // `i16` accumulates the per-colour entries of ONE card. Each entry is
        // an `i16` already; the map holds a handful of colours, so this cannot
        // leave the modifier's own range in play.
        let modifier_total: i16 = self
            .game_state
            .mods
            .heart_modifiers
            .get(&card_id)
            .map(|hm| hm.values().map(|e| e.total()).sum())
            .unwrap_or(0);

        HeartTotal::Value(crate::constants::effective_stat(base_sum, modifier_total))
    }

    /// The total effective cost of a set of cards, saturating at 255.
    ///
    /// "Effective" means after the constant cost modifiers: a comparison the
    /// card text writes is about what the card actually costs in this state.
    pub(crate) fn total_effective_cost(&self, ids: &[i16]) -> u8 {
        ids.iter()
            .map(|&id| self.effective_condition_cost(id))
            .sum()
    }

    /// Stage members eligible as "others" for greater-than-all comparisons:
    /// non-empty slots matching `card_type`, minus `exclude_id`, optionally
    /// including the opponent's stage. Shared by the heart and blade variants.
    fn collect_other_stage_ids(
        &self,
        exclude_id: Option<i16>,
        card_type: Option<&str>,
        include_opponent: bool,
    ) -> Vec<i16> {
        let card_db = &self.game_state.card_database;
        let eligible = |player: &crate::player::Player| {
            player
                .stage
                .stage
                .iter()
                .filter(|&&cid| {
                    cid != -1
                        && Some(cid) != exclude_id
                        && util::card_matches_type(card_db, cid, card_type)
                })
                .copied()
                .collect::<Vec<i16>>()
        };
        let mut ids = self
            .try_resolve_condition_player("self")
            .map_or_else(Vec::new, |p| eligible(p));
        if include_opponent {
            if let Some(opp) = self.try_resolve_condition_player("opponent") {
                ids.extend(eligible(opp));
            }
        }
        ids
    }

    /// SELECTOR form of `evaluate_heart_greater_than_all`.
    ///
    /// 「自分と相手のステージの中で、ほかのすべてのメンバーより多くのハートを
    /// 持つメンバー」 (PL!N-bp8-031-L Eutopia) names recipients by a property,
    /// not by a zone/count. The comparison is strict over EVERY other member
    /// on BOTH stages, so a tie for the maximum grants the ability to nobody.
    /// Reuses `get_card_total_hearts` — including its `HeartTotal::All`
    /// wildcard rule — so the selector and the conditional form cannot drift.
    pub(crate) fn most_hearts_recipients(&self) -> Vec<i16> {
        let gs = self.game_state;
        let candidates: Vec<i16> = gs
            .player1
            .stage
            .stage
            .iter()
            .chain(gs.player2.stage.stage.iter())
            .copied()
            .filter(|&cid| {
                cid != -1
                    && gs
                        .card_database
                        .get_card(cid)
                        .is_some_and(|c| c.is_member())
            })
            .collect();
        let beats = |mine: HeartTotal, theirs: HeartTotal| match (mine, theirs) {
            (HeartTotal::All, HeartTotal::All) => false,
            (HeartTotal::All, _) => true,
            (_, HeartTotal::All) => false,
            (HeartTotal::Value(a), HeartTotal::Value(b)) => a > b,
            _ => false,
        };
        candidates
            .iter()
            .copied()
            .filter(|&cid| {
                let mine = self.get_card_total_hearts(cid);
                mine != HeartTotal::None
                    && candidates.iter().copied().all(|other| {
                        other == cid || beats(mine, self.get_card_total_hearts(other))
                    })
            })
            .collect()
    }

    pub(crate) fn evaluate_heart_greater_than_all(&self, condition: &Condition, is_both: bool) -> bool {

        let activating_id = match self.activating_card_id {
            Some(id) => id,
            None => return false,
        };

        let self_hearts = self.get_card_total_hearts(activating_id);
        if self_hearts == HeartTotal::None {
            return false;
        }

        // Note: the heart variant only drops the activator itself when the
        // condition explicitly says exclude_self — the blade variant always
        // excludes its reference member.
        let excl_self = condition.get_exclude_self().unwrap_or(false);
        let exclude_id = if excl_self {
            self.activating_card_id
        } else {
            None
        };
        let other_ids = self.collect_other_stage_ids(
            exclude_id,
            condition.get_card_type().map(|ct| ct.as_str()),
            is_both,
        );

        if other_ids.is_empty() {
            return true;
        }

        for &other_id in &other_ids {
            let other_hearts = self.get_card_total_hearts(other_id);
            let self_wins = match (&self_hearts, &other_hearts) {
                (HeartTotal::All, HeartTotal::All) => false,
                (HeartTotal::All, _) => true,
                (_, HeartTotal::All) => false,
                (HeartTotal::Value(sh), HeartTotal::Value(oh)) => *sh > *oh,
                _ => false,
            };
            if !self_wins {
                return false;
            }
        }

        true
    }

    /// G11: "そのメンバーが、自分と相手のステージにいるほかのすべてのメンバー
    /// より多くのブレードを持つ場合" — the SELECTED member (from a preceding
    /// select step) has strictly MORE blade than every other stage member on
    /// both sides. Reference is the last selected card, not the activating card
    /// (which for a live-success live card is the live card itself).
    pub(crate) fn evaluate_blade_greater_than_all(&self, condition: &Condition, is_both: bool) -> bool {
        let reference_id = match self.selected_card_ids.last() {
            Some(&id) => id,
            None => return false,
        };
        let reference_blade = self
            .game_state
            .card_database
            .get_card(reference_id)
            .map(|c| c.blade)
            .unwrap_or(0);

        // The reference member itself is always excluded from the comparison.
        let other_ids = self.collect_other_stage_ids(
            Some(reference_id),
            condition.get_card_type().map(|ct| ct.as_str()),
            is_both,
        );

        // No other members → the predicate is vacuously true.
        if other_ids.is_empty() {
            return true;
        }

        other_ids.iter().all(|&other_id| {
            self.game_state
                .card_database
                .get_card(other_id)
                .map(|c| c.blade)
                .unwrap_or(0)
                < reference_blade
        })
    }

    /// PL!-bp8-025-L にこぷり♡女子道: the SELECTED 矢澤にこ must strictly beat
    /// every other stage member on BOTH sides, first on hearts and then on
    /// effective cost. The blade leg reuses `evaluate_blade_greater_than_all`,
    /// which already reads the selected card; these two stats had no
    /// selected-reference superlative at all (the heart one read the
    /// activating LIVE card, which has no hearts, and the cost one required a
    /// board position). All three are strict: a tie grants no score.
    pub(crate) fn evaluate_selected_stat_greater_than_all(
        &self,
        condition: &Condition,
        is_both: bool,
    ) -> bool {
        let reference_id = match self.selected_card_ids.last() {
            Some(&id) => id,
            None => {
                log::debug!("[SUPERLATIVE] no selected reference -> false");
                return false;
            }
        };
        let other_ids = self.collect_other_stage_ids(
            Some(reference_id),
            condition.get_card_type().map(|ct| ct.as_str()),
            is_both,
        );
        if other_ids.is_empty() {
            return true;
        }
        if condition.get_heart_greater_than_all() == Some(true) {
            let mine = self.get_card_total_hearts(reference_id);
            if mine == HeartTotal::None {
                return false;
            }
            return other_ids.iter().all(|&other| {
                let theirs = self.get_card_total_hearts(other);
                // A member with no printed heart entry (e.g. 朝香果林 PR) is
                // encoded as `None`, not `Value(0)`. The printed comparison is
                // about how many hearts the member HAS, so zero is zero.
                let theirs = if theirs == HeartTotal::None {
                    HeartTotal::Value(0)
                } else {
                    theirs
                };
                let wins = match (&mine, &theirs) {
                    (HeartTotal::All, HeartTotal::All) => false,
                    (HeartTotal::All, _) => true,
                    (_, HeartTotal::All) => false,
                    (HeartTotal::Value(a), HeartTotal::Value(b)) => a > b,
                    _ => false,
                };
                log::debug!(
                    "[SUPERLATIVE] heart ref={} mine={:?} other={} theirs={:?} wins={}",
                    reference_id,
                    mine,
                    other,
                    theirs,
                    wins
                );
                wins
            });
        }
        if condition.get_cost_greater_than_all() == Some(true) {
            let mine = self.effective_condition_cost(reference_id);
            return other_ids.iter().all(|&other| {
                let theirs = self.effective_condition_cost(other);
                let wins = mine > theirs;
                log::debug!(
                    "[SUPERLATIVE] cost ref={} mine={} other={} theirs={} wins={}",
                    reference_id,
                    mine,
                    other,
                    theirs,
                    wins
                );
                wins
            });
        }
        false
    }

    /// "元々持つブレード" — checks base/printed blade (card.blade from DB).
    /// Per Q195 (qa_data.json:1071-1074): "元々持つブレードの数を変更した後、
    /// ブレードを得る効果が適用される" — setting the original blade changes
    /// the base (Rules 9.9.1.4), then +blade effects stack on top (9.9.1.5).
    /// For current blade totals (e.g. "ブレードの合計"), Q116 (lines 2487-2488)
    /// confirms modified/current values are used instead.
    pub(crate) fn check_original_blade_filter(&self, condition: &Condition, card_id: i16) -> bool {
        if !condition.get_original_value().unwrap_or(false) {
            return true;
        }
        // Explicit per-card blade limit (「元々のブレードの数がNつ」): compare
        // the card's printed blade against blade_limit. This must run for
        // members too — the early return below only covers conditions whose
        // threshold rides on count/operator (heart-style comparisons).
        if let Some(limit) = condition.get_blade_limit() {
            let op = condition.get_blade_limit_operator().map(|o| o.as_str());
            let card_blade = self
                .game_state
                .card_database
                .get_card(card_id)
                .map(|c| c.blade)
                .unwrap_or(0);
            return compare_counts(op, card_blade, limit);
        }
        // For member cards, check_original_heart_filter handles the comparison
        if let Some(card) = self.game_state.card_database.get_card(card_id) {
            if card.is_member() {
                return true;
            }
        }
        if let Some(op) = condition.get_operator() {
            let threshold = condition.get_count().unwrap_or(0);
            let card_blade = self
                .game_state
                .card_database
                .get_card(card_id)
                .map(|c| c.blade)
                .unwrap_or(0);
            compare_counts(Some(op), card_blade, threshold)
        } else {
            true
        }
    }

    /// "元々持つハートの数より多い/少ない" — compare a member's current total hearts
    /// (base + heart modifiers from constant abilities) against its original base.
    ///
    /// Per Q172 (qa_data.json:1405-1406): "能力によって得たハートも含みます。
    /// ただし、エールによって得たブレードハートは含みません。" — ability-granted
    /// hearts ARE counted, but yell blade hearts are NOT.  The base comparison is
    /// against the card's printed hearts (total_hearts() = base_heart for members).
    /// Per Q149 (lines 1957-1958): "ハートの総数" = 基本ハート (basic hearts).
    /// This function sums heart_modifiers (ability-granted hearts) on top of
    /// base_hearts, then compares against base_hearts using the condition's operator.
    /// Rules 9.9.1.4→9.9.1.5 (ver.1.09 rules.txt) defines the application order:
    /// printed base → set-to-value → add/subtract.
    pub(crate) fn check_original_heart_filter(&self, condition: &Condition, card_id: i16) -> bool {
        if !condition.get_original_value().unwrap_or(false) {
            return true;
        }
        let op = match condition.get_operator() {
            Some(o) => o,
            None => return true,
        };
        let card = match self.game_state.card_database.get_card(card_id) {
            Some(c) => c,
            None => return true,
        };
        if !card.is_member() {
            return true;
        }
        let base_hearts = card.total_hearts();
        // Sum the STORED entries once each - the same sum as the sibling
        // `get_card_total_hearts` above. Asking `get_heart_modifier` per colour
        // added the Heart00 entry once per query (6 + 1 + 1 = 8 times), so a
        // card with one wildcard buff read as +8 hearts.
        let modifier_total: i16 = self
            .game_state
            .mods
            .heart_modifiers
            .get(&card_id)
            .map(|hm| hm.values().map(|e| e.total()).sum())
            .unwrap_or(0);
        let current_hearts = crate::constants::effective_stat(base_hearts, modifier_total);
        let verdict = compare_counts(Some(op), current_hearts, base_hearts);
        log::debug!(
            "[ORIG_HEART] card={} base={} current={} op={:?} -> {}",
            card_id,
            base_hearts,
            current_hearts,
            op,
            verdict
        );
        verdict
    }
}
