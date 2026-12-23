//! Which generation of the mathematical solver is currently deciding.
//!
//! The solver modules (`live_game`, `main_dag`, `belief`) share one code path
//! across `v14` and `v15`; the differences are *defaults*, not branches. A
//! thread-local generation lets a decision select those defaults without
//! threading a parameter through every leaf evaluation (the live evaluator is
//! called from deep inside the Main DAG and from the choice evaluator).
//!
//! Precedence, deliberately: an explicit env ablation always wins over the
//! generation default, so `V15_FA=0` on `v15` reproduces `v14`'s value
//! exactly. That is what makes each change a single-variable measurement
//! instead of a bundle.
//!
//! `gen` values:
//! - `0`  — legacy (`v11`/`v13`): `evaluate_end_of_main` uses `live_solver`.
//! - `14` — `v14`: unified zero-`v8_live` leaf, fixed opponent model.
//! - `15` — `v15`: `v14` with the 2-turn Main lookahead rerank removed. The
//!   count-conditioned opponent model and the First-Attacker response are
//!   re-runnable arms, both default OFF because they measured negative.
//! - `16` — `v16`: `v15` + a policy-consistent T+1 continuation value: the next
//!   turn is rolled with the same DAG value function instead of a greedy
//!   stat-ranked playout. MEASURED NEGATIVE (−2.75 pp, ~6× slower), kept as an
//!   ablation seat. `V15_LA_MODE=2` reproduces `v15` exactly.

use std::cell::Cell;

pub const GEN_LEGACY: u8 = 0;
pub const GEN_V14: u8 = 14;
pub const GEN_V15: u8 = 15;
pub const GEN_V16: u8 = 16;

thread_local! {
    static GEN: Cell<u8> = const { Cell::new(GEN_LEGACY) };
}

#[inline]
pub fn current() -> u8 {
    GEN.with(|c| c.get())
}

/// RAII guard selecting the generation for the duration of one decision.
pub struct GenGuard {
    prev: u8,
}

impl GenGuard {
    pub fn enter(gen: u8) -> Self {
        let prev = GEN.with(|c| {
            let old = c.get();
            c.set(gen);
            old
        });
        Self { prev }
    }
}

impl Drop for GenGuard {
    fn drop(&mut self) {
        GEN.with(|c| c.set(self.prev));
    }
}

/// Read an env-derived value ONCE per process and cache it in a per-call-site
/// `static`. The solver's leaf evaluators used to call `std::env::var` (a
/// global lock + `GetEnvironmentVariableW` + a `String` allocation on Windows)
/// a dozen-plus times per Main-DAG leaf. Every knob read through this macro is
/// set by the arena's `--env` before any game starts and never changes during
/// a run, so caching is behaviour-identical. Do NOT use it for a knob that a
/// test flips at runtime (`V15_LA_MODE` is the one such knob).
macro_rules! env_once {
    ($t:ty, $e:expr) => {{
        static CELL: std::sync::OnceLock<$t> = std::sync::OnceLock::new();
        *CELL.get_or_init(|| $e)
    }};
}
pub(crate) use env_once;

/// Read a `0/1` env flag, default OFF.
#[inline]
pub fn env_flag(name: &str) -> bool {
    std::env::var(name).as_deref() == Ok("1")
}

/// Read a `f64` env knob, clamped to `[lo, hi]`, falling back to `default`.
///
/// The clamp is real: a value outside the range is pinned to the boundary,
/// not discarded. It used to be `.filter(in range).unwrap_or(default)`, so
/// `V18_RACE_Z=99` silently became the default `1.75` (indistinguishable from
/// the knob being unset) instead of the documented `5.0`. Both the clamp and
/// the non-numeric fallback now say so on stderr; callers wrap this in
/// `env_once!`, so it is printed once per knob.
#[inline]
pub fn env_f64(name: &str, default: f64, lo: f64, hi: f64) -> f64 {
    let raw = match std::env::var(name) {
        Ok(v) => v,
        Err(_) => return default,
    };
    let Ok(v) = raw.parse::<f64>() else {
        eprintln!("{name}={raw}: not a number; using default {default}");
        return default;
    };
    if !v.is_finite() {
        eprintln!("{name}={raw}: not finite; using default {default}");
        return default;
    }
    let clamped = v.clamp(lo, hi);
    if clamped != v {
        eprintln!("{name}={v}: outside [{lo}, {hi}]; clamped to {clamped}");
    }
    clamped
}

/// Whether `evaluate_end_of_main` should price its leaf with the zero-`v8_live`
/// `live_game` evaluator instead of `live_solver`.
#[inline]
pub fn use_v14_live() -> bool {
    current() >= GEN_V14 || env_once!(bool, env_flag("V14_MAIN_LIVE"))
}

thread_local! {
    /// Whether the current leaf evaluation belongs to a `v8`-only arm scope.
    ///
    /// `v8` and `v15` share the whole solver leaf, so a shared leaf change is
    /// symmetric in a v8-vs-v15 mirror and can never beat the v15 baseline.
    /// `strategy_v8` marks its own Main evaluations with this scope, letting an
    /// experimental leaf term be measured as a single-variable change.
    static V8_LEAF_ARM: Cell<bool> = const { Cell::new(false) };
}

/// RAII scope marking v8-only leaf evaluations (see `V8_LEAF_ARM`).
pub struct V8LeafArmGuard {
    prev: bool,
}

impl V8LeafArmGuard {
    pub fn enter() -> Self {
        let prev = V8_LEAF_ARM.with(|c| {
            let old = c.get();
            c.set(true);
            old
        });
        Self { prev }
    }
}

impl Drop for V8LeafArmGuard {
    fn drop(&mut self) {
        V8_LEAF_ARM.with(|c| c.set(self.prev));
    }
}

#[inline]
pub fn v8_leaf_arm_active() -> bool {
    V8_LEAF_ARM.with(|c| c.get())
}

thread_local! {
    /// Second v8-only leaf scope, for the exact hand-live pass arm. Kept
    /// separate from `V8_LEAF_ARM` so each leaf experiment stays a
    /// single-variable change.
    static V8_HAND_PASS_ARM: Cell<bool> = const { Cell::new(false) };
}

/// RAII scope marking v8-only hand-pass leaf evaluations.
pub struct V8HandPassArmGuard {
    prev: bool,
}

impl V8HandPassArmGuard {
    pub fn enter() -> Self {
        let prev = V8_HAND_PASS_ARM.with(|c| {
            let old = c.get();
            c.set(true);
            old
        });
        Self { prev }
    }
}

impl Drop for V8HandPassArmGuard {
    fn drop(&mut self) {
        V8_HAND_PASS_ARM.with(|c| c.set(self.prev));
    }
}

#[inline]
pub fn v8_hand_pass_arm_active() -> bool {
    V8_HAND_PASS_ARM.with(|c| c.get())
}
