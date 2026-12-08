use contracts::{Event, core_events::DisruptionChanged};
use serde_json::json;

#[test]
fn dated_trip_is_additive_in_version_one() {
    let mut payload = json!({
        "disruption_id": "00000000-0000-0000-0000-000000000001",
        "scopes": [{ "kind": "trip", "id": "S1-out.wd.1" }],
        "kind": "delay",
        "status": "active",
        "source": "telemetry",
        "delay_minutes": 6,
        "description": "Delayed"
    });
    let old: DisruptionChanged = serde_json::from_value(payload.clone()).unwrap();
    assert!(
        serde_json::to_value(old)
            .unwrap()
            .get("dated_trip_id")
            .is_none()
    );

    payload["dated_trip_id"] = json!("S1-out.wd.1@2026-11-16");
    let dated: DisruptionChanged = serde_json::from_value(payload.clone()).unwrap();
    assert_eq!(DisruptionChanged::VERSION, 1);
    assert_eq!(serde_json::to_value(dated).unwrap(), payload);
}
