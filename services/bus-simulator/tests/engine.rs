//! FR-16: real geometry, stop order, delay and restart with an injected UTC clock.
use bus_simulator::{
    engine::{DEMO_CAPACITY, advance, door_counts},
    geometry::Geometry,
    model::{Fault, FaultRequest, Journey, VehicleState},
};
use chrono::{TimeZone, Utc};
use contracts::{
    network::{Direction, StopTime, TimetableKind, Trip, Variant, VariantStop},
    telemetry::{StopEventKind, TelemetryMessage},
};
use uuid::Uuid;
fn at(n: i64) -> chrono::DateTime<Utc> {
    Utc.timestamp_opt(1_800_000_000 + n, 0).unwrap()
}
fn journey() -> Journey {
    let variant = Variant {
        id: "route".into(),
        direction: Direction::Outbound,
        origin_stop_id: "a".into(),
        destination_stop_id: "c".into(),
        shape: vec![[-8.4, 40.2], [-8.39, 40.2], [-8.38, 40.2]],
        stops: (0..3)
            .map(|i| VariantStop {
                position: i + 1,
                stop_id: format!("s{i}"),
                name: format!("Stop {i}"),
                lat: 40.2,
                lon: -8.4 + f64::from(i) * 0.01,
            })
            .collect(),
    };
    let trip = Trip {
        planned_trip_id: "trip-1".into(),
        dated_trip_id: "trip-1@2027-01-14".into(),
        line_id: "line".into(),
        variant_id: variant.id.clone(),
        direction: Direction::Outbound,
        timetable_kind: TimetableKind::Derived,
        stop_times: (0..3)
            .map(|i| StopTime {
                position: i + 1,
                stop_id: format!("s{i}"),
                name: format!("Stop {i}"),
                expected_at: at(i64::from(i) * 10),
                expected_local: at(i64::from(i) * 10).fixed_offset(),
                arrival_local: None,
                arrival_at: None,
            })
            .collect(),
    };
    let distances = Geometry::new(variant.shape.clone())
        .unwrap()
        .stops(&variant, 10.0)
        .unwrap();
    Journey {
        trip,
        variant,
        distances,
    }
}
#[test]
fn geometry_follows_direction_and_clamps_instead_of_bouncing() {
    let j = journey();
    let g = Geometry::new(j.variant.shape.clone()).unwrap();
    let end = *g.cumulative.last().unwrap();
    assert_eq!(g.position(end * 2.0), [-8.38, 40.2]);
    assert_eq!(g.position(-10.0), [-8.4, 40.2]);
    assert!(Geometry::new(vec![[0.0, 0.0]; 2]).is_err());
    let mut invalid = j.variant;
    invalid.stops[1].lat = 45.0;
    assert!(g.stops(&invalid, 10.0).is_err());
}
#[test]
fn scheduled_stops_emit_once_in_order_and_state_survives_serialization() {
    let mut state = VehicleState::default();
    let first = advance(&mut state, "bus-01", None, at(0), Some(journey()));
    assert_eq!(
        first
            .iter()
            .filter(|m| matches!(m, TelemetryMessage::Stop(_)))
            .count(),
        2
    );
    let position = advance(&mut state, "bus-01", Some(at(0)), at(5), None);
    match position.last().unwrap() {
        TelemetryMessage::Position(p) => assert!((p.lon - (-8.395)).abs() < 1e-8),
        _ => panic!("position expected"),
    }
    let mut restarted: VehicleState =
        serde_json::from_value(serde_json::to_value(state).unwrap()).unwrap();
    let end = advance(&mut restarted, "bus-01", Some(at(5)), at(20), None);
    let stops: Vec<_> = end
        .iter()
        .filter_map(|m| {
            if let TelemetryMessage::Stop(s) = m {
                Some((s.stop_id.as_str(), s.event))
            } else {
                None
            }
        })
        .collect();
    assert_eq!(
        stops,
        vec![
            ("s1", StopEventKind::Arrival),
            ("s1", StopEventKind::Departure),
            ("s2", StopEventKind::Arrival),
            ("s2", StopEventKind::Departure)
        ]
    );
    assert!(restarted.journey.is_none());
    assert_eq!(restarted.onboard, 0);
}
#[test]
fn delay_holds_position_then_resumes_with_original_dated_trip() {
    let mut s = VehicleState::default();
    advance(&mut s, "bus-01", None, at(0), Some(journey()));
    s.fault = Some(Fault {
        id: Uuid::new_v4(),
        request: FaultRequest::Delay {
            duration_seconds: 10,
        },
        started_at: at(0),
        expires_at: at(10),
    });
    let delayed = advance(&mut s, "bus-01", Some(at(0)), at(10), None);
    assert_eq!(s.delay_ms, 10_000);
    assert_eq!(s.next_stop, 1);
    assert!(
        delayed
            .iter()
            .all(|m| !matches!(m, TelemetryMessage::Stop(_)))
    );
    let next = advance(&mut s, "bus-01", Some(at(10)), at(20), None);
    assert!(next.iter().any(|m|matches!(m,TelemetryMessage::Stop(v) if v.stop_id=="s1" && v.trip_id=="trip-1@2027-01-14" && v.recorded_at==at(20))));
}

#[test]
fn an_idle_broken_bus_cannot_start_a_journey_and_resumes_as_out_of_service() {
    let mut s = VehicleState {
        fault: Some(Fault {
            id: Uuid::new_v4(),
            request: FaultRequest::Breakdown {
                duration_seconds: 10,
            },
            started_at: at(0),
            expires_at: at(10),
        }),
        ..Default::default()
    };
    assert!(advance(&mut s, "bus-01", None, at(5), Some(journey())).is_empty());
    assert!(s.journey.is_none());
    let expired = advance(&mut s, "bus-01", Some(at(5)), at(10), None);
    assert!(expired.iter().any(|m|matches!(m,TelemetryMessage::Status(v) if v.status==contracts::telemetry::VehicleStatus::OutOfService)));
}

#[test]
fn door_fixtures_reach_every_occupancy_level_without_exceeding_capacity() {
    // FR-29 levels over the D-16 capacity: low < 55, medium 55..=108, full >= 109.
    let ride = |n: usize| {
        let mut onboard = 0;
        (0..n)
            .map(|i| {
                let (boarded, alighted) = door_counts(i, n, onboard);
                onboard = onboard - alighted + boarded;
                onboard
            })
            .collect::<Vec<_>>()
    };
    let long = ride(25);
    assert!(long.iter().all(|&c| c <= DEMO_CAPACITY));
    assert!(long.iter().any(|&c| c < 55));
    assert!(long.iter().any(|&c| (55..=108).contains(&c)));
    assert!(long.iter().any(|&c| c >= 109));
    assert_eq!(long.last(), Some(&0), "everyone leaves at the final stop");
    assert!(ride(14).iter().any(|&c| (55..=108).contains(&c)));
    assert!(ride(32).iter().all(|&c| c <= DEMO_CAPACITY));
}
