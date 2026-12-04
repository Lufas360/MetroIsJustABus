//! Deterministic real-clock motion and door fixtures (FR-09/10/11/16, FR-30).
use crate::{
    geometry::Geometry,
    model::{FaultRequest, Journey, VehicleState, stop_arrival},
};
use chrono::{DateTime, Utc};
use contracts::telemetry::{
    PassengerCount, PositionReport, StopEvent, StopEventKind, TelemetryMessage, VehicleStatus,
    VehicleStatusReport,
};

/// Demo capacity (D-16 default); fixtures never exceed it, so they raise no sensor anomaly.
pub const DEMO_CAPACITY: u32 = 136;

/// Demo door counts at zero-based stop `i` of `n`: mostly boarding in the first half and
/// alighting in the second, so long trips pass through low, medium and full (FR-29).
pub fn door_counts(i: usize, n: usize, onboard: u32) -> (u32, u32) {
    if i + 1 >= n {
        return (0, onboard);
    }
    let (board, alight) = if 2 * i < n { (8, 2) } else { (2, 12) };
    let alighted = onboard.min((i % 3) as u32 * alight);
    let boarded = ((i % 4) as u32 * board).min(DEMO_CAPACITY - (onboard - alighted));
    (boarded, alighted)
}

pub fn settle_fault(s: &mut VehicleState, last: Option<DateTime<Utc>>, now: DateTime<Utc>) {
    if let Some(f) = &s.fault
        && matches!(
            f.request,
            FaultRequest::Delay { .. } | FaultRequest::Breakdown { .. }
        )
    {
        let from = last.unwrap_or(f.started_at).max(f.started_at);
        let to = now.min(f.expires_at);
        s.delay_ms = s
            .delay_ms
            .saturating_add(to.signed_duration_since(from).num_milliseconds().max(0));
    }
}
pub fn advance(
    s: &mut VehicleState,
    id: &str,
    last: Option<DateTime<Utc>>,
    now: DateTime<Utc>,
    candidate: Option<Journey>,
) -> Vec<TelemetryMessage> {
    settle_fault(s, last, now);
    let mut out = Vec::new();
    if s.fault.as_ref().is_some_and(|f| f.expires_at <= now) {
        if s.fault
            .as_ref()
            .is_some_and(|f| matches!(f.request, FaultRequest::Breakdown { .. }))
        {
            out.push(TelemetryMessage::Status(VehicleStatusReport {
                vehicle_id: id.into(),
                status: if s.journey.is_some() {
                    VehicleStatus::InService
                } else {
                    VehicleStatus::OutOfService
                },
                recorded_at: now,
                sequence: 0,
            }));
        }
        s.fault = None;
    }
    if s.journey.is_none() {
        if s.active_fault(now).is_some_and(|f| {
            matches!(
                f.request,
                FaultRequest::Delay { .. } | FaultRequest::Breakdown { .. }
            )
        }) {
            return out;
        }
        let Some(run) = candidate else {
            return out;
        };
        s.journey = Some(run);
        s.next_stop = 0;
        s.arrived_at_next_stop = false;
        s.onboard = 0;
        s.delay_ms = 0;
        out.push(TelemetryMessage::Status(VehicleStatusReport {
            vehicle_id: id.into(),
            status: VehicleStatus::InService,
            recorded_at: now,
            sequence: 0,
        }));
    }
    let j = s.journey.as_ref().expect("assigned");
    let trip_id = &j.trip.dated_trip_id;
    let delay = chrono::Duration::milliseconds(s.delay_ms);
    let effective = now - delay;
    while let Some(stop) = j.trip.stop_times.get(s.next_stop) {
        if !s.arrived_at_next_stop {
            let arrival = stop_arrival(stop);
            if arrival > effective {
                break;
            }
            out.push(TelemetryMessage::Stop(StopEvent {
                vehicle_id: id.into(),
                trip_id: trip_id.clone(),
                stop_id: stop.stop_id.clone(),
                event: StopEventKind::Arrival,
                recorded_at: arrival + delay,
                sequence: 0,
            }));
            s.arrived_at_next_stop = true;
        }
        if stop.expected_at > effective {
            break;
        }
        let departure = stop.expected_at + delay;
        let (boarded, alighted) = door_counts(s.next_stop, j.trip.stop_times.len(), s.onboard);
        s.onboard = s.onboard - alighted + boarded;
        out.push(TelemetryMessage::PassengerCount(PassengerCount {
            vehicle_id: id.into(),
            trip_id: trip_id.clone(),
            stop_id: stop.stop_id.clone(),
            boarded,
            alighted,
            recorded_at: departure,
            sequence: 0,
        }));
        out.push(TelemetryMessage::Stop(StopEvent {
            vehicle_id: id.into(),
            trip_id: trip_id.clone(),
            stop_id: stop.stop_id.clone(),
            event: StopEventKind::Departure,
            recorded_at: departure,
            sequence: 0,
        }));
        s.next_stop += 1;
        s.arrived_at_next_stop = false;
    }
    let n = s.next_stop.min(j.distances.len() - 1);
    let d = if s.arrived_at_next_stop || n == 0 || s.next_stop == j.trip.stop_times.len() {
        j.distances[n]
    } else {
        let a = &j.trip.stop_times[n - 1];
        let b = &j.trip.stop_times[n];
        let b_arrival = stop_arrival(b);
        let span = b_arrival
            .signed_duration_since(a.expected_at)
            .num_milliseconds();
        let t = if span > 0 {
            effective
                .signed_duration_since(a.expected_at)
                .num_milliseconds() as f64
                / span as f64
        } else {
            1.0
        };
        j.distances[n - 1] + (j.distances[n] - j.distances[n - 1]) * t.clamp(0.0, 1.0)
    };
    // Journey geometry was validated before assignment and is stored with it for recovery.
    let geometry = Geometry::new(j.variant.shape.clone()).expect("validated journey geometry");
    let [lon, lat] = geometry.position(d);
    s.lat = Some(lat);
    s.lon = Some(lon);
    s.recorded_at = Some(now);
    out.push(TelemetryMessage::Position(PositionReport {
        vehicle_id: id.into(),
        trip_id: Some(trip_id.clone()),
        lat,
        lon,
        recorded_at: now,
        sequence: 0,
    }));
    if s.next_stop == j.trip.stop_times.len() {
        s.journey = None;
        s.arrived_at_next_stop = false;
        out.push(TelemetryMessage::Status(VehicleStatusReport {
            vehicle_id: id.into(),
            status: VehicleStatus::OutOfService,
            recorded_at: now,
            sequence: 0,
        }));
    }
    out
}
