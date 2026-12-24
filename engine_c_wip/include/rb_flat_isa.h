/* rb_flat_isa.h — Single authoritative Flat ISA (docs/FLAT_VM_ISA.md §8).
 *
 * The compiler `cards/compile_flat_isa.py` emits ONE opcode stream from the
 * normalized ability TLV. Every lowered ability is 100% native: the executor
 * calls GameState primitives directly (no AbilityEffect / Condition struct
 * reconstruction, no rb_execute_effect_ex, no rb_eval_condition_for_host).
 * Abilities not yet lowered hold the 0xFFFF sentinel and run on the AST path.
 *
 * Jumps are RELATIVE i16 offsets resolved by a 2-pass assembler at compile time.
 * The index passed to rb_flat_isa_run is the GLOBAL ability index (obtained from
 * rb_card_get_ability_idx), never a card-local slot.
 */
#ifndef RB_FLAT_ISA_H
#define RB_FLAT_ISA_H

#include <stdint.h>

/* Control / condition opcodes (must match cards/compile_flat_isa.py) */
#define RB_ISA_RET            0x00
#define RB_ISA_JMP            0x01  /* rel:i16 */
#define RB_ISA_JMP_IF_FALSE   0x02  /* rel:i16 */
#define RB_ISA_JMP_IF_TRUE    0x03  /* rel:i16 */
#define RB_ISA_COND_LEAF      0x04  /* variant:u8, arg_id:u16 */
#define RB_ISA_COND_AND       0x05
#define RB_ISA_COND_OR        0x06
#define RB_ISA_COND_NOT       0x07
#define RB_ISA_PUSH_I16       0x08  /* v:i16 */
/* Native action opcodes */
#define RB_ISA_DRAW           0x10  /* who:u8, count:u8, filter_id:u16 */
#define RB_ISA_ADD_MOD        0x11  /* target:u8, stat:u8, amount:i16, dur:u8 */
#define RB_ISA_EXEC_FILTER    0x12  /* action:u8, filter_id:u16 */
#define RB_ISA_COUNT          0x13
#define RB_ISA_ADD_HEART      0x14  /* count:i16, dur:u8, filter_id:u16 */

/* actor ordinals */
#define RB_ISA_SELF           0
#define RB_ISA_OPPONENT       1
/* targets / stats / durations */
#define RB_ISA_T_SELF         0
#define RB_ISA_T_OPPONENT     1
#define RB_ISA_T_BOTH         2
#define RB_ISA_T_LIVE_TOTAL   3
#define RB_ISA_T_EITHER       3  /* condition target only (shares ordinal 3) */
#define RB_ISA_S_BLADE        0
#define RB_ISA_S_SCORE        1
#define RB_ISA_D_PERMANENT    0
#define RB_ISA_D_LIVE_END     1

#define RB_ISA_FALLBACK       0xFFFF

struct GameState;

/* Run lowered ability `global_aidx` on the flat ISA. Returns 1 if lowered and
 * executed, 0 if the slot holds 0xFFFF and the caller must use the AST path. */
int rb_flat_isa_run(struct GameState *g, int actor, uint32_t global_aidx, int host_cid);

/* Count of lowered abilities (monotonic needle). */
int rb_flat_isa_lowered_count(void);

#endif /* RB_FLAT_ISA_H */
