/* rb_flat_isa.h — Single authoritative Flat ISA (docs/FLAT_VM_ISA.md §8).
 *
 * The compiler `cards/compile_flat_isa.py` emits ONE opcode stream plus
 * fixed-layout const ROM descriptor tables (RbFlatCond1, RbFlatHeart,
 * RbFlatMove). Every lowered ability is 100% native: zero AbilityEffect /
 * Condition struct reconstruction, zero strcmp on the control path, zero
 * rb_execute_effect_ex / rb_eval_condition_for_host calls from the VM.
 * Abilities not yet lowered hold the 0xFFFF sentinel and run on the AST path.
 */
#ifndef RB_FLAT_ISA_H
#define RB_FLAT_ISA_H

#include <stdint.h>

/* Control / condition opcodes (must match cards/compile_flat_isa.py) */
#define RB_ISA_RET            0x00
#define RB_ISA_JMP            0x01  /* rel:i16 */
#define RB_ISA_JMP_IF_FALSE   0x02  /* rel:i16 */
#define RB_ISA_JMP_IF_TRUE    0x03  /* rel:i16 */
#define RB_ISA_COND_LEAF      0x04  /* variant:u8, desc_id:u16 */
#define RB_ISA_COND_AND       0x05
#define RB_ISA_COND_OR        0x06
#define RB_ISA_COND_NOT       0x07
#define RB_ISA_PUSH_I16       0x08  /* v:i16 */
/* Native action opcodes */
#define RB_ISA_DRAW           0x10  /* who:u8, count:u8 */
#define RB_ISA_ADD_MOD        0x11  /* target:u8, stat:u8, amount:i16, dur:u8 */
#define RB_ISA_ADD_HEART      0x14  /* target:u8, count:i16, dur:u8, heart_id:u16 */
#define RB_ISA_MOVE           0x15  /* move_id:u16 */
#define RB_ISA_ENERGY_ACTIVE  0x16  /* who:u8, count:u8 */

/* Actor / target / stat / duration ordinals */
#define RB_ISA_SELF           0
#define RB_ISA_OPPONENT       1
#define RB_ISA_T_SELF         0
#define RB_ISA_T_OPPONENT     1
#define RB_ISA_T_BOTH         2
#define RB_ISA_T_LIVE_TOTAL   3
#define RB_ISA_T_EITHER       3  /* condition target only (shares ordinal 3) */
#define RB_ISA_T_ALL          4  /* gain_resource: all stage members */
#define RB_ISA_T_POS_LEFT     5  /* gain_resource: stage[0] left_side */
#define RB_ISA_T_POS_CENTER   6  /* gain_resource: stage[1] center */
#define RB_ISA_T_POS_RIGHT    7  /* gain_resource: stage[2] right_side */
#define RB_ISA_S_BLADE        0
#define RB_ISA_S_SCORE        1
#define RB_ISA_D_PERMANENT    0
#define RB_ISA_D_LIVE_END     1

/* Zone ordinals */
#define RB_ISA_Z_NONE         0
#define RB_ISA_Z_DECK         1
#define RB_ISA_Z_HAND         2
#define RB_ISA_Z_DISCARD      3
#define RB_ISA_Z_STAGE        4
#define RB_ISA_Z_ENERGY_ZONE  5
#define RB_ISA_Z_ENERGY_DECK  6
#define RB_ISA_Z_LIVE_ZONE    7
#define RB_ISA_Z_SUCCESS_LIVE 8
#define RB_ISA_Z_REVEALED     9
#define RB_ISA_Z_DECK_TOP     10
#define RB_ISA_Z_DECK_BOTTOM  11

/* Card type ordinals */
#define RB_ISA_CT_ANY         0
#define RB_ISA_CT_MEMBER      1
#define RB_ISA_CT_LIVE        2
#define RB_ISA_CT_ENERGY      3

/* Comparison operator ordinals */
#define RB_ISA_OP_NONE        0
#define RB_ISA_OP_GE          1
#define RB_ISA_OP_GT          2
#define RB_ISA_OP_LE          3
#define RB_ISA_OP_LT          4
#define RB_ISA_OP_EQ          5

/* Card orientation / state ordinals */
#define RB_ISA_ST_NONE        0
#define RB_ISA_ST_ACTIVE      1
#define RB_ISA_ST_WAIT        2

/* RbFlatCond1.flags bits */
#define RB_ISA_C1_HAS_COUNT   0x01
#define RB_ISA_C1_NEGATION    0x02
#define RB_ISA_C1_HAS_COST    0x04
#define RB_ISA_C1_EXCL_SELF   0x08
#define RB_ISA_C1_ALL_MEMBERS 0x10

/* RbFlatMove.flags bits */
#define RB_ISA_MV_HAS_COST    0x01
#define RB_ISA_MV_CAN_SKIP    0x02

#define RB_ISA_FALLBACK       0xFFFF
/* RB_RESUME_FLAT_ISA is now the typed RbResumeRoute enumerator in rabuka.h. */

/* Fixed-layout const ROM descriptor structs (deduplicated at compile time). */
typedef struct {
    uint8_t  zone;
    uint8_t  target;
    uint8_t  card_type;
    uint8_t  op;
    uint8_t  cost_op;
    uint8_t  state;
    uint8_t  flags;
    uint8_t  _pad;
    int16_t  count;
    int16_t  cost_limit;
    uint16_t group_id;   /* 0 = none, else 1-based index into RB_FLAT_ISA_GROUPS */
} RbFlatCond1;

typedef struct {
    uint8_t n_colors;
    uint8_t colors[8];   /* RB_HEART_* enum values */
} RbFlatHeart;

typedef struct {
    uint8_t  src_zone;
    uint8_t  dst_zone;
    uint8_t  target;
    uint8_t  card_type;
    uint8_t  count;
    uint8_t  state_change;
    uint8_t  cost_op;
    uint8_t  flags;
    int16_t  cost_limit;
    uint16_t group_id;   /* 0 = none, else 1-based index into RB_FLAT_ISA_GROUPS */
} RbFlatMove;

struct GameState;

/* Run lowered ability `global_aidx` on the flat ISA. Returns 1 if lowered and
 * executed (or yielded on a pending choice), 0 if 0xFFFF sentinel (AST path). */
int rb_flat_isa_run(struct GameState *g, int actor, uint32_t global_aidx, int host_cid);

/* Resume a Flat ISA ability suspended at RB_ISA_MOVE SelectCard prompt. */
int rb_flat_isa_resume_select(struct GameState *g, int entry_actor, int host_cid,
                              const int *phys_indices, int n_phys);

/* Count of lowered abilities (monotonic needle). */
int rb_flat_isa_lowered_count(void);

#endif /* RB_FLAT_ISA_H */
