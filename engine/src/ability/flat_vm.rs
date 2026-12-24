//! Flat Suspendable VM — Phase 3C executor (docs/FLAT_VM_ISA.md).
//!
//! This module is the Rust-first proof ground for the shared Rust + C bytecode
//! ISA. Phase 3B (`cards/compile_flat_vm.py`) lowers all 1,143 abilities into
//! `flat_bytecode.bin` with a closed ~8 KB control vocabulary; Phase 3C proves
//! the low-level decode is lossless (`get_ability_flat` == `vm::get_ability`
//! for all 1,143) and then introduces the opcode executor below.
//!
//! Golden rule: design, prove, and freeze this ISA in Rust against all 6,529
//! tests first. Only once `flat_vm.rs` is green does the ~500-line loop get
//! ported 1-to-1 to C with match-local `uint8_t` card IDs (Phase 3D).

#[path = "flat_bytecode_gen.rs"]
pub mod flat_bytecode_gen;

// ── ISA §2: per-executing-ability frame ────────────────────────────────────

/// Entire suspendable state of one ability resolution (~54 bytes).
/// `OP_SELECT*` suspends by returning `VM_YIELD`; the host fills `selected[]`
/// and re-enters `vm_step()` at `pc` with no C stack held across the pause.
#[derive(Clone, Debug)]
pub struct FlatVmFrame {
    /// Byte offset into const ROM `flat_bytecode.bin`.
    pub pc: u16,
    /// Operand stack (counts / costs / ids / ordinals).
    pub stack: [i16; 16],
    pub sp: u8,
    /// Acting seat (0/1).
    pub actor: u8,
    /// Match-local card instance id of the activating member.
    pub host_cid: u8,
    /// Number of indices filled on resume from `OP_SELECT*`.
    pub n_selected: u8,
    /// Chosen indices, filled when resuming from `OP_SELECT*`.
    pub selected: [u8; 16],
}

impl Default for FlatVmFrame {
    fn default() -> Self {
        Self {
            pc: 0,
            stack: [0; 16],
            sp: 0,
            actor: 0,
            host_cid: 0,
            n_selected: 0,
            selected: [0; 16],
        }
    }
}

/// Step result: normal completion, yield for a choice, or fallback to the AST
/// interpreter (`0xFFFF` sentinel for an ability not yet lowered to opcodes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VmStep {
    Continue,
    Yield,
    Done,
    Fallback,
}

// ── ISA §4: 28 opcodes ─────────────────────────────────────────────────────

// Control (7)
pub const OP_RET: u8 = 0x00;
pub const OP_JMP: u8 = 0x01;
pub const OP_JMP_IF_FALSE: u8 = 0x02;
pub const OP_JMP_IF_TRUE: u8 = 0x03;
pub const OP_PUSH_I16: u8 = 0x04;
pub const OP_CMP: u8 = 0x05;
pub const OP_BOOL: u8 = 0x06;

// Query (2) — replaces ~90% of condition.c + dynamic_count.c
pub const OP_QUERY: u8 = 0x07;
pub const OP_QUERY_STATE: u8 = 0x08;

// Suspendable choice (4) — replaces ~96 KB of choice/look/compound continuations
pub const OP_SELECT_CARDS: u8 = 0x09;
pub const OP_SELECT_HEART: u8 = 0x0A;
pub const OP_SELECT_POS: u8 = 0x0B;
pub const OP_SELECT_OPT: u8 = 0x0C;

// Mutations (11)
pub const OP_MOVE: u8 = 0x0D;
pub const OP_ADD_MOD: u8 = 0x0E;
pub const OP_SET_STATE: u8 = 0x0F;
pub const OP_DRAW: u8 = 0x10;
pub const OP_YELL: u8 = 0x11;
pub const OP_REVEAL: u8 = 0x12;
pub const OP_GRANT_AB: u8 = 0x13;
pub const OP_REG_RULE: u8 = 0x14;
pub const OP_SET_HEART: u8 = 0x15;
pub const OP_ACTIVATE: u8 = 0x16;
pub const OP_LOG: u8 = 0x17;

// Stack / misc (4)
pub const OP_DUP: u8 = 0x18;
pub const OP_POP: u8 = 0x19;
pub const OP_SWAP: u8 = 0x1A;
pub const OP_NOP: u8 = 0x1B;

/// Opcode count (28 in v0). Room remains in 0..255 for future families.
pub const OP_COUNT: u8 = 0x1C;

/// 2-byte sentinel at a slot's start meaning "not yet lowered; use the AST
/// interpreter". Lets Phase 3B/3C lower abilities incrementally while all
/// 6,529 Rust tests stay green at every step.
pub const FALLBACK_SENTINEL: u16 = 0xFFFF;

/// Number of abilities lowered to native opcode streams so far. Monotonic
/// needle for Phase 3C: 0 at Phase 3B (all 1,143 ordinal trees are proven
/// lossless, none yet execute as opcodes), growing one family at a time with
/// 0 / 6,529 test failures.
pub const LOWERED_OPCODE_COUNT: usize = 0;

/// True if ability `idx` has a lowered opcode stream (not the fallback sentinel).
/// Abilities with `idx >= LOWERED_OPCODE_COUNT` fall back to the AST path.
#[inline]
pub fn is_lowered(idx: usize) -> bool {
    idx < LOWERED_OPCODE_COUNT
}

/// Decode ability `idx` from the flat ordinal bytecode. Byte-equivalent to
/// `super::vm::get_ability(idx)` for all 1,143 abilities (proven by the
/// equivalence test). This is the lossless foundation the opcode executor
/// will consume.
pub fn get_ability_flat(idx: usize) -> Result<crate::card::Ability, super::vm::DecodeError> {
    super::vm::get_ability_flat(idx)
}
