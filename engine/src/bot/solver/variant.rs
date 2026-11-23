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

/// Whether `evaluate_end_of_main` should price its leaf with the zero-`v8_live`
/// `live_game` evaluator instead of `live_solver`.
#[inline]
pub fn use_v14_live() -> bool {
    current() >= GEN_V14 || std::env::var("V14_MAIN_LIVE").as_deref() == Ok("1")
}

/// Read a `0/1` env flag, default OFF.
#[inline]
pub fn env_flag(name: &str) -> bool {
    std::env::var(name).as_deref() == Ok("1")
}

/// Read a `f64` env knob, clamped to `[lo, hi]`, falling back to `default`.
#[inline]
pub fn env_f64(name: &str, default: f64, lo: f64, hi: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|w| (lo..=hi).contains(w))
        .unwrap_or(default)
}
