//! Phase 3B/3C — Flat Suspendable VM dual-verification tests
//! (docs/FLAT_VM_ISA.md).
//!
//! Proves that `cards/compile_flat_vm.py`'s numeric ordinal bytecode is a
//! lossless lowering of all 1,143 abilities before any opcode semantics change:
//! decoding through `flat_bytecode.bin` must produce the exact same `Ability`
//! struct (compared via Debug, which covers every field) as `abilities.bin`.
//! Also pins the ISA constants and the control/display vocabulary split.

#![cfg(feature = "bytecode_abilities")]

use rabuka_engine::ability::flat_vm::flat_bytecode_gen as fg;
use rabuka_engine::ability::flat_vm as fv;
use rabuka_engine::ability::vm;

#[test]
fn flat_bytecode_decodes_all_abilities_identically() {
    assert_eq!(fg::NUM_FLAT_ABILITIES, vm::ability_count());
    assert_eq!(&fg::FLAT_BYTECODE[0..4], fg::FLAT_MAGIC);
    assert_eq!(
        u32::from_le_bytes(fg::FLAT_BYTECODE[4..8].try_into().unwrap()),
        fg::FLAT_VERSION
    );

    let mut checked = 0usize;
    for idx in 0..fg::NUM_FLAT_ABILITIES {
        let legacy = vm::get_ability(idx).unwrap_or_else(|e| panic!("legacy decode {idx}: {e:?}"));
        let flat = vm::get_ability_flat(idx)
            .unwrap_or_else(|e| panic!("flat decode {idx}: {e:?}"));
        assert_eq!(
            format!("{legacy:?}"),
            format!("{flat:?}"),
            "ability {idx}: flat ordinal bytecode diverged from legacy AST decode"
        );
        checked += 1;
    }
    assert_eq!(checked, 1143);
}

#[test]
fn flat_control_vocabulary_is_dense_and_small() {
    // All 251 field keys fit in the 1-byte u8 ordinal fast path (<0xFE).
    assert_eq!(fg::FLAT_KEY_COUNT, 251);
    assert!(fg::FLAT_KEY_COUNT < 0xFE);
    // The closed gameplay control vocabulary is ~7.8 KB / 373 strings, while
    // description strings (4,518) are never consulted by control flow.
    assert_eq!(fg::FLAT_CTRL_COUNT, 373);
    assert!(fg::get_flat_key(0).is_some());
    assert!(fg::get_flat_string(0).is_some());
    assert!(fg::is_ctrl_string(0));
    assert!(!fg::is_ctrl_string(fg::FLAT_CTRL_COUNT));
    assert!(fg::get_flat_key(fg::FLAT_KEY_COUNT).is_none());
}

#[test]
fn flat_vm_frame_and_opcode_constants_match_isa() {
    let f = fv::FlatVmFrame::default();
    assert_eq!(f.pc, 0);
    assert_eq!(f.sp, 0);
    assert_eq!(f.stack.len(), 16);
    assert_eq!(f.selected.len(), 16);
    assert_eq!(fv::OP_RET, 0x00);
    assert_eq!(fv::OP_COUNT, 0x1C);
    assert_eq!(fv::FALLBACK_SENTINEL, 0xFFFF);
    assert_eq!(fv::LOWERED_OPCODE_COUNT, 0);
}
