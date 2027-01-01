# 自動 (jidou) event-bus redesign

Status: plan, not implemented. Companion to `docs/JIDOU_EVENT_BUS.md` (which is referenced by
`engine/src/core/card/watch.rs`, `event_bus.rs`, `core/game_state/mod.rs`,
`core/card/effect.rs` and `tests/test_modules/jidou/event_bus_migration_test.rs` but does not exist).

## 1. Shape

Current: `mutate state → call dispatch_event_scan() → walk this seat's board → mask bit? → re-evaluate condition → claim (card<<16|ability)`.

Target: `mutate → emit(Event) → drain loop → subscriber index lookup → predicate → fire key → queue entry carrying the Event`.

```
state mutation  ──►  EventLog.push(Event{ id, kind, seat, cause, subjects })
                          │
                     drain loop  ◄── effects emit further events (appended to the tail)
                          │
                 subscribers[ev.kind]  (global, not per-seat)
                          │
                 fires(&tag, &ev, &state) -> copies (0 = no fire)
                          │
                 FireLog.claim(key, ev.id, copy)      // the ONLY dedupe
                          │
                 queue entry { ability, event: ev.clone(), copy }
                          │
                 resolve(entry) ──► may emit more events
```

## 2. Data model (Rust)

New module `engine/src/core/game_state/events.rs` (or `abilities/events.rs`), re-exported from `core/game_state/mod.rs`.

```rust
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct EventId(pub u32);            // monotonic per game, never reused

pub enum EventKind {
    CardMoved       { card: i16, from: Slot, to: Slot },
    AreaMoved       { card: i16, from: Slot, to: Slot },
    Oriented        { card: i16, from: RecordedState, to: RecordedState },
    Appeared        { card: i16, slot: Slot },
    EnergyPlaced    { card: i16, onto: EnergyTarget },   // energy zone | under member
    Yelled          { seat: u8, card: i16, re_yell: bool },
    BatonTouch      { seat: u8, arriving: i16, replaced: Option<i16> },
    LiveSuccess     { seat: u8, lives: Vec<i16>, excess: i16, no_excess: bool },
    PlacedInSuccess { seat: u8, card: i16 },
    DeckRefreshed   { seat: u8, cards: Vec<i16> },
    AbilityResolved { ability: u32, seat: u8, card: Option<i16> },
}

pub struct Event {
    pub id: EventId,
    pub kind: EventKind,
    pub seat: u8,                  // whose board it happened on
    pub cause_seat: u8,            // who caused it (own effect vs opponent effect)
    pub subjects: SmallVec<[Subject; 4]>,  // (card, Role) in resolution order
}

pub enum Role { Moved, Appeared, Revealed, Oriented, Replaced, Under, … }
```

`subjects` is what `trigger_instance_count` currently re-derives by filtering `moved_cards`.
Multiplicity is `subjects.iter().filter(role_matches).count()` evaluated in the predicate,
not a heuristic over string fields.

### State owned by the bus

| field | purpose |
|---|---|
| `event_log: VecDeque<Event>` | pending events, FIFO |
| `next_event_id: u32` | monotonic |
| `fire_log: SmallVec<[(u32, u32, u8); 16]>` | `(ability_key, event_id, copy)` claimed this drain |
| `subs: SubscriberIndex` | `kind → SmallVec<Subscriber>` |

### Subscriber

```rust
struct Subscriber { key: u32 /* card<<16 | ability_idx */, card_id: i16, ability_idx: u16 }
struct Tag {
    kind: EventKindTag,          // discriminant only
    from: Option<ZoneId>,
    to: Option<ZoneId>,
    self_only: bool,
    role: Option<Role>,
}
```

Index is built at card-database load from parser output (see §7) and kept in sync as cards enter
and leave zones (register on stage/live/watched-zone entry, remove on exit), so a dispatch is
`O(subscribers of this kind)` — no board walk.

## 3. Dedupe: one key, one place

```rust
fn claim(&mut self, key: u32, ev: EventId, copy: u8) -> bool
```

This single call replaces all of:

- `this_batch_triggered_ability_ids` + `claim_batch_key` + `skip_key` + `same_batch`
- `just_completed_ability_key` / `just_completed_moved`
- `opp_cause_key` / `opp_cause_fired_keys` and `already_hooked_foreign_area_move`
- `live_success_fired_keys` / `live_success_claim_side` (this becomes a per-turn rule ledger if the card text says 「ターン1回」 or 「ライブ成功時1回」 — that is a use-limit, not a fire key)
- `reprocess_counts > 5`, `drain_iters > 50`, `pca_calls_in_chain`, `max_auto_recursion`
  (a finite event log + unique fire keys cannot loop; the guard becomes an assertion)

The key is `(card_id, ability_idx, event.id, copy)`. Same ability + same event + same copy = one
firing. Different events never collide. A watcher that must fire twice for two subjects fires
twice because `copies = 2` from the predicate, before the claim.

## 4. Predicate

```rust
fn fires(tag: &Tag, ev: &Event, state: &GameState) -> u8   // 0 = don't fire, n = enqueue n
```

Order inside `fires`:

1. kind/role filter from the tag;
2. event field filter (`from`/`to` zone, `self_only`);
3. the ability's own `Condition`, evaluated with `ConditionContext::with_event(state, ev)` — this
   is where the moved-card batch lives now: the event's `subjects`, not the ambient
   `recently_moved_cards`;
4. multiplicity from `subjects` + tag.

This is the only condition evaluation for arming. Resolution keeps an explicit
`still_valid(entry, state)` only where a ruling demands re-checking (e.g. the target left the
board); it does not re-run the arming condition.

Removals: `needs_dispatch_prefilter`, `active_event_mask`, the `scan_cond_skip!` macro,
`trigger_instance_count`, `is_stale_discard_condition` remnants, `rb_needs_dispatch_prefilter`.

## 5. Drain loop and ordering

```
while let Some(ev) = next_event() {
    let mut armed = subs_for(ev.kind).filter_map(|s| {
        let copies = fires(s.tag, &ev, self);
        (0..copies).map(|i| (s.key, i)).collect::<Vec<_>>()
    });
    // Rule 9.5.3.1/2: attacker-first, then opponent; if >1 for one chooser, SelectAutoAbility.
    while let Some((key, copy)) = take_next(&mut armed) {
        let entry = queue.push(Entry { ability: key_ability(key), event: ev.clone(), copy });
        resolve(entry);          // emits further events → tail of the log → processed after
    }
    fire_log.clear_for(ev.id);
}
```

Depth-first nesting is a stack of open events, one frame each, replacing
`depth_first_cutoff` (§ queue.rs:166-196). `batch_rerun` disappears: a rerun was only ever
"there are events after the last one we processed".

## 6. State fields deleted / derived

| today | after |
|---|---|
| `pending_events: SmallVec<[GameEvent; 8]>` | `event_log: VecDeque<Event>` |
| `recently_moved_cards`, `recently_moved_typed`, `batch_movements`, `movement_event_counter` | `ev.subjects` |
| `turn_movements`, `cards_moved_this_turn` | derived ledger from `CardMoved`/`AreaMoved` (kept only where a temporal condition queries it) |
| `recently_appeared_cards`, `cards_appeared_this_turn`, `debut_count_this_turn` | derived from `Appeared` |
| `recently_state_changed`, `turn_state_changes`, `last_state_change_wait_to_active_count` | derived from `Oriented` |
| `baton_touch_*` × 7 | `BatonTouch` event |
| `yell_occurred`, `re_yell_occurred`, `initial_yell_revealed_cards`, `re_yell_revealed_cards`, `revealed_cards`/`revealed_card_meta` | `Yelled` events + reveal ledger |
| `live_success_*` × ~10 | `LiveSuccess` event |
| `this_batch_triggered_ability_ids`, `just_completed_*`, `live_success_fired_keys`, `live_success_claim_side` | `fire_log` |
| `pending_events` GPR wash | — |

Functions deleted: `active_event_mask`, `needs_dispatch_prefilter`, `scan_cond_skip!`,
`trigger_instance_count`, `trigger_auto_abilities_for_{player,movement,movement_current,player_with_event}`,
`fire_opponent_cause_watchers_for_move`, `trigger_each_time_for_member`, all of
`event_bus::dispatch_*` except the emit calls themselves.

## 7. Parser and wire contract

`cards/ability_extraction/parser_watch.py` currently stamps `watch_mask`/`watch_event`/
`watch_from`/`watch_to`/`watch_self_only`. Change it to emit an explicit subscription list:

```json
"subscriptions": [
  { "kind": "card_moved", "from": "discard", "to": "deck", "self_only": false },
  { "kind": "appeared", "role": "appeared" }
]
```

plus a `multiplicity` field (`"once"`, `"per_subject"`, `"per_match"`) computed where the parser
already knows the condition shape, so the runtime stops guessing.

Order of work: keep `watch_mask` for the first runtime steps (derive `Tag`s from it in Rust at
load), flip the parser only after the runtime is green — the golden regeneration (`abilities.json`
→ baked bytecode) is then an isolated diff.

## 8. C port

The C side is a hand transliteration of the Rust scan (3,200-line
`rb_trigger_auto_abilities_for_player_with_event`, 233 `RB_MOVE_DEBUG` fprintf sites, comments
citing Rust line numbers). Do not transliterate the new design the same way:

- `RbEvent` fixed-size struct (no malloc; embedded targets), `RbEventLog` ring buffer (32).
- `RbSubscriber` table generated from `abilities.json` alongside `abilities_gen.c`
  (`gen_jidou_subs.py` → `subscribers_gen.c/.h`): `{ card_id, ability_idx, kind, from, to, self_only, role }`.
- Generic dispatcher ~400–600 lines: one `fires`, one `claim` (`uint64_t` key), one drain loop.
- Trace built in as `RB_JIDOU_TRACE=1` printing `event → subscriber → decision`; delete the
  per-site `RB_MOVE_DEBUG` prints and Rust-line-number comments as part of the port.
- Parity harness (`tools/parity/run_parity.ps1`) diffs the event stream as well as final state,
  so a divergence names one event instead of a board diff.

## 9. Verification

- Rust gate: `cargo test --tests` (full, per AGENTS.md).
- Instrumented transition: assert the new event-derived trigger set equals the old scan's fired
  set across the 128 existing jidou tests and the replay fixtures before deleting the old path.
- C gate: `bash tools/run_all_parallel.sh 6`; parity sweep must stay at 0 new divergences per step.
- New invariants: one firing per `(ability, event, copy)`; event ids strictly increasing; every
  queue entry carries exactly one event; no watcher fires with an empty subject list.
- Perf: time-boxed `sim_bench --secs` A/B (wall-clock budget, per AGENTS.md); expected win from
  O(cards × abilities) per mutation to O(subscribers of kind).

## 10. Steps

| # | Step | Touches | Risk |
|---|---|---|---|
| 1 | `Event`, `EventKind`, `Role`, `EventLog`, `emit()` at every mutation site; shadow comparison only, dispatch unchanged | new `events.rs`, mutation sites in `core/game_state/`, `turn/`, `zones/` | low — additive |
| 2 | `FireLog` + `SubscriberIndex` from existing `watch_mask`; move `CardMoved`, `AreaMoved`, `Oriented` dispatch | `event_bus.rs`, `trigger.rs`, `queue.rs`, `mod.rs` | medium |
| 3 | Move `Appeared`, `EnergyPlaced`, `BatonTouch`, `Yelled`, `LiveSuccess`, `PlacedInSuccess`, `DeckRefreshed`, `AbilityResolved` | same + `turn/live.rs`, `turn/phase.c` twin | medium |
| 4 | Delete old fields and scanners; parser emits `subscriptions` + `multiplicity`; regenerate `abilities.json` + baked bytecode; golden diff | `parser_watch.py`, `cards/`, generated tables | medium |
| 5 | C port of 1–4 with generated subscriber table; parity sweep | `engine_c_wip/src/core/game_state_abilities.c`, new generated table | high |
| 6 | Write `docs/JIDOU_EVENT_BUS.md` (currently referenced 5×, missing) | docs | low |

Each step is a separate PR-sized change and gate: full suite before the next. Step 1 and 2 can
ship independently of parser changes.
