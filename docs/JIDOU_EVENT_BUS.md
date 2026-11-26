# Jidou (`自動`) Event Bus Architecture

> **Status:** Complete replacement live — **all 95 unique `自動` abilities** are classified into `WatchMask(u16)` (zero `Legacy` fallback, enforced by `every_jidou_ability_in_corpus_has_a_non_empty_watch_mask`), and the old ~720-line polling scanner in `trigger.rs` (`condition_is_event_based`, `is_stale_discard_condition`, `AutoScanZone`, `claim_batch_slot`, `hooked_by_foreign_cause`, `requires_this_move`, `effect_is_ability_resolution_watcher`) has been **deleted**.

## 1. Why the Legacy Polling Scanner Broke on BP08

Under the Love Live! OCG rules (§9.7), every `自動` (auto) ability has **two separate parts**:

1. **Trigger event** — *what happened* to arm the ability (e.g. "placed in the success live zone", "your main deck refreshed", "a card moved from waitroom to deck").
2. **Intervening-if condition** — *what board state must hold* when it triggers and resolves (e.g. "your success live zone has ≤1 card").

Historically, both the parser (`cards/abilities.json`) and the engine (`engine/src/core/game_state/abilities/trigger.rs`) collapsed both into a single `effect.condition` tree and re-evaluated it on every polling pass (`trigger_auto_abilities_for_player_with_event`). That caused three recurring classes of bugs as BP08 introduced new trigger shapes:

| BP08 Card | Printed Trigger | Legacy Condition Shape | Failure Mode Under Polling |
| :--- | :--- | :--- | :--- |
| `PL!-bp8-021-L` それは僕たちの奇跡 | このカードが成功ライブカード置き場に置かれたとき、成功ライブが1枚以下の場合 | `card_count_condition { location: success_live_card_zone, count <= 1 }` | `0 <= 1` evaluated `true` while still in `live_card_zone` during performance, firing prematurely before live victory determination (QA Q330). |
| `PL!N-bp8-011-P` ミア・テイラー | 自分のデッキがリフレッシュしたとき | `location_condition { location: deck }` | Evaluated `main_deck.len() >= 1` (`true`) on **every** scan — firing Mia's draw-2-discard-1 even when no refresh occurred. |
| `PL!HS-bp8-001-P` 日野下花帆 | 自分の控え室にあるカードがデッキに置かれたとき | `location_condition { location: discard, locations: [discard, deck] }` | Tripped `is_stale_discard_condition` on stage because `location == "discard"` looked like a waitroom-only trigger (QA Q339). |
| `PL!HS-bp8-018-L` Holiday∞Holiday | エールによって公開された自分のカードが効果でいずれかの領域に移動したとき | `movement_condition { trigger_event: area_move, location: revealed_cards }` | Overloaded stage `area_move` for revealed-card zone moves. |
| `PL!HS-bp8-005-P` 徒町小鈴 | 自分のステージにほかの『DOLLCHESTRA』のメンバーがいないとき | `group_condition { negation: true, exclude_self: true }` | True **state-based** invariant — the one shape that legitimately wants state evaluation rather than a discrete mutation event. |

To keep the polling scanner from misfiring, `trigger.rs` accumulated a stack of negative exclusion guards (`is_stale_discard_condition`, `effect_is_ability_resolution_watcher`, `hooked_by_foreign_cause`, `requires_this_move`, `claim_batch_slot`, `just_completed_ability_key`) alongside 30+ transient tracking fields on `GameState`.

---

## 2. The Event-Driven Design

The replacement splits **subscription** (`WatchMask(u16)` / `WatchEvent`) from **dispatch** (`event_bus.rs`):

```mermaid
flowchart LR
    M["Mutation site<br/>(Player::refresh, LVD placement, zone moves, ...)"] -->|"emit_event(GameEvent) /<br/>active_event_mask()"| EB["event_bus.rs<br/>(flush_events + dispatch_event_scan)"]
    A["Ability::watch_mask()<br/>(cached OnceLock, all 95 自動)"] -->|"watch_mask.intersects(active_mask)"| EB
    EB -->|"intervening-if holds &<br/>use_limit allows"| AQ["GameState::ability_queue"]
```

### Key Modules

* **[`engine/src/core/card/watch.rs`](../engine/src/core/card/watch.rs)** — defines `WatchMask(u16)` (12 event-family bits), `WatchEvent`, and `classify_watch(&Ability)`.
  * Cached once per decoded ability slot in `Ability::watch_event: OnceLock<WatchEvent>` (`#[serde(skip)]`, zero bytecode/wire change, O(1) after first read, pure fallback on `no_std`).
  * Multi-trigger `or_condition` cards simply set multiple bits (e.g. `WatchMask::APPEARANCE | WatchMask::AREA_MOVED`).
  * Enforced by corpus test: `every_jidou_ability_in_corpus_has_a_non_empty_watch_mask` in `engine/tests/test_modules/jidou/event_bus_migration_test.rs`.
* **[`engine/src/core/game_state/abilities/event_bus.rs`](../engine/src/core/game_state/abilities/event_bus.rs)** — the **single** `自動` dispatcher in the engine:
  * **Pure-push events** (`GameEvent::PlacedInSuccessZone`, `GameEvent::DeckRefreshed`) are emitted explicitly onto `GameState::pending_events`, matched once against subscribers, and consumed by `flush_events()`.
  * **Mutation-emitted mask events** (`GameEvent::OrientationChanged`, `GameEvent::MemberAppeared`, `GameEvent::AreaMoved`, `GameEvent::CardMoved`) are emitted from their single mutation choke points (`record_state_change`, `record_card_appearance`, `record_movement`) and folded into `active_mask` during `dispatch_event_scan`.
  * **Mask-gated dispatch** (`dispatch_event_scan`) computes `active_event_mask | pushed_mask` for the current mutation batch and evaluates **only** `自動` abilities whose `watch_mask()` intersects it (`WatchMask::STATE_CHANGED` is strictly event-window scoped via `recently_state_changed` / `OrientationChanged`, never held open by `turn_state_changes`; `AUTO_REFRESH` also flushes `DeckRefreshed`).
  * Permanent diagnostics are emitted under `[EVENT_BUS]` when `RUST_LOG=debug`.
* **[`engine/src/core/game_state/abilities/trigger.rs`](../engine/src/core/game_state/abilities/trigger.rs)** — reduced to thin delegators (`trigger_auto_abilities_for_player*` → `dispatch_event_scan`) plus non-`自動` queue/invalidation helpers.

---

## 3. Complete `WatchMask` Coverage Across All 95 Unique `自動` Abilities

| `WatchMask` Bit | Count | Dispatch Mode | Retired Legacy Mechanism |
| :--- | ---: | :--- | :--- |
| `PLACED_IN_SUCCESS_ZONE` | 1 | Pure push (`GameEvent::PlacedInSuccessZone`) | `AutoScanZone::SuccessLive`, `AUTO_LIVE_SKIP_SUCCESS_ZONE` |
| `DECK_REFRESHED` | 1 | Pure push (`GameEvent::DeckRefreshed`) | False-firing `location_condition { location: deck }` |
| `ABILITY_RESOLVED` | 4 | Pure push (`trigger_each_time_for_member`) | `effect_is_ability_resolution_watcher` in 3 loops |
| `STATE_INVARIANT` | 1 | Always active (true state invariant: 徒町小鈴) | Q335 baton window vs Q336 non-baton rule action |
| `ZONE_CHANGE` | 23 | Mask-gated (`moved_cards` / `batch_movements`) | `is_stale_discard_condition` + `AutoScanZone` |
| `AREA_MOVED` | 18 | Mask-gated (`turn_area_movements` / `cards_moved_this_turn`) | `condition_is_event_based` recursion |
| `YELL_REVEALED` | 18 | Mask-gated (`yell_occurred` / `revealed_cards`) | Unconditional live/stage polling |
| `BATON_TOUCH` | 8 | Mask-gated (`baton_touch_*`) | Unconditional stage polling |
| `APPEARANCE` | 10 | Mask-gated (`recently_appeared_cards` / `debut_count`) | `Condition::Appearance` ad-hoc skip |
| `ENERGY_PLACED` | 5 | Mask-gated (`last_energy_placed_by_effect` / batch) | Unconditional stage polling |
| `STATE_CHANGED` | 8 | Mask-gated (`recently_state_changed` / `turn_state_changes`) | Unconditional stage polling |
| `LIVE_SUCCESS` | 1 | Mask-gated (`live_success_triggered_this_turn`) | Multi-trigger `or_condition` bit |

*(Counts sum >95 because `or_condition` cards set 2 bits.)*

---

## 4. How to Add a New `自動` Trigger (BP09+)

1. **Add a `WatchEvent` variant** in `engine/src/core/card/watch.rs`, classify the ability in `classify_watch_event`, and include the variant in `WatchEvent::is_event_driven()`.
2. **Add a `GameEvent` variant** in `engine/src/core/game_state/abilities/event_bus.rs` carrying only the minimal typed payload (card ID, owner seat, zones, cause).
3. **Emit the event** at the exact state-mutation point (`game_state.emit_event(GameEvent::...)`), or set a player-local flag if the mutation happens inside `Player` without `&mut GameState` (harvested in `collect_pending_player_events`).
4. **Add the subscriber matcher** in `dispatch_game_event` (evaluate any intervening-if `effect.condition` and `ability_has_remaining_uses`, then call `trigger_auto_ability_by_index_refs`).
5. **Do NOT add new negative exclusion guards to `trigger.rs`.** Because `is_event_driven()` is `true`, the legacy polling scanner automatically ignores the ability in all three loops.
6. **Add a behavioral test** covering both the positive event path and a negative non-event path (proving the ability stays silent when the event did *not* happen).
