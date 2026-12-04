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

fn journey_with_dwell() -> Journey {
    let mut j = journey();
    let t = |text: &str| text.parse::<chrono::DateTime<Utc>>().unwrap();
    let s0 = t("2026-11-16T08:20:00Z");
    let s1_arr = t("2026-11-16T08:24:00Z");
    let s1_dep = t("2026-11-16T08:25:00Z");
    let s2 = t("2026-11-16T08:30:00Z");
    j.trip.dated_trip_id = "trip-dwell@2026-11-16".into();
    j.trip.stop_times[0].arrival_at = Some(s0);
    j.trip.stop_times[0].arrival_local = Some(s0.fixed_offset());
    j.trip.stop_times[0].expected_at = s0;
    j.trip.stop_times[0].expected_local = s0.fixed_offset();

    j.trip.stop_times[1].arrival_at = Some(s1_arr);
    j.trip.stop_times[1].arrival_local = Some(s1_arr.fixed_offset());
    j.trip.stop_times[1].expected_at = s1_dep;
    j.trip.stop_times[1].expected_local = s1_dep.fixed_offset();

    j.trip.stop_times[2].arrival_at = None;
    j.trip.stop_times[2].arrival_local = None;
    j.trip.stop_times[2].expected_at = s2;
    j.trip.stop_times[2].expected_local = s2.fixed_offset();
    j
}

fn stop_events(messages: &[TelemetryMessage]) -> Vec<(&str, StopEventKind, chrono::DateTime<Utc>)> {
    messages
        .iter()
        .filter_map(|m| match m {
            TelemetryMessage::Stop(s) => Some((s.stop_id.as_str(), s.event, s.recorded_at)),
            _ => None,
        })
        .collect()
}

fn position(messages: &[TelemetryMessage]) -> (f64, f64) {
    messages
        .iter()
        .find_map(|m| match m {
            TelemetryMessage::Position(p) => Some((p.lat, p.lon)),
            _ => None,
        })
        .expect("position expected")
}

/// André's review of #56 with #89/#66 (FR-10, FR-16): when a StopTime has a known `arrival_at`
/// earlier than `expected_at`, emit arrival at `arrival_at`, hold at the stop until `expected_at`,
/// emit departure at `expected_at`, and keep same-instant fallback when `arrival_at` is null.
#[test]
fn known_arrival_emits_separately_holds_at_stop_and_keeps_both_delays_zero() {
    let t = |text: &str| text.parse::<chrono::DateTime<Utc>>().unwrap();
    let j = journey_with_dwell();
    let stops = j.trip.stop_times.clone();
    let mut state = VehicleState::default();
    let mut emitted_stops = Vec::new();

    let m0 = advance(
        &mut state,
        "bus-01",
        None,
        t("2026-11-16T08:20:00Z"),
        Some(j),
    );
    assert_eq!(
        stop_events(&m0),
        vec![
            ("s0", StopEventKind::Arrival, t("2026-11-16T08:20:00Z")),
            ("s0", StopEventKind::Departure, t("2026-11-16T08:20:00Z")),
        ]
    );
    emitted_stops.extend(
        stop_events(&m0)
            .into_iter()
            .map(|(s, k, r)| (s.to_owned(), k, r)),
    );

    // En route from s0 (08:20) to s1 arrival (08:24): halfway at 08:22.
    let mid_in = advance(
        &mut state,
        "bus-01",
        Some(t("2026-11-16T08:20:00Z")),
        t("2026-11-16T08:22:00Z"),
        None,
    );
    assert!(stop_events(&mid_in).is_empty());
    let (lat, lon) = position(&mid_in);
    assert!((lat - 40.2).abs() < 1e-8);
    assert!((lon - (-8.395)).abs() < 1e-8);

    // Arrival at s1 (08:24): Arrival only, no Departure or PassengerCount yet.
    let arr = advance(
        &mut state,
        "bus-01",
        Some(t("2026-11-16T08:22:00Z")),
        t("2026-11-16T08:24:00Z"),
        None,
    );
    assert_eq!(
        stop_events(&arr),
        vec![("s1", StopEventKind::Arrival, t("2026-11-16T08:24:00Z"))]
    );
    assert!(
        arr.iter()
            .all(|m| !matches!(m, TelemetryMessage::PassengerCount(_)))
    );
    let (lat, lon) = position(&arr);
    assert!((lat - 40.2).abs() < 1e-8);
    assert!((lon - (-8.39)).abs() < 1e-8);
    emitted_stops.extend(
        stop_events(&arr)
            .into_iter()
            .map(|(s, k, r)| (s.to_owned(), k, r)),
    );

    // Dwelling between 08:24 and 08:25: bus stays at s1, including across state serialization.
    let dwell_1 = advance(
        &mut state,
        "bus-01",
        Some(t("2026-11-16T08:24:00Z")),
        t("2026-11-16T08:24:20Z"),
        None,
    );
    assert!(stop_events(&dwell_1).is_empty());
    let (lat, lon) = position(&dwell_1);
    assert!((lat - 40.2).abs() < 1e-8);
    assert!((lon - (-8.39)).abs() < 1e-8);

    let mut restarted: VehicleState =
        serde_json::from_value(serde_json::to_value(state).unwrap()).unwrap();
    let dwell_2 = advance(
        &mut restarted,
        "bus-01",
        Some(t("2026-11-16T08:24:20Z")),
        t("2026-11-16T08:24:45Z"),
        None,
    );
    assert!(stop_events(&dwell_2).is_empty());
    let (lat, lon) = position(&dwell_2);
    assert!((lat - 40.2).abs() < 1e-8);
    assert!((lon - (-8.39)).abs() < 1e-8);

    // Departure from s1 (08:25): PassengerCount + Departure, no duplicate Arrival.
    let dep = advance(
        &mut restarted,
        "bus-01",
        Some(t("2026-11-16T08:24:45Z")),
        t("2026-11-16T08:25:00Z"),
        None,
    );
    assert_eq!(
        stop_events(&dep),
        vec![("s1", StopEventKind::Departure, t("2026-11-16T08:25:00Z"))]
    );
    assert!(
        dep.iter()
            .any(|m| matches!(m, TelemetryMessage::PassengerCount(c) if c.stop_id == "s1" && c.recorded_at == t("2026-11-16T08:25:00Z")))
    );
    let (lat, lon) = position(&dep);
    assert!((lat - 40.2).abs() < 1e-8);
    assert!((lon - (-8.39)).abs() < 1e-8);
    emitted_stops.extend(
        stop_events(&dep)
            .into_iter()
            .map(|(s, k, r)| (s.to_owned(), k, r)),
    );

    // En route from s1 (08:25) to s2 (08:30, arrival_at = None): halfway at 08:27:30.
    let mid_out = advance(
        &mut restarted,
        "bus-01",
        Some(t("2026-11-16T08:25:00Z")),
        t("2026-11-16T08:27:30Z"),
        None,
    );
    assert!(stop_events(&mid_out).is_empty());
    let (lat, lon) = position(&mid_out);
    assert!((lat - 40.2).abs() < 1e-8);
    assert!((lon - (-8.385)).abs() < 1e-8);

    // Stop s2 has arrival_at = None: keeps same-instant Arrival + PassengerCount + Departure.
    let end = advance(
        &mut restarted,
        "bus-01",
        Some(t("2026-11-16T08:27:30Z")),
        t("2026-11-16T08:30:00Z"),
        None,
    );
    assert_eq!(
        stop_events(&end),
        vec![
            ("s2", StopEventKind::Arrival, t("2026-11-16T08:30:00Z")),
            ("s2", StopEventKind::Departure, t("2026-11-16T08:30:00Z")),
        ]
    );
    assert!(restarted.journey.is_none());
    assert!(!restarted.arrived_at_next_stop);
    emitted_stops.extend(
        stop_events(&end)
            .into_iter()
            .map(|(s, k, r)| (s.to_owned(), k, r)),
    );

    // Match 004's delay comparison (arrival vs arrival_at.unwrap_or(expected_at), departure vs expected_at).
    for (stop_id, kind, recorded_at) in emitted_stops {
        let stop = stops.iter().find(|s| s.stop_id == stop_id).unwrap();
        let scheduled = match kind {
            StopEventKind::Arrival => stop.arrival_at.unwrap_or(stop.expected_at),
            StopEventKind::Departure => stop.expected_at,
        };
        assert_eq!(
            (recorded_at - scheduled).num_seconds(),
            0,
            "{stop_id} {kind:?} should have zero delay"
        );
    }
}

#[test]
fn delay_fault_shifts_separate_arrival_and_departure_while_preserving_dwell() {
    let t = |text: &str| text.parse::<chrono::DateTime<Utc>>().unwrap();
    let mut state = VehicleState::default();
    advance(
        &mut state,
        "bus-01",
        None,
        t("2026-11-16T08:20:00Z"),
        Some(journey_with_dwell()),
    );
    state.fault = Some(Fault {
        id: Uuid::new_v4(),
        request: FaultRequest::Delay {
            duration_seconds: 30,
        },
        started_at: t("2026-11-16T08:21:00Z"),
        expires_at: t("2026-11-16T08:21:30Z"),
    });
    let at_sched_arr = advance(
        &mut state,
        "bus-01",
        Some(t("2026-11-16T08:20:00Z")),
        t("2026-11-16T08:24:00Z"),
        None,
    );
    assert!(stop_events(&at_sched_arr).is_empty());

    let arr = advance(
        &mut state,
        "bus-01",
        Some(t("2026-11-16T08:24:00Z")),
        t("2026-11-16T08:24:30Z"),
        None,
    );
    assert_eq!(
        stop_events(&arr),
        vec![("s1", StopEventKind::Arrival, t("2026-11-16T08:24:30Z"))]
    );

    let still_dwelling = advance(
        &mut state,
        "bus-01",
        Some(t("2026-11-16T08:24:30Z")),
        t("2026-11-16T08:25:00Z"),
        None,
    );
    assert!(stop_events(&still_dwelling).is_empty());
    let (_, lon) = position(&still_dwelling);
    assert!((lon - (-8.39)).abs() < 1e-8);

    let dep = advance(
        &mut state,
        "bus-01",
        Some(t("2026-11-16T08:25:00Z")),
        t("2026-11-16T08:25:30Z"),
        None,
    );
    assert_eq!(
        stop_events(&dep),
        vec![("s1", StopEventKind::Departure, t("2026-11-16T08:25:30Z"))]
    );
}

#[test]
fn single_tick_crossing_dwell_emits_distinct_instants_and_legacy_state_deserializes() {
    let t = |text: &str| text.parse::<chrono::DateTime<Utc>>().unwrap();
    let legacy = serde_json::json!({
        "sequence": 42,
        "journey": null,
        "next_stop": 0,
        "onboard": 0,
        "delay_ms": 0,
        "fault": null,
        "last_ack": null,
        "last_send_ok": true,
        "lat": null,
        "lon": null,
        "recorded_at": null
    });
    let mut state: VehicleState = serde_json::from_value(legacy).unwrap();
    assert!(!state.arrived_at_next_stop);

    advance(
        &mut state,
        "bus-01",
        None,
        t("2026-11-16T08:20:00Z"),
        Some(journey_with_dwell()),
    );
    let jumped = advance(
        &mut state,
        "bus-01",
        Some(t("2026-11-16T08:20:00Z")),
        t("2026-11-16T08:25:00Z"),
        None,
    );
    assert_eq!(
        stop_events(&jumped),
        vec![
            ("s1", StopEventKind::Arrival, t("2026-11-16T08:24:00Z")),
            ("s1", StopEventKind::Departure, t("2026-11-16T08:25:00Z")),
        ]
    );
}
