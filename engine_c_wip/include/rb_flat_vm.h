/* rb_flat_vm.h — Flat Suspendable VM ISA (docs/FLAT_VM_ISA.md)
 *
 * Shared numeric opcode ISA, frozen in Rust first (engine/src/ability/flat_vm.rs)
 * and ported 1-to-1 here for the C engine. This is the architecture that replaces
 * the string-keyed AST interpreter (condition.c / choice.c / vm.c dispatch) with
 * a pointer-free opcode stream executed from ROM by a ~54-byte stack frame.
 *
 * Every opcode is 1 byte followed by fixed operands (no variable-length prefix,
 * position-independent / XIP). Ordinals index closed tables generated from
 * cards/abilities.json + the Rust enums, never strings.
 */
#ifndef RB_FLAT_VM_H
#define RB_FLAT_VM_H

#include <stdint.h>

/* ── ISA §4: 28 opcodes (identical values to engine/src/ability/flat_vm.rs) ── */
/* Control (7) */
#define RB_OP_RET           0x00  /* —                              end ability */
#define RB_OP_JMP           0x01  /* target:u16                     pc = target */
#define RB_OP_JMP_IF_FALSE  0x02  /* target:u16                     pop i16; if 0 jump */
#define RB_OP_JMP_IF_TRUE   0x03  /* target:u16                     pop i16; if !=0 jump */
#define RB_OP_PUSH_I16      0x04  /* v:i16                          push constant */
#define RB_OP_CMP           0x05  /* cmp:u8                         pop b,a; push a<cmp>b */
#define RB_OP_BOOL          0x06  /* op:u8                          pop b,a; push a&&b/||b/!a */
/* Query (2) */
#define RB_OP_QUERY         0x07  /* zone:u8, filter:u8, agg:u8     push int16 */
#define RB_OP_QUERY_STATE   0x08  /* key:u8, arg:u8                 push int16 */
/* Suspendable choice (4) */
#define RB_OP_SELECT_CARDS  0x09  /* zone,filter,min,max,flags      VM_YIELD */
#define RB_OP_SELECT_HEART  0x0A  /* count,flags                    VM_YIELD */
#define RB_OP_SELECT_POS    0x0B  /* zone,filter,min,max,flags      VM_YIELD */
#define RB_OP_SELECT_OPT    0x0C  /* kind,n_opts                    VM_YIELD */
/* Mutations (11) */
#define RB_OP_MOVE          0x0D  /* src,dst,count,flags */
#define RB_OP_ADD_MOD       0x0E  /* target,stat,amount:i16,duration */
#define RB_OP_SET_STATE     0x0F  /* target,state */
#define RB_OP_DRAW          0x10  /* who,n */
#define RB_OP_YELL          0x11  /* who,n */
#define RB_OP_REVEAL        0x12  /* src,n */
#define RB_OP_GRANT_AB      0x13  /* target,ab_slot:u16 */
#define RB_OP_REG_RULE      0x14  /* rule,arg:u16 */
#define RB_OP_SET_HEART     0x15  /* target,color */
#define RB_OP_ACTIVATE      0x16  /* target,idx */
#define RB_OP_LOG           0x17  /* key */
/* Stack / misc (4) */
#define RB_OP_DUP           0x18
#define RB_OP_POP           0x19
#define RB_OP_SWAP          0x1A
#define RB_OP_NOP           0x1B
/* Phase 3C extension: numeric-ordinal effect payload (filter-bearing leaf).
 * 2-byte payload_id indexes RB_FLAT_PAYLOAD_OFFSETS in const ROM. */
#define RB_OP_EXEC_LEAF     0x1C
/* cond_id:u16 -> numeric condition payload, pushes 0/1 on the stack. */
#define RB_OP_QUERY_COND    0x1D

#define RB_OP_COUNT         0x1E

/* Comparison predicates for RB_OP_CMP */
#define RB_CMP_LT           0
#define RB_CMP_LE           1
#define RB_CMP_EQ           2
#define RB_CMP_GE           3
#define RB_CMP_GT           4
#define RB_CMP_NE           5

/* Boolean ops for RB_OP_BOOL */
#define RB_BOOL_AND         0
#define RB_BOOL_OR          1
#define RB_BOOL_NOT         2

/* 2-byte sentinel at a slot's start: not yet lowered, fall back to AST path. */
#define RB_FLAT_FALLBACK    0xFFFF

/* Ordinal tables (must match cards/lower_flat_opcodes.py) */
/* targets */
#define RB_FLAT_T_SELF       0
#define RB_FLAT_T_OPPONENT   1
#define RB_FLAT_T_BOTH       2
#define RB_FLAT_T_LIVE_TOTAL 3
/* stats */
#define RB_FLAT_S_BLADE      0
#define RB_FLAT_S_SCORE      1
/* durations */
#define RB_FLAT_D_PERMANENT  0
#define RB_FLAT_D_LIVE_END   1

/* ── ISA §2: per-executing-ability frame (~54 bytes) ── */
#define RB_FLAT_STACK_MAX   16
#define RB_FLAT_SEL_MAX     16

typedef struct {
    uint16_t pc;                      /* byte offset into const ROM flat_opcodes.bin */
    int16_t  stack[RB_FLAT_STACK_MAX];
    uint8_t  sp;                      /* 0 = empty, 16 = full */
    uint8_t  actor;                   /* acting seat (0/1) */
    uint16_t host_cid;                /* activating card id (ROM card_id during transition) */
    uint8_t  n_selected;
    uint8_t  selected[RB_FLAT_SEL_MAX];
} RbFlatVmFrame;

/* Step result */
typedef enum {
    RB_FLAT_CONTINUE = 0,
    RB_FLAT_YIELD,
    RB_FLAT_DONE,
    RB_FLAT_STEP_FALLBACK
} RbFlatVmStep;

struct GameState;

/* Run lowered ability `idx` on the flat VM. Returns 1 if the ability was
 * lowered and executed (or yielded a choice), 0 if the slot is the 0xFFFF
 * fallback sentinel and the caller must use the AST interpreter. */
int rb_flat_vm_run(struct GameState *g, int actor, uint32_t idx, int host_cid);

/* Number of abilities lowered to native opcode streams (monotonic needle). */
int rb_flat_vm_lowered_count(void);

/* Offset of ability `idx`'s opcode stream in flat_opcodes.bin (header excluded). */
uint32_t rb_flat_vm_offset(uint32_t idx);

#endif /* RB_FLAT_VM_H */
