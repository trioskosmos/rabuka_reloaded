//! `describe_effect` — the 44-action rendering match.
//!
//! One match, not two: `describe_effect_en` / `describe_effect_ja` used to be
//! hand-maintained arm-for-arm duplicates over the same 44 wire strings, in
//! different orders (`reduce_live_card_set_limit` sat at position 43 in one and
//! 21 in the other). Adding an action type to one silently left the other
//! falling through to `effect.text`, so a new ability would describe itself in
//! English inside the Japanese output with no compile error and no test
//! failure. The sentence structure is genuinely per-language (Japanese needs
//! counters and particles where English needs articles), so both bodies survive
//! per arm; what is unified is the dispatch, the preamble, and the arm set.
//!
//! Split (B6, D201): the single 813-line match is now a dispatch over four
//! themed group matches (`describe_movement` / `describe_choice` /
//! `describe_modify` / `describe_flow`) sharing one [`DescribeCtx`]
//! preamble. Arm bodies are verbatim; only the grouping changed.

use super::*;

use crate::ability::enums::ActionType;
use crate::card::AbilityEffect;
#[cfg(feature = "no_std")]
use alloc::{string::String, vec::Vec};

/// Shared preamble bindings every arm group reads (computed once in
/// [`describe_effect`], passed by reference to the group matches).
struct DescribeCtx<'a> {
    ct: &'a str,
    c: Option<u8>,
    t: Option<&'a str>,
    s: Option<&'a str>,
    d: Option<&'a str>,
    gn: String,
}

/// Describe one ability effect in the requested language.
///
/// This was two hand-maintained functions - `describe_effect_en` and
/// `describe_effect_ja` - with an arm-for-arm identical 44-arm match over the
/// same 44 wire strings. They were not always in the same order
/// (`reduce_live_card_set_limit` sat at position 43 in one and 21 in the
/// other), which is harmless for distinct literals but is the kind of drift
/// that precedes a real divergence.
///
/// The duplication had a concrete failure mode: add an action type to one
/// match and the other silently falls through to `_ => effect.text`, so a new
/// ability would describe itself in English inside the Japanese output (or the
/// reverse) with no compile error and no test failure. One match cannot drift.
///
/// Note the sentence structure is genuinely per-language, not a set of labels:
/// Japanese needs counters and particles where English needs articles, so both
/// bodies survive per arm. What is unified is the dispatch, the preamble, and
/// the set of arms. Dispatch is on the typed `ActionType` (D55), not wire
/// strings, so a renamed variant fails to compile here instead of falling
/// through to the text fallback.
pub fn describe_effect(effect: &AbilityEffect, ja: bool) -> String {
    let ct_binding = effect.filter().card_type.as_ref();
    let ctx = DescribeCtx {
        ct: card_type_label_inner(ct_binding.map(|ct| ct.as_card_str()), ja),
        c: effect.count,
        t: effect.target.as_deref(),
        s: effect.source.map(|z| z.as_str()),
        d: effect.destination.map(|z| z.as_str()),
        gn: group_label(effect.filter().group_names.as_deref()),
    };

    match effect.action {
        ActionType::ReplacementAppearWait
        | ActionType::CountAsMultiple
        | ActionType::MoveCards
        | ActionType::DrawCard
        | ActionType::GainResource
        | ActionType::ChangeState
        | ActionType::ModifyScore
        | ActionType::PositionChange => describe_movement(effect, ja, &ctx),
        ActionType::Select
        | ActionType::SelectCards
        | ActionType::LookAt
        | ActionType::Reveal
        | ActionType::PayEnergy
        | ActionType::LookAndSelect
        | ActionType::Restriction
        | ActionType::GainAbility
        | ActionType::GrantBladeHeart
        | ActionType::DoNothing
        | ActionType::Sequential
        | ActionType::Choice
        | ActionType::PlayBatonTouch
        | ActionType::ModifyRequiredHearts
        | ActionType::ModifyRequiredHeartsGlobal
        | ActionType::ActivateAbility
        | ActionType::SetCardIdentity
        | ActionType::ReduceLiveCardSetLimit => describe_choice(effect, ja, &ctx),
        ActionType::SetBladeCount
        | ActionType::SetHeartType
        | ActionType::SetBladeType
        | ActionType::DiscardUntilCount
        | ActionType::DrawUntilCount
        | ActionType::ModifyCost
        | ActionType::ModifyYellCount
        | ActionType::PerformYell
        | ActionType::ReYell
        | ActionType::SpecifyHeartColor
        | ActionType::TransformHeartColors
        | ActionType::PlaceEnergyUnderMember
        | ActionType::InvalidateAbility => describe_modify(effect, ja, &ctx),
        ActionType::ChooseTargetPlayer
        | ActionType::RepeatProcedure
        | ActionType::SequentialCost
        | ActionType::RevealUntilLiveCard
        | ActionType::GainAbilityFromSource
        | ActionType::ConditionalOnOptional
        | ActionType::ConditionalOnResult
        | ActionType::ConditionalAlternative
        | ActionType::SelectNumber
        | ActionType::ModifyYellSource
        | ActionType::SuppressAbilityTrigger
        | ActionType::Shuffle => describe_flow(effect, ja, &ctx),
        _ => effect.text.to_string(),
    }
}

fn describe_movement(effect: &AbilityEffect, ja: bool, ctx: &DescribeCtx<'_>) -> String {
    let DescribeCtx { ct, c, t, s, d, gn } = ctx;
    let (ct, c, t, s, d, gn) = (*ct, *c, *t, *s, *d, gn.as_str());
    match effect.action {
        ActionType::ReplacementAppearWait => {
            // A replacement rule, not an event: it states how members ENTER an area.
            // 「正面のエリア」 is read as the centre area (see
            // GameState::replacement_appear_wait_applies). Rendered with icons and an
            // explicit 「置き換え」 so it reads as a UI prompt and does not come out
            // byte-identical to the node's own text.
            let limit = effect.filter().heart_total_limit.unwrap_or(0);
            if ja {
                format!(
                    "置き換え：{{{{center.png|センター}}}}エリアに、元々持つハートが{limit}つ以下のメンバーは、{{{{icon_blade.png|ウェイト}}}}状態で登場する"
                )
            } else {
                format!("Replacement: members with {limit} or fewer printed hearts appear in wait in {{center.png|the centre}} area")
            }
        }
        ActionType::CountAsMultiple => {
            // A counting weight, consumed by the count path.
            let weight = effect.filter().count_as.unwrap_or(2);
            let by = group_label(effect.filter().counted_by.as_deref());
            if ja {
                if by.is_empty() {
                    format!("このカードは{weight}枚として扱う")
                } else {
                    format!("{by}のカードの効果による枚数の数え方では、このカードは{weight}枚として扱う")
                }
            } else if by.is_empty() {
                format!("This card counts as {weight}")
            } else {
                format!("When counted by {by} card effects, this card counts as {weight}")
            }
        }
        ActionType::MoveCards => {
            let dest = zone_label_inner(d, ja);
            match s {
                Some("those_cards") | Some("all_selected") => {
                    if ja {
                        format!("選択したカードを{}に置く", dest)
                    } else {
                        format!("Move the selected card(s) to {}", dest)
                    }
                }
                _ => {
                    let src = zone_label_inner(s, ja);
                    let mut result = if ja {
                        let count_str = if c == Some(1) {
                            format!("{}の{}", 1, ct)
                        } else {
                            format!("{}枚の{}", c.unwrap_or(1), ct)
                        };
                        format!("{}を{}から{}に置く", count_str, src, dest)
                    } else {
                        format!("Place {} from {} to {}", maybe_plural(c, ct), src, dest)
                    };
                    if let Some("wait") = effect.filter().state_change.as_ref().map(|s| s.as_str()) {
                        result += if ja { "（レスト）" } else { " (rest)" };
                    }
                    result
                }
            }
        }
        ActionType::DrawCard => {
            if ja {
                let count_str = if c == Some(1) {
                    "1枚".to_string()
                } else {
                    format!("{}枚", c.unwrap_or(1))
                };
                if let Some(src) = s {
                    format!("{}から{}引く", zone_label_inner(Some(src), true), count_str)
                } else {
                    format!("{}引く", count_str)
                }
            } else if let Some(src) = s {
                format!(
                    "Draw {} from {}",
                    maybe_plural(c, "card"),
                    zone_label_inner(Some(src), false)
                )
            } else {
                maybe_plural(c, "card")
            }
        }
        ActionType::GainResource => {
            let r_binding = effect.filter().resource.as_deref();
            let r = resource_label_inner(r_binding, ja);
            let dur_binding = effect.filter().duration.as_deref();
            let dur = dur_binding.and_then(|d| {
                let lbl = duration_label_inner(Some(d), ja);
                if lbl.is_empty() {
                    None
                } else {
                    Some(lbl)
                }
            });
            let dur_str = dur
                .map(|d| if ja { format!("（{}）", d) } else { format!(" {}", d) })
                .unwrap_or_default();
            let count_str = if ja {
                if c == Some(1) {
                    r.to_string()
                } else {
                    format!("{} {}", c.unwrap_or(1), r)
                }
            } else {
                maybe_plural(c, r)
            };
            match t {
                Some("opponent") if ja => format!("相手に{}を与える{}", count_str, dur_str),
                Some("opponent") => format!("Give {} to opponent{}", count_str, dur_str),
                _ if ja => format!("{}{}を得る{}", count_str, gn, dur_str),
                _ => format!("Gain {}{}{}", count_str, gn, dur_str),
            }
        }
        ActionType::ChangeState => {
            let verb_binding = effect.filter().state_change.as_ref().map(|s| s.as_str());
            let verb = state_verb_inner(verb_binding, ja);
            let cnt = c.unwrap_or(1);
            if ja {
                let who = match t {
                    Some("opponent") => "相手の",
                    _ => "",
                };
                let loc = s.map(|src| zone_label_inner(Some(src), true)).unwrap_or("");
                let lim = effect.filter().cost_limit
                    .map(|cl| format!("（コスト{}以下）", cl))
                    .unwrap_or_default();
                if loc.is_empty() {
                    format!("{}を{}体{}{}にする{}", who, cnt, gn, verb, lim)
                } else {
                    format!("{}の{}{}体{}を{}にする{}", who, loc, cnt, gn, verb, lim)
                }
            } else {
                let who = match t {
                    Some("opponent") => "opponent ",
                    _ => "",
                };
                let loc = s
                    .map(|src| format!(" on {}", zone_label_inner(Some(src), false)))
                    .unwrap_or_default();
                let lim = effect.filter().cost_limit
                    .map(|cl| format!(" (cost ≤ {})", cl))
                    .unwrap_or_default();
                format!("{} {}{}{} {}{}", verb, cnt, gn, loc, who, lim)
                    .trim()
                    .to_string()
            }
        }
        ActionType::ModifyScore => {
            let val = effect.filter().value.unwrap_or(1);
            let op_binding = effect.filter().operation .map(|op| op.as_str());
            let op = op_binding.unwrap_or("add");
            if ja {
                if op == "subtract" {
                    format!("スコアを{}減らす", val)
                } else {
                    format!("スコアを{}増やす", val)
                }
            } else if op == "subtract" {
                format!("Subtract {} from score", val)
            } else {
                format!("Add {} to score", val)
            }
        }
        ActionType::PositionChange => {
            if let Some(ep) = effect.filter().exclude_position.as_deref() {
                if ja {
                    format!("{}を避けてポジションチェンジ", ep)
                } else {
                    format!("Move a{} member away from {}", gn, ep)
                }
            } else if c == Some(1) || c.is_none() {
                if ja {
                    format!("ポジションチェンジ{}", gn)
                } else {
                    format!("Change position of a{} member", gn)
                }
            } else if ja {
                format!("{}体ポジションチェンジ{}", c.unwrap_or(1), gn)
            } else {
                format!("Change position of {}{} members", c.unwrap_or(1), gn)
            }
        }
        _ => unreachable!("describe_movement dispatch mismatch"),
    }
}

fn describe_choice(effect: &AbilityEffect, ja: bool, ctx: &DescribeCtx<'_>) -> String {
    let DescribeCtx { ct, c, t: _, s, d: _, gn } = ctx;
    let (ct, c, s, gn) = (*ct, *c, *s, gn.as_str());
    match effect.action {
        ActionType::Select | ActionType::SelectCards => {
            let src = zone_label_inner(s, ja);
            let opt = if effect.optional.unwrap_or(false) {
                if ja {
                    "（任意）"
                } else {
                    " (optional)"
                }
            } else {
                ""
            };
            if ja {
                format!(
                    "{}から{}枚の{}{}を選ぶ",
                    src,
                    c.unwrap_or(1),
                    ct,
                    opt
                )
            } else {
                format!("Select {} from {}{}{}", maybe_plural(c, ct), src, gn, opt)
            }
        }
        ActionType::LookAt => {
            if ja {
                let count_str = if c == Some(1) {
                    "1枚".to_string()
                } else {
                    format!("{}枚", c.unwrap_or(1))
                };
                format!("{}のカードを{}見る", zone_label_inner(s, true), count_str)
            } else {
                format!(
                    "Look at {} from {}",
                    maybe_plural(c, "card"),
                    zone_label_inner(s, false)
                )
            }
        }
        ActionType::Reveal => {
            if ja {
                let count_str = if c == Some(1) {
                    "1枚".to_string()
                } else {
                    format!("{}枚", c.unwrap_or(1))
                };
                format!("{}のカードを{}公開する", zone_label_inner(s, true), count_str)
            } else {
                format!(
                    "Reveal {} from {}",
                    maybe_plural(c, "card"),
                    zone_label_inner(s, false)
                )
            }
        }
        ActionType::PayEnergy => {
            let opt = if effect.optional.unwrap_or(false) {
                if ja {
                    "（任意）"
                } else {
                    " (optional)"
                }
            } else {
                ""
            };
            if ja {
                format!("エネルギーを{}払う{}", c.unwrap_or(1), opt)
            } else {
                format!("Pay {} energy{}", c.unwrap_or(1), opt)
            }
        }
        ActionType::LookAndSelect => {
            let c = effect.compound_branch();
            let look_count = c.and_then(|c| c.look_action.as_ref()).and_then(|a| a.count);
            let select_count = c
                .and_then(|c| c.select_action.as_ref())
                .and_then(|a| a.count);
            let select_dest: Option<&str> = c
                .and_then(|c| c.select_action.as_ref())
                .and_then(|a| a.destination.map(|z| z.as_str()))
                .map(|s| zone_label_inner(Some(s), ja));
            if let (Some(lc), Some(sc)) = (look_count, select_count) {
                if ja {
                    if sc == 1 {
                        format!("{}枚見て、1枚を{}に選ぶ", lc, select_dest.unwrap_or("手札"))
                    } else {
                        format!(
                            "{}枚見て、{}枚を{}に選ぶ",
                            lc,
                            sc,
                            select_dest.unwrap_or("手札")
                        )
                    }
                } else if sc == 1 {
                    format!(
                        "Look at {}; pick 1 to {}",
                        plural(lc, "card"),
                        select_dest.unwrap_or("hand")
                    )
                } else {
                    format!(
                        "Look at {}; pick {} to {}",
                        plural(lc, "card"),
                        sc,
                        select_dest.unwrap_or("hand")
                    )
                }
            } else if ja {
                "カードを見て選ぶ".to_string()
            } else {
                "Look at cards → pick".to_string()
            }
        }
        ActionType::Restriction => {
            let rt_binding = effect.filter().restriction_type.as_deref();
            let rt = rt_binding.unwrap_or(if ja { "制限" } else { "restriction" });
            if ja {
                match rt {
                    "cannot_baton_touch" => "バトンタッチでは控え室に置かれない".to_string(),
                    "cannot_activate" => "起動できない".to_string(),
                    "cannot_activate_by_effect" => "効果によってはアクティブにならない".to_string(),
                    "cannot_live" => "ライブできない".to_string(),
                    "cannot_play" => "プレイできない".to_string(),
                    "cannot_place" => "成功ライブカード置き場に置くことができない".to_string(),
                    "cannot_wait_by_effect" => "相手の効果によってはウェイトしない".to_string(),
                    other => format!("{}制限を適用", other),
                }
            } else {
                match rt {
                    "cannot_baton_touch" => {
                        "Cannot be replaced by a baton touch (except from excluded groups)"
                            .to_string()
                    }
                    "cannot_activate" => "Cannot be activated".to_string(),
                    "cannot_activate_by_effect" => "Cannot be activated by card effects".to_string(),
                    "cannot_live" => "Cannot perform a live".to_string(),
                    "cannot_play" => "Cannot be played".to_string(),
                    "cannot_place" => "Cannot be placed in the success live card zone".to_string(),
                    "cannot_wait_by_effect" => {
                        "Do not go to Wait by opponent's effects".to_string()
                    }
                    other => format!("Restriction: {}", other),
                }
            }
        }
        ActionType::GainAbility => match (ja, effect.filter().ability_gain.as_deref()) {
            (true, Some(ref ga)) => format!("アビリティを得る：{}", ga),
            (true, None) => "アビリティを得る".to_string(),
            (false, Some(ref ga)) => format!("Gain ability: {}", ga),
            (false, None) => "Gain ability".to_string(),
        },

        // ver.1.09 / PL!-bp8-023 Snow halation ab#0: the orange blade heart
        // grant. Evaluated lazily at yell time, so the describe text is the
        // card's own wording, not a materialised target list.
        ActionType::GrantBladeHeart => {
            if ja {
                "エールによって公開されるコスト4以下のブレードハートを持たないメンバーカードはb_heart08を持つ"
                    .to_string()
            } else {
                "Yell-revealed members of cost 4 or less without blade hearts gain the orange blade heart (b_heart08)"
                    .to_string()
            }
        }
        ActionType::DoNothing => String::new(),
        ActionType::Sequential => {
            if let Some(actions) = effect.actions() {
                let parts: Vec<String> =
                    actions.iter().map(|a| describe_effect(a.as_ref(), ja)).collect();
                if parts.len() == 1 {
                    parts[0].clone()
                } else if ja {
                    format!("{}、その後{}", parts[..parts.len() - 1].join("、"), parts.last().unwrap())
                } else {
                    format!(
                        "{}; then {}",
                        parts[..parts.len() - 1].join("; "),
                        parts.last().unwrap()
                    )
                }
            } else {
                effect.text.to_string()
            }
        }
        ActionType::Choice => {
            if ja {
                "1つを選ぶ".to_string()
            } else {
                "Choose 1".to_string()
            }
        }
        ActionType::PlayBatonTouch => {
            if ja {
                let suffix = if c == Some(1) {
                    String::new()
                } else {
                    format!("（{}体）", c.unwrap_or(1))
                };
                format!("バトンタッチ{}", suffix)
            } else {
                format!(
                    "Baton touch {} member{}",
                    c.unwrap_or(1),
                    if c == Some(1) { "" } else { "s" }
                )
            }
        }
        ActionType::ModifyRequiredHearts | ActionType::ModifyRequiredHeartsGlobal => {
            let val = effect.filter().value.unwrap_or(1);
            if val == 0 {
                if ja {
                    "必要ハートをクリア".to_string()
                } else {
                    "Clear required hearts".to_string()
                }
            } else if val > 0 {
                if ja {
                    format!("必要ハートを{}増やす", val)
                } else {
                    format!("Increase required hearts by {}", val)
                }
            } else if ja {
                format!("必要ハートを{}減らす", (val as i32).unsigned_abs())
            } else {
                format!(
                    "Decrease required hearts by {}",
                    (val as i32).unsigned_abs()
                )
            }
        }
        ActionType::ActivateAbility => match (ja, effect.filter().target_trigger.as_deref()) {
            (true, Some(ref at)) => format!("{}アビリティを発動", at),
            (true, None) => "アビリティを発動".to_string(),
            (false, Some(ref at)) => format!("Activate {} ability", at),
            (false, None) => "Activate ability".to_string(),
        },
        ActionType::SetCardIdentity => match (ja, effect.filter().identities.as_deref()) {
            (true, Some(ids)) => format!("扱い：{}", ids.join(", ")),
            (true, None) => "カードの扱いを設定".to_string(),
            (false, Some(ids)) => format!("Treat as: {}", ids.join(", ")),
            (false, None) => "Set card identity".to_string(),
        },
        ActionType::ReduceLiveCardSetLimit => {
            if ja {
                format!(
                    "次のライブカードセットフェイズの上限を{}減らす",
                    c.unwrap_or(1)
                )
            } else {
                format!(
                    "Reduce the live card placement limit next Live Set phase by {}",
                    c.unwrap_or(1)
                )
            }
        }
        _ => unreachable!("describe_choice dispatch mismatch"),
    }
}

fn describe_modify(effect: &AbilityEffect, ja: bool, ctx: &DescribeCtx<'_>) -> String {
    let DescribeCtx { ct: _, c, t: _, s, d: _, gn: _ } = ctx;
    let (c, s) = (*c, *s);
    match effect.action {
        ActionType::SetBladeCount => {
            if ja {
                format!("ブレードを{}に設定", c.unwrap_or(0))
            } else {
                format!("Set blade to {}", c.unwrap_or(0))
            }
        }
        ActionType::SetHeartType => match (ja, effect.filter().heart_type.as_deref()) {
            (true, Some(ref ht)) => format!("ハートタイプを{}に設定", ht),
            (true, None) => "ハートタイプを設定".to_string(),
            (false, Some(ref ht)) => format!("Set heart type to {}", ht),
            (false, None) => "Set heart type".to_string(),
        },
        ActionType::SetBladeType => match (ja, effect.filter().blade_type.as_deref()) {
            (true, Some(ref bt)) => format!("ブレードタイプを{}に設定", bt),
            (true, None) => "ブレードタイプを設定".to_string(),
            (false, Some(ref bt)) => format!("Set blade type to {}", bt),
            (false, None) => "Set blade type".to_string(),
        },
        ActionType::DiscardUntilCount => {
            let n = effect.filter().target_count.unwrap_or(1);
            if ja {
                format!("手札が{}枚になるまで捨てる", n)
            } else {
                format!(
                    "Discard down to {} card{} in hand",
                    n,
                    if effect.filter().target_count == Some(1) {
                        ""
                    } else {
                        "s"
                    }
                )
            }
        }
        ActionType::DrawUntilCount => {
            let n = effect.filter().target_count.unwrap_or(1);
            if ja {
                let from = s
                    .map(|src| format!("{}から", zone_label_inner(Some(src), true)))
                    .unwrap_or_default();
                format!("手札が{}枚になるまで{}引く", n, from)
            } else {
                let from = s
                    .map(|src| format!(" from {}", zone_label_inner(Some(src), false)))
                    .unwrap_or_default();
                format!(
                    "Draw until {} card{} in hand{}",
                    n,
                    if effect.filter().target_count == Some(1) {
                        ""
                    } else {
                        "s"
                    },
                    from
                )
            }
        }
        ActionType::ModifyCost => {
            let op_binding = effect.filter().operation .map(|op| op.as_str());
            let op = op_binding.unwrap_or("subtract");
            // Set-cost (「コストはNになる」) uses the absolute `value` field,
            // not the additive count — e.g. LL-bp7-001 sets cost to 10.
            if op == "set" {
                match effect.filter().value.map(i16::from) {
                    Some(v) if ja => format!("コストは{}になる", v),
                    Some(v) => format!("Cost becomes {}", v),
                    None if ja => "コストを設定".to_string(),
                    None => "Set cost".to_string(),
                }
            } else {
                let amt = c.unwrap_or(1);
                if ja {
                    if op == "subtract" {
                        format!("{{{{icon_energy.png|E}}}}を{}減らす", amt)
                    } else {
                        format!("{{{{icon_energy.png|E}}}}を{}増やす", amt)
                    }
                } else if op == "subtract" {
                    format!("Reduce cost by {}", amt)
                } else {
                    format!("Increase cost by {}", amt)
                }
            }
        }
        ActionType::ModifyYellCount => {
            let op_binding = effect.filter().operation .map(|op| op.as_str());
            let op = op_binding.unwrap_or("add");
            let amt = c.unwrap_or(1);
            if ja {
                if op == "subtract" {
                    format!("エール回数を{}減らす", amt)
                } else {
                    format!("エール回数を{}増やす", amt)
                }
            } else if op == "subtract" {
                format!("Reduce yell count by {}", amt)
            } else {
                format!("Increase yell count by {}", amt)
            }
        }
        ActionType::PerformYell => {
            let amt = c.unwrap_or(1);
            let max = effect.filter().repeat_limit.unwrap_or(amt);
            if ja {
                if amt == max {
                    format!("エールを{}回行う", amt)
                } else {
                    format!("最大{}回エールを行う", max)
                }
            } else if amt == max {
                format!("Perform {} yell{}", amt, if amt == 1 { "" } else { "s" })
            } else {
                format!(
                    "Perform up to {} yell{}",
                    max,
                    if max == 1 { "" } else { "s" }
                )
            }
        }
        ActionType::ReYell => {
            let lose = effect.filter().lose_blade_hearts.unwrap_or(false);
            if ja {
                let suffix = if lose { "（ブレード/ハートを失う）" } else { "" };
                format!("再エール{}", suffix)
            } else {
                format!("Re-yell{}", if lose { " (lose blade/hearts)" } else { "" })
            }
        }
        ActionType::SpecifyHeartColor => {
            if ja {
                "ハートの色を指定する".to_string()
            } else {
                "Choose a heart color".to_string()
            }
        }
        // Solitude Rain (PL!N-bp8-026-L): the printed node text names the raw
        // heart tokens, so reusing it as the fallback made both EN and JA
        // prompts identical to the Japanese source string. Render the actual
        // source→destination colour transformation instead.
        ActionType::TransformHeartColors => {
            let sources = effect.filter().heart_colors.as_slice()
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join(" + ");
            let dest = effect.filter().heart_color.as_deref().unwrap_or("heart06");
            if ja {
                format!("{sources}を{dest}に変換する")
            } else {
                format!("Transform {sources} into {dest}")
            }
        }
        ActionType::PlaceEnergyUnderMember => {
            let e = effect.filter().energy_count.or(c).unwrap_or(1);
            if ja {
                format!("このメンバーの下にエネルギーを{}枚置く", e)
            } else {
                format!("Place {} energy under this member", e)
            }
        }
        ActionType::InvalidateAbility => {
            if ja {
                "アビリティを無効にする".to_string()
            } else {
                "Cancel an ability".to_string()
            }
        }
        _ => unreachable!("describe_modify dispatch mismatch"),
    }
}

fn describe_flow(effect: &AbilityEffect, ja: bool, ctx: &DescribeCtx<'_>) -> String {
    let DescribeCtx { ct: _, c, t: _, s: _, d: _, gn: _ } = ctx;
    let c = *c;
    match effect.action {
        ActionType::ChooseTargetPlayer => {
            if ja {
                "自分か相手を選ぶ".to_string()
            } else {
                "Choose self or opponent".to_string()
            }
        }
        ActionType::RepeatProcedure => {
            let max = effect.filter().repeat_limit.unwrap_or(c.unwrap_or(1));
            if ja {
                format!("最大{}回繰り返す", max)
            } else {
                format!("Repeat up to {} times", max)
            }
        }
        ActionType::SequentialCost => {
            if let Some(costs) = effect.actions() {
                let parts: Vec<String> = costs.iter().map(|c| describe_cost(c.as_ref(), ja)).collect();
                let combined = parts.join("\n");
                if costs.last().and_then(|c| c.optional).unwrap_or(false) {
                    if ja {
                        format!("{}\n（またはスキップ）", combined)
                    } else {
                        format!("{}\n(or skip)", combined)
                    }
                } else {
                    combined
                }
            } else {
                effect.text.to_string()
            }
        }
        ActionType::RevealUntilLiveCard => {
            if ja {
                "ライブカードが出るまでデッキを公開する".to_string()
            } else {
                "Reveal from deck until a live card appears".to_string()
            }
        }
        ActionType::GainAbilityFromSource => {
            if ja {
                "アビリティをコピーする".to_string()
            } else {
                "Copy an ability".to_string()
            }
        }
        ActionType::ConditionalOnOptional => {
            let c = effect.compound_branch();
            let parts: Vec<String> = [c
                .and_then(|c| c.conditional_action.as_ref())
                .map(|a| describe_effect(a, ja))]
            .into_iter()
            .flatten()
            .collect();
            if parts.is_empty() {
                if ja {
                    "コストを払うかスキップ".to_string()
                } else {
                    "Pay cost or skip".to_string()
                }
            } else if ja {
                format!("コストを払うかスキップ：{}", parts.join("、"))
            } else {
                format!("Pay cost or skip: {}", parts.join("; "))
            }
        }
        ActionType::ConditionalOnResult => {
            let c = effect.compound_branch();
            let parts: Vec<String> = [
                c.and_then(|c| c.primary_effect.as_ref())
                    .map(|a| describe_effect(a, ja)),
                c.and_then(|c| c.followup_action.as_ref())
                    .map(|a| describe_effect(a, ja)),
            ]
            .into_iter()
            .flatten()
            .collect();
            if parts.is_empty() {
                effect.text.to_string()
            } else if ja {
                parts.join("、その後")
            } else {
                parts.join("; then ")
            }
        }
        ActionType::ConditionalAlternative => {
            let c = effect.compound_branch();
            let primary = c
                .and_then(|c| c.primary_effect.as_ref())
                .map(|a| describe_effect(a, ja));
            let alt = effect.filter().alternative_effect.as_deref()
                .as_ref()
                .map(|a| describe_effect(a, ja));
            match (primary, alt) {
                (Some(p), Some(a)) if ja => format!("どちらか：{} / または：{}", p, a),
                (Some(p), Some(a)) => format!("Either: {} / Or: {}", p, a),
                (Some(p), None) => p,
                (None, Some(a)) => a,
                (None, None) => effect.text.to_string(),
            }
        }
        ActionType::SelectNumber => {
            if ja {
                format!("数を{}つ選ぶ", c.unwrap_or(1))
            } else {
                format!("Choose a number ({})", c.unwrap_or(1))
            }
        }
        ActionType::ModifyYellSource => {
            let bottom = effect.filter().yell_source.as_deref() == Some("deck_bottom");
            if ja {
                if bottom {
                    "エールはデッキの下から行う".to_string()
                } else {
                    "エールの行う場所を変更".to_string()
                }
            } else if bottom {
                "Perform yells from the bottom of the deck instead of the top".to_string()
            } else {
                "Modify the yell source".to_string()
            }
        }
        ActionType::SuppressAbilityTrigger => {
            let live_start = effect.filter().suppressed_trigger.as_deref() == Some("live_start");
            match (ja, live_start) {
                (true, true) => "ライブ開始時能力は発動しない".to_string(),
                (true, false) => "能力は発動しない".to_string(),
                (false, true) => "Live Start abilities do not activate".to_string(),
                (false, false) => "Abilities do not activate".to_string(),
            }
        }
        // The shuffle action renders the shuffle itself. The zone the shuffle applies
        // to is carried by the surrounding sequential (a select→shuffle→place chain
        // shuffles the SELECTED cards, which the engine models as a `shuffle: true`
        // flag on the move leg — see `execute_shuffle`'s zone match), so the
        // template deliberately does not read `target`: on the one corpus node that
        // carries a standalone shuffle (ability 900, PL!S-cl1-013-CL) the parser
        // stamped a zone word into `target`, which the engine reads as the PLAYER
        // selector. Rendering that field would print the parser's artifact.
        ActionType::Shuffle => {
            if ja {
                "それらをシャッフルする".to_string()
            } else {
                "Shuffle them".to_string()
            }
        }
        _ => unreachable!("describe_flow dispatch mismatch"),
    }
}

pub fn describe_effect_en(effect: &AbilityEffect) -> String {
    describe_effect(effect, false)
}

pub fn describe_effect_ja(effect: &AbilityEffect) -> String {
    describe_effect(effect, true)
}
