//! X11 category root: the `perf` category extracted from the
//! `run_all` crate into its own test root (build.rs mirror +
//! skip-in-run_all; layout mirrors run_all so
//! `crate::test_modules::support::…` imports resolve unchanged).
//! The CI allocation gate targets THIS root
//! (`--test perf_tests -- alloc_profile`).

#[allow(dead_code, unused_imports)] // helpers shared with run_all; this root uses a subset
#[path = "helpers/mod.rs"]
mod helpers;

mod test_modules {
    pub mod support {
        include!(concat!(env!("OUT_DIR"), "/test_modules_support/mod.rs"));
    }

    include!(concat!(env!("OUT_DIR"), "/test_modules_perf/mod.rs"));
}
