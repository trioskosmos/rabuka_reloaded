//! Zone vocabulary — ability and engine zones are one type.

use rabuka_engine::ability::enums::ZoneId as AbilityZone;
use rabuka_engine::core::types::ZoneId;

#[test]
fn ability_zone_is_the_engine_zone() {
    let as_engine: ZoneId = AbilityZone::Stage;
    assert_eq!(as_engine, ZoneId::Stage);
    assert_eq!(AbilityZone::from_str("center"), Some(ZoneId::StageCenter));
    assert_eq!(AbilityZone::from_str("left"), Some(ZoneId::StageLeft));
    assert_eq!(AbilityZone::from_str("right"), Some(ZoneId::StageRight));
}

#[test]
fn alias_drift_dies_at_boundary() {
    // "energy" vs "energy_zone" both normalize to same ZoneId::Energy via typed wrapper
    assert_eq!(ZoneId::from_source_str("energy"), ZoneId::from_source_str("energy_zone"));
    // "discard" vs "waitroom" are distinct variants but `equivalent` treats them as same — typed wrapper normalizes via equivalent/matches_source
    assert!(ZoneId::from_source_str("discard").equivalent(&ZoneId::from_source_str("waitroom")));
    assert!(ZoneId::from_source_str("waitroom").equivalent(&ZoneId::from_source_str("discard")));
    // Unknown stays Unknown — caller gets loud log via push_movement_event drift detection
    assert_eq!(ZoneId::from_source_str("energy|energy_zone"), ZoneId::Unknown);
    assert_eq!(ZoneId::from_source_str(""), ZoneId::Unknown);
}
