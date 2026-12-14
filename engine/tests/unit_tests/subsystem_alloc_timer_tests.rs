//! Minimal unit coverage for the two infrastructure subsystems that have no
//! gameplay surface: the pooled allocator and the scope timer.
#[cfg(feature = "fast_alloc")]
use rabuka_engine::pool_alloc::PoolAllocator;
use rabuka_engine::timer::Timer;
#[cfg(feature = "fast_alloc")]
use std::alloc::{GlobalAlloc, Layout};

#[cfg(feature = "fast_alloc")]
#[test]
fn pooled_allocator_round_trips_block_for_every_size_class() {
    // A pooled block carries a width header; a size mismatch on deallocation
    // corrupts the system heap, so exercise each bin boundary explicitly.
    for size in [1usize, 8, 15, 16, 32, 64, 127, 128, 512, 513, 4096] {
        let layout = Layout::from_size_align(size, 8).expect("valid layout");
        unsafe {
            let ptr = PoolAllocator.alloc(layout);
            assert!(!ptr.is_null(), "alloc({size}) must succeed");
            // Touch the payload to prove the block is writable.
            std::ptr::write_bytes(ptr, 0x5A, size);
            PoolAllocator.dealloc(ptr, layout);
        }
    }
}

#[test]
fn timer_start_and_drop_are_noops_without_profiling() {
    // The default build compiles Timer down to a label; constructing and
    // dropping it in a scope must never panic or disturb global state.
    // The label round-trips through the accessor in every build flavour.
    {
        let t = Timer::start("unit_test_region");
        assert_eq!(t.label(), "unit_test_region", "started timer carries its label");
    }
    rabuka_engine::timer::reset();
}
