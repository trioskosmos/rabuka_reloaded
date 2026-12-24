use crate::card::Ability;
use crate::Arc;

/// A lightweight handle to an ability stored in the bytecode blob.
///
/// `AbilityRef` stores a `u16` bytecode index (2 bytes). Call `resolve()`
/// to decode the ability from the compact bytecode on demand.
///
/// # Decoded-ability cache (std builds)
/// Decoding is deterministic per index, so resolved abilities are cached in a
/// per-slot `OnceLock` and repeat resolves are a cheap `Arc::clone`. The cache
/// stays lazy: only abilities actually triggered in a game are ever decoded,
/// keeping the console RAM profile (previously ~30-45 abilities/game decoded).
/// Cache overhead when empty: 936 × `OnceLock<Arc>` ≈ 15 KB.
///
/// # no_std builds
/// No cache (no std sync primitives); decodes on demand as before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AbilityRef(pub u16);

#[cfg(not(feature = "no_std"))]
fn decoded_slots() -> &'static Vec<std::sync::OnceLock<Arc<Ability>>> {
    use std::sync::OnceLock;
    static CACHE: OnceLock<Vec<OnceLock<Arc<Ability>>>> = OnceLock::new();
    CACHE.get_or_init(|| {
        (0..crate::ability::abilities_gen::NUM_ABILITIES)
            .map(|_| OnceLock::new())
            .collect()
    })
}

impl AbilityRef {
    pub fn index(idx: u16) -> Self {
        AbilityRef(idx)
    }

    pub fn idx(&self) -> u16 {
        self.0
    }

    /// Decode the ability from bytecode and return an owned `Arc<Ability>`.
    /// On decode failure, logs the error and returns a default (empty) ability
    /// so the game continues running. The error includes the ability index and
    /// byte range for debugging.
    ///
    /// # ⚠ Never write `&*ar.resolve()`
    ///
    /// The returned `Arc` is an owned value. Binding it to a variable
    /// (`let a = ar.resolve();`) extends its lifetime to the scope, but
    /// `&*ar.resolve()` used *directly as an expression* borrows a temporary
    /// that dies at the end of the statement — a dangling reference (UB,
    /// not a compile error). Read-only callers should use
    /// [`Self::with_ability`] or [`Self::peek`], which cannot dangle:
    /// `with_ability` holds the `Arc` inside its own frame for the whole
    /// closure, and `peek` borrows the process-global cache slot. Two such
    /// dangling references were introduced and fixed by inspection once
    /// already (ENGINE_AUDIT_FINDINGS.md §2.7); this warning is the lint
    /// note for the next reader.
    pub fn resolve(&self) -> Arc<Ability> {
        match self.try_resolve() {
            Ok(ability) => ability,
            Err(e) => {
                // Kept as a last-resort compatibility path: the corpus pins
                // zero decode substitutions, so this is a corrupt build or a
                // bad index. `try_resolve` is the strict API; this logs loudly
                // and keeps the process alive for console targets.
                log::error!(
                    "[ABILITY_CORRUPT] AbilityRef::resolve() failed for index {}: {e}",
                    self.0
                );
                Arc::new(Ability::default())
            }
        }
    }

    /// Strict form of [`Self::resolve`]: a decode failure is returned as an
    /// error naming the ability index, instead of silently becoming an empty
    /// ability. Successful decodes are cached exactly like `resolve`.
    pub fn try_resolve(&self) -> Result<Arc<Ability>, crate::ability::vm::DecodeError> {
        let idx = self.0 as usize;
        let count = crate::ability::vm::ability_count();
        if idx >= count {
            // Checked BEFORE any indexing: the slot array has `count` entries,
            // so a corrupt index (e.g. the 0xFFFF sentinel) panicked here
            // instead of returning the error the signature promises.
            return Err(crate::ability::vm::DecodeError::IndexOutOfRange {
                idx,
                max: count.saturating_sub(1),
            });
        }
        #[cfg(not(feature = "no_std"))]
        {
            let slot = &decoded_slots()[idx];
            if let Some(a) = slot.get() {
                return Ok(Arc::clone(a));
            }
            #[cfg(feature = "flat_vm")]
            let decoded = Arc::new(crate::ability::vm::get_ability_flat(idx)?);
            #[cfg(not(feature = "flat_vm"))]
            let decoded = Arc::new(crate::ability::vm::get_ability(idx)?);
            // Lost race is fine: both sides return a valid ability.
            let _ = slot.set(Arc::clone(&decoded));
            Ok(decoded)
        }

        #[cfg(feature = "no_std")]
        {
            #[cfg(feature = "flat_vm")]
            return Ok(Arc::new(crate::ability::vm::get_ability_flat(idx)?));
            #[cfg(not(feature = "flat_vm"))]
            Ok(Arc::new(crate::ability::vm::get_ability(idx)?))
        }
    }

    /// Borrowed form of [`Self::resolve`] for callers that only READ the ability.
    ///
    /// `resolve()` returns an owned `Arc`, and an `Arc::clone` is an atomic
    /// read-modify-write on a cache line that is shared by every worker thread
    /// (the decode slots are process-global). The read-only call sites were
    /// swept to this form (or `with_ability` / `resolve_ability!`) on
    /// 2026-10-23; the remaining `resolve()` callers are the ones that need
    /// to OWN the `Arc` — queue-entry builds, `resolve_constant_ability`,
    /// `find_printed_ability`, `AbilityActivation`, and the load-time
    /// `build_ability_indexes`. This costs nothing.
    ///
    /// Returns `None` only before the slot has been decoded; on `no_std` there
    /// is no slot cache at all, so callers there must keep using `resolve()`.
    #[inline]
    pub fn peek(&self) -> Option<&Ability> {
        #[cfg(not(feature = "no_std"))]
        {
            // Same bounds rule as `try_resolve`: never index the slot array
            // with an unchecked id.
            decoded_slots().get(self.0 as usize)?.get().map(|a| &**a)
        }
        #[cfg(feature = "no_std")]
        {
            None
        }
    }

    /// Run `f` against the ability, preferring the decoded cache (`peek`, no
    /// atomic RMW) and falling back to an owned `Arc` only when the slot is
    /// not yet decoded. This is the zero-friction form of
    /// [`crate::resolve_ability`]: no caller-declared storage, and the
    /// `&Ability` handed to `f` cannot outlive the `Arc` that backs it —
    /// the fallback `Arc` lives until the end of *this* call, so the
    /// `&*ar.resolve()` dangling idiom is not expressible through it.
    ///
    /// If `f` needs to keep the ability (or an `Arc` to it) beyond the call,
    /// use `resolve()` and bind it to a variable.
    pub fn with_ability<R>(&self, f: impl FnOnce(&Ability) -> R) -> R {
        match self.peek() {
            Some(a) => f(a),
            None => {
                let owned = self.resolve();
                f(&owned)
            }
        }
    }

    /// Legacy alias: returns `self.resolve()`.
    pub fn to_arc(&self) -> Arc<Ability> {
        self.resolve()
    }
}

/// Bind a borrowed `Ability` for the current scope, preferring the decoded
/// cache (`peek`, no atomic RMW) and falling back to an owned `Arc` only when
/// the slot is not yet decoded. Callers declare the storage, since the borrow
/// must outlive the macro:
///
///     let owned;
///     let ability = crate::resolve_ability!(ability_ref, owned);
///
/// `owned` is only written on the fallback path; `peek()` is a plain field
/// read, so a loop that only READS an ability pays no `Arc::clone`.
///
/// For a one-shot read prefer `AbilityRef::with_ability(|a| …)`, which needs
/// no caller-declared storage and cannot dangle; this macro remains for the
/// call sites that bind the reference for a longer scope.
#[macro_export]
macro_rules! resolve_ability {
    ($ability_ref:expr, $owned:ident) => {
        match $ability_ref.peek() {
            Some(a) => a,
            None => {
                $owned = $ability_ref.resolve();
                &$owned
            }
        }
    };
}
