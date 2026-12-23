// Pins `AbilityRef::with_ability` against `resolve()` on both arms: the
// fallback (slot not yet decoded — the `Arc` lives inside the call) and the
// peek arm (slot decoded). The two must never disagree; the closure form is
// the misuse-proof read path introduced with the `&*ar.resolve()`
// dangling warning (ENGINE_AUDIT_FINDINGS.md §2.7 / PEK).
use rabuka_engine::ability::ability_store::AbilityRef;
use rabuka_engine::ability::vm::ability_count;

#[test]
fn with_ability_agrees_with_resolve_on_both_arms() {
    // An index whose slot is still pristine exercises the fallback arm. The
    // suite resolves abilities in parallel, so a pristine one may not exist
    // by the time this runs — that is fine: the last phase pins the peek arm
    // on a definitely-cached index, and both arms must return the same value.
    let fresh = (0..ability_count()).find(|&i| AbilityRef(u16::try_from(i).unwrap()).peek().is_none());
    if let Some(idx) = fresh {
        let r = AbilityRef(u16::try_from(idx).unwrap());
        let via_with = r.with_ability(|a| a.full_text.clone());
        let via_resolve = r.resolve().full_text.clone();
        assert_eq!(
            via_with, via_resolve,
            "with_ability (fallback arm) disagreed with resolve()"
        );
        // The slot is populated now; the peek arm must agree as well.
        let again = r.with_ability(|a| a.full_text.clone());
        assert_eq!(
            again, via_resolve,
            "with_ability (peek arm) disagreed with resolve()"
        );
    }

    let r = AbilityRef(0);
    let cached = r.with_ability(|a| a.triggers.clone());
    let direct = r.resolve().triggers.clone();
    assert_eq!(
        cached, direct,
        "with_ability disagreed with resolve() on a cached index"
    );
}

#[test]
fn try_resolve_reports_a_bad_index_instead_of_defaulting() {
    // The old path logged and returned an EMPTY ability, so a corrupt index
    // looked like a card with no effect. The strict API must say which index.
    let bad = AbilityRef(u16::MAX);
    let err = bad.try_resolve().expect_err("out-of-range index must be an error");
    let msg = format!("{err}");
    assert!(
        msg.contains(&u16::MAX.to_string()) || msg.to_lowercase().contains("index"),
        "error should name the index, got: {msg}"
    );
}
