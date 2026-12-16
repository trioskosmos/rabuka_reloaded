//! X11 category root (pilot): the `integration` category extracted
//! from the `run_all` crate into its own test root. build.rs mirrors
//! `tests/test_modules/integration/` into
//! `OUT_DIR/test_modules_integration/` and skips the category in
//! run_all's tree; helpers ride along via #[path] as in the other
//! extracted roots.

#[allow(dead_code, unused_imports)] // helpers shared with run_all; this root uses a subset
#[path = "helpers/mod.rs"]
mod helpers;

mod integration {
    include!(concat!(env!("OUT_DIR"), "/test_modules_integration/mod.rs"));
}
