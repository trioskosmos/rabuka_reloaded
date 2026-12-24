# Flat Suspendable VM ISA — `flat_vm` v0 (Phase 3A, 2026-12-24)

> **Status:** Frozen v0 ISA specification (Phase 3A). **Phase 3B landed** —
> `cards/compile_flat_vm.py` emits `flat_bytecode.bin` (numeric ordinal bytecode,
> 244 u8 key ordinals + 368-string / 7.7 KB closed control vocabulary, split from
> 4,518 / 819 KB display strings), and `engine/src/ability/flat_vm.rs` +
> `vm::get_ability_flat` prove 1,143/1,143 lossless decode + 6,529/6,529 Rust
> tests green with `--features flat_vm`. **Phase 3C started (C executor)** —
> `cards/lower_flat_opcodes.py` lowers 17 scalar-leaf abilities to native ISA
> opcodes (`0xFFFF` sentinel for the other 1,126), and
> `engine_c_wip/src/ability/flat_vm.c` executes them from const ROM via a
> ~54-byte stack frame, hooked into `pca_resolve_entry` with AST fallback.
> Full C sweep stays at baseline (228 PASSED, 5 pre-existing reds).
> **Golden rule:** design, compile, and prove this ISA **in Rust first** against all
> 6,529 Rust tests (`cargo test --tests`). Never invent a C-only ISA. Port the
> ~500-line executor to C only once `flat_vm.rs` passes 100% of the suite.
>
> **Why this exists:** both Rust and C already compile all 1,143 abilities into
> `bytecode.bin` (112 KB) and decode on demand — but the bytecode is a serialized
> tagged key-value **AST** (`TAG_OBJECT`, string keys from `abilities_strings.bin`
> 858 KB) interpreted by `strcmp`/`strstr` over heap `AbilityEffect`/`Condition`
> trees. That architecture is why C `.text` is 586 KB (586 KB `choice.c`+
> `condition.c`+`util.c`+`move.c`+`rules.c` alone) and why the AST interpreter
> carries ~12.8 KB/match of mid-match clone churn. This ISA replaces the AST
> with a pointer-free numeric opcode stream executed by a suspendable VM loop:
> target **~30–45 KB `.text` + ~4–8 KB match RAM**, unlocking Genesis (64 KB),
> stock 512 KB Amiga 500, and 32X (256 KB).

---

## 1. Grounding: measured ability surface (`cards/abilities.json`)

1,143 unique abilities (2,460 total across 3,006 cards). Distribution of the
content surface this ISA must express:

- **Effect actions (~40 distinct, top 20 cover ~90%):** `move_cards` 647,
  `sequential` 341, `gain_resource` 340, `change_state` 190, `draw_card` 160,
  `modify_score` 149, `look_at` 101, `select_cards` 96, `look_and_select` 93,
  `pay_energy` 92, `select` 52, `modify_required_hearts` 45, `sequential_cost` 40,
  `choice` 30, `position_change` 29, `conditional_on_result` 28, `modify_cost` 28,
  `gain_ability` 25, `reveal` 24, `restriction` 21.
- **Condition types (~30 distinct):** `card_count_condition` 212,
  `location_condition` 132, `comparison_condition` 129, `group_condition` 81,
  `movement_condition` 56, `compound` 50, `revealed_cards` 34, `appearance` 32,
  `baton_touch` 31, `temporal_condition` 28, `zone_change` 23, `area_move` 23,
  `dynamic_count` 18, `state_change` 8, …
- **Operators:** `>=` 294, `and` 50, `=` 42, `>` 34, `<` 17, `<=` 14, `or` 13,
  `in` 1, `==` 1.
- **Most common fields:** `text`, `action`, `count`, `card_type`, `target`,
  `source`, `group_names`, `location`, `condition`, `operator`, `optional`,
  `duration`, `heart_colors`, `resource`, `self_target`, `state_change`.

Two consequences shape the ISA:
1. **~90% of conditions collapse to one primitive**:
   `QUERY(zone_enum, filter_id, agg_enum) <CMP> <RHS>` — a zone/ledger query
   producing an `int16`, compared by `OP_CMP` + `OP_JMP_IF_FALSE`.
2. **~20+ effect actions collapse to a handful of parameterized mutations**
   (`MOVE`, `ADD_MOD`, `SET_STATE`, `DRAW`, `YELL`, `GRANT_AB`) whose filter/
   zone/heart arguments are small closed-enum ordinals, not strings.

---

## 2. VM state (per executing ability, ~40 bytes)

The entire suspendable state of one ability resolution fits in a ~40-byte frame;
`OP_SELECT*` suspends by returning `VM_YIELD` and resumes by re-entering
`vm_step()` after the caller fills `selected[]`.

| Field | Type | Size | Meaning |
|---|---|---:|---|
| `pc` | `uint16_t` | 2 | byte offset into const ROM `flat_bytecode.bin` |
| `stack[16]` | `int16_t[16]` | 32 | operand stack (values are counts/costs/ids/ordinals) |
| `sp` | `uint8_t` | 1 | stack pointer (0 = empty, 16 = full) |
| `actor` | `uint8_t` | 1 | acting seat (0/1) |
| `host_cid` | `uint8_t` | 1 | match-local card instance id of the activating member |
| `n_selected` | `uint8_t` | 1 | number of indices filled on resume |
| `selected[16]` | `uint8_t[16]` | 16 | chosen indices, filled when resuming from `OP_SELECT*` |

**Total ≈ 54 bytes** (the handoff's "~40 bytes" is the core without the resume
buffer; the buffer is only live across a `OP_SELECT*` suspension and can be
overlaid onto the operand stack in an optimized build).

### Match-local card IDs (`uint8_t`, 0..191)

Every card instance in a match is assigned an index `0..143` (2 × (60 main +
12 energy)), with `144..191` reserved for transient copy-pool instances. A
tiny `uint16_t match_template[192]` maps each instance to its ROM `cards.bin`
template id. Every 4096-wide `[RB_MAX_CARD_IDS]` table in the current engine
becomes a 192-entry table — the single largest RAM lever (see
`ENGINE_STRATEGY.md` §8.5 and `ULTRA_LOW_RAM_LADDER.md` §3.4).

---

## 3. Bytecode encoding

- **Instruction stream:** 1-byte opcode, followed by 0–4 operand bytes fixed by
  the opcode (no variable-length prefix, no relocation, position-independent so
  it can execute in place from ROM/XIP).
- **Ordinals, not strings:** zone, filter, aggregate, stat, state, heart color,
  and duration are `uint8_t` ordinals into closed tables generated from
  `cards/abilities.json` + the Rust enums (`ZoneId`, `ConditionType`,
  `ActionType`, `EffectCardType`, `EffectState`, `TargetPlayer`).
- **Sentinel `0xFFFF`:** an ability whose index in `flat_bytecode.bin` holds the
  2-byte `0xFFFF` sentinel is "not yet lowered" and falls back to the existing
  AST interpreter. This lets Phase 3B/3C lower abilities incrementally while
  all 6,529 Rust tests stay green at every step.

---

## 4. Opcode set (v0: 28 opcodes)

### Control (7)
| Opcode | Operands | Semantics |
|---|---|---|
| `OP_RET` | — | pop frame / end ability |
| `OP_JMP` | `target:u16` | `pc = target` |
| `OP_JMP_IF_FALSE` | `target:u16` | pop `int16`; if 0, `pc = target` |
| `OP_JMP_IF_TRUE` | `target:u16` | pop `int16`; if != 0, `pc = target` |
| `OP_PUSH_I16` | `v:i16` | push constant |
| `OP_CMP` | `cmp:u8` | pop `b`, `a`; push `a <cmp> b` (0/1); `cmp` ∈ {`<`,`<=`,`=`,`>=`,`>`,`!=`} |
| `OP_BOOL` | `op:u8` | pop `b`, `a`; push `a && b` / `a \|\| b` / `!a` |

### Query (2) — replaces ~90% of `condition.c` + `dynamic_count.c`
| Opcode | Operands | Semantics |
|---|---|---|
| `OP_QUERY` | `zone:u8, filter:u8, agg:u8` | push `int16` count/sum/max/min/distinct of cards matching `filter` in `zone` |
| `OP_QUERY_STATE` | `key:u8, arg:u8` | push `int16` non-zone fact (score, hearts, live count, turn state changed, charged flags, …) |

### Suspendable choice (4) — replaces ~96 KB of `choice.c`/`look.c`/`compound.c` continuations
| Opcode | Operands | Semantics |
|---|---|---|
| `OP_SELECT_CARDS` | `zone:u8, filter:u8, min:u8, max:u8, flags:u8` | **suspend (`VM_YIELD`)**; caller answers with indices in `selected[]`, re-enter at `pc` |
| `OP_SELECT_HEART` | `count:u8, flags:u8` | **suspend**; answer = heart-color ordinal(s) |
| `OP_SELECT_POS` | `zone:u8, filter:u8, min:u8, max:u8, flags:u8` | **suspend**; answer = stage/area slot indices |
| `OP_SELECT_OPT` | `kind:u8, n_opts:u8` | **suspend**; answer = option index (Yes/No, self/opponent, auto-ability order, number) |

**Suspend/resume protocol:** on `OP_SELECT*`, the VM writes the prompt descriptor
into the frame, saves `pc` at the instruction *after* the `OP_SELECT*`, and
returns `VM_YIELD`. The host resolves the choice (human or AI — identical to
today's `rb_match_options`/`rb_match_choose`), fills `frame.selected[]` +
`frame.n_selected`, and calls `vm_step()` again; execution continues at `pc`
with `selected[]` available as operands. No C stack is held across the pause —
this is the whole point: one 2-byte `pc` replaces 96 KB of hand-rolled
continuation plumbing.

### Mutations (11)
| Opcode | Operands | Semantics |
|---|---|---|
| `OP_MOVE` | `src:u8, dst:u8, count:u8, flags:u8` | move `count` cards `src → dst` (filters from `stack` or inline ordinal) |
| `OP_ADD_MOD` | `target:u8, stat:u8, amount:i16, duration:u8` | apply modifier to card/player stat |
| `OP_SET_STATE` | `target:u8, state:u8` | change member orientation/state |
| `OP_DRAW` | `who:u8, n:u8` | draw `n` from deck to hand |
| `OP_YELL` | `who:u8, n:u8` | reveal `n` for performance |
| `OP_REVEAL` | `src:u8, n:u8` | reveal top `n` of `src` |
| `OP_GRANT_AB` | `target:u8, ab_slot:u16` | grant a runtime ability to a card |
| `OP_REG_RULE` | `rule:u8, arg:u16` | register restriction / replacement / prohibition / trigger watch |
| `OP_SET_HEART` | `target:u8, color:u8` | set / transform heart/blade color |
| `OP_ACTIVATE` | `target:u8, idx:u8` | activate a card's ability / play baton touch |
| `OP_LOG` | `key:u8` | emit a display/rule-log event (gated by feature flags) |

### Stack / misc (4)
| Opcode | Operands | Semantics |
|---|---|---|
| `OP_DUP` | — | duplicate top |
| `OP_POP` | — | discard top |
| `OP_SWAP` | — | swap top two |
| `OP_NOP` | — | pad / no-op |

**28 opcodes** total (room within the 0..255 opcode byte for future families
without changing the ISA version).

---

## 5. Rust-first proof strategy (Phase 3B → 3C)

1. **Phase 3B — incremental compiler** in `cards/compile_abilities.py` (or a new
   `cards/compile_flat_vm.py`): a second lowering pass over `cards/abilities.json`
   emitting `flat_bytecode.bin` (one slot per ability, `0xFFFF` sentinel for
   unsupported abilities). Start with the easiest slice (~200–300 abilities):
   `gain_resource`, `draw_card`, `move_cards` with 0–1 simple `location`/`group`
   condition.
2. **Phase 3C — `engine/src/ability/flat_vm.rs`**: the ~500-line executor. Gate
   execution by a Cargo feature (e.g. `flat_vm`) so `cargo test --tests` can run
   **both** the AST interpreter (control) and the flat VM (treatment) against the
   same 6,529 tests. Assert: any ability with a lowered opcode stream produces
   identical observable game state to the AST path.
3. **Monotonic needle:** `lowered_abilities / 1143` with `0 / 6529` test failures.
   Expand lowering one family at a time (conditions → moves → `OP_SELECT`
   suspend/resume → modifiers → triggers → edge cases) until 1,143 / 1,143 run
   on `flat_vm.rs` with all 6,529 green.
4. **Phase 3D — port to C**: translate `flat_vm.rs` 1-to-1 into
   `engine_c_wip/src/ability/flat_vm.c` with match-local `uint8_t` IDs, verify
   against Rust via Trace-v2 (`run_rust_trace_parity.py`), then build 32X /
   stock 512 KB Amiga 500 / Genesis 64 KB.

---

## 6. Open design questions (resolve before writing `flat_vm.rs`)

- **Filter expressiveness:** `filter:u8` ordinals must cover the long tail of
  `group_names`, `card_type`, `heart_colors`, `position`, and `per_unit` filters.
  Decide whether filters are a fixed ordinal table or a small secondary
  predicate bytecode before lowering past the easiest slice.
- **Choice prompt fidelity:** Rust tests assert on choice descriptions/targets;
  `OP_SELECT*` must reconstruct identical `Choice` descriptors or tests will
  diverge on prompt text even when gameplay matches.
- **Trigger/event dispatch:** the ISA covers ability *bodies*; the surrounding
  event bus (auto-ability scan, check timing, standby ordering) stays in the
  host until a later phase. Confirm that boundary is sufficient to reach
  `1,143 / 1,143` bodies without moving the event bus.

---

## 7. Implementation status (Phase 3C, 2026-12-24)

### C executor landed (Rust stays the oracle, no Rust interpreter rewrite)
The C engine is the target that must fit Genesis 64 KB; Rust's RAM is not a
constraint (bots / hypothetical deep learning). So the ISA was frozen and
losslessly proven in Rust (§5), and the **executor is built once, in C**,
verified against the Rust oracle via the existing Trace-v2 / C sweep rather than
rewriting the working Rust interpreter too.

| Artifact | Role |
|---|---|
| `engine_c_wip/include/rb_flat_vm.h` | 28 `RB_OP_*` constants, `RbFlatVmFrame` (~54 B), `RbFlatVmStep`, ordinal tables, `0xFFFF` sentinel — 1-to-1 with `flat_vm.rs`. |
| `cards/lower_flat_opcodes.py` | Lowers `abilities.json` effect bodies to a linear ISA opcode stream (`cards/build/flat_opcodes.bin`, 2,356 B) + generated `engine_c_wip/src/core/generated/flat_opcodes_gen.{h,c}`. Currently 17 / 1,143 lowered (`draw_card` 5, `gain_resource` 11, `modify_score` 1); all others hold `0xFFFF`. |
| `engine_c_wip/src/ability/flat_vm.c` | ~230-line pointer-free opcode interpreter. Control/query/stack opcodes implemented; mutation opcodes materialise a stack-local `AbilityEffect` with ROM string literals and delegate to `rb_execute_effect_ex` (one game-rule implementation → parity by construction; no heap AST decode on the VM path). |
| `engine_c_wip/src/core/game_state_abilities.c::pca_resolve_entry` | Calls `rb_flat_vm_run(g, actor, aidx, cid)` for printed abilities; `0xFFFF` falls through to `rb_execute_effect_ex`. Gates / cost / use-limits stay on the host (§6). |
| `engine_c_wip/Makefile` | Added `flat_vm.o` + `flat_opcodes_gen.o` to `SRC` and `OBJ_LIB`. |

### Monotonic needle
`lowered_abilities / 1143` with the full C sweep unchanged at baseline:
`228 PASSED, 5 pre-existing reds` (`parity_integration`, `parity_integration_extra`,
`parity_jidou_watch`, `parity_small_clusters`, `parity_wave1b`).

### Real wall for Genesis (measured, `platforms/amiga/output/rabuka.elf`)
`.text` 645,808 B, `.bss` 110,884 B. Largest bss symbols: `g` (GameState) 43,172 B,
`s_str_cache` 9,216 B, `s_opp_cause_fired` 8,192 B, `g_card_alias_plus_one` 8,192 B,
`g_ident_n` 4,096 B, `rb_rules_states` 3,188 B. Largest `.text` objects:
`condition.c` 120 KB, `choice.c` 87 KB, `effects/move.c` 55 KB, `effects/misc.c` 47 KB,
`game_state_abilities.c` 46 KB, `effects/state.c` 46 KB, `util.c` 46 KB, `vm.c` 43 KB.
Two independent levers to 64 KB: (1) lower more ability families to opcodes so
`condition.c` / `choice.c` / `vm.c` dispatch can be deleted; (2) match-local
`uint8_t` card IDs (`0..191` + `match_template[192]`) to collapse the `[4096]`
global tables and shrink `GameState` (§2, `ENGINE_STRATEGY.md` §8.5).
