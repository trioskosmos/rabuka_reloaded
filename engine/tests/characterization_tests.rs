//! X11 category root: the `characterization` category extracted
//! from the `run_all` crate into its own test root (build.rs mirror
//! + skip-in-run_all; layout mirrors run_all so
//! `crate::test_modules::support::…` imports resolve unchanged).
//! The CI bytecode-oracle step targets THIS root
//! (`--test characterization_tests`), not run_all.

#[allow(dead_code, unused_imports)] // helpers shared with run_all; this root uses a subset
#[path = "helpers/mod.rs"]
mod helpers;

mod test_modules {
    pub mod support {
        include!(concat!(env!("OUT_DIR"), "/test_modules_support/mod.rs"));
    }

    include!(concat!(env!("OUT_DIR"), "/test_modules_characterization/mod.rs"));
}
