//! X11 category root: the `effects` category (878 files, the
//! largest) extracted from the `run_all` crate into its own test
//! root. build.rs mirrors `tests/test_modules/effects/` into
//! `OUT_DIR/test_modules_effects/` and skips the category in
//! run_all's tree; helpers ride along via #[path] as in the other
//! extracted roots.
//!
//! The module is named `test_modules` (not `effects`) and the shared
//! `support` mirror_tree is included beside it, so cross-category
//! imports (`crate::test_modules::support::…`) resolve exactly as
//! they did under run_all.

#[allow(dead_code, unused_imports)] // helpers shared with run_all; this root uses a subset
#[path = "helpers/mod.rs"]
mod helpers;

mod test_modules {
    pub mod support {
        include!(concat!(env!("OUT_DIR"), "/test_modules_support/mod.rs"));
    }

    include!(concat!(env!("OUT_DIR"), "/test_modules_effects/mod.rs"));
}
