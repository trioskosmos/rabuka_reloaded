//! Zone vocabulary — ability and engine zones are one type.

use rabuka_engine::ability::enums::ZoneId as AbilityZone;
use rabuka_engine::core::types::ZoneId;

#[test]
fn ability_zone_is_the_engine_zone() {
    let as_engine: ZoneId = AbilityZone::Stage;
    assert_eq!(as_engine, ZoneId::Stage);
    // Stage-area spellings are positions (core::types::STAGE_AREA_WIRE), not
    // separate ZoneId variants; they all name the one physical stage.
    assert_eq!(AbilityZone::from_str("center"), Some(ZoneId::Stage));
    assert_eq!(AbilityZone::from_str("left"), Some(ZoneId::Stage));
    assert_eq!(AbilityZone::from_str("right"), Some(ZoneId::Stage));
}

#[test]
fn alias_drift_dies_at_boundary() {
    // "energy" and "energy_zone" are DISTINCT variants (each round-trips
    // through its own string) that `equivalent` declares the same zone.
    assert!(ZoneId::from_source_str("energy").equivalent(&ZoneId::from_source_str("energy_zone")));
    assert_eq!(
        ZoneId::from_str(ZoneId::EnergyZone.to_str()),
        Some(ZoneId::EnergyZone),
        "the typed wrapper must round-trip its own string"
    );
    // "discard" vs "waitroom" are distinct variants but `equivalent` treats them as same — typed wrapper normalizes via equivalent/matches_source
    assert!(ZoneId::from_source_str("discard").equivalent(&ZoneId::from_source_str("waitroom")));
    assert!(ZoneId::from_source_str("waitroom").equivalent(&ZoneId::from_source_str("discard")));
    // Unknown stays Unknown — caller gets loud log via push_movement_event drift detection
    assert_eq!(ZoneId::from_source_str("energy|energy_zone"), ZoneId::Unknown);
    assert_eq!(ZoneId::from_source_str(""), ZoneId::Unknown);
}
