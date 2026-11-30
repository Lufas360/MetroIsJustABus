//! A small valid snapshot for the database-backed tests, and the producer-side contract check.

use core_api::network::snapshot::{
    GapRecord, Line, PlannedTrip, RouteVariant, SCHEMA_VERSION, Snapshot, SourceRecord, Stop,
    Timetable, VariantStop,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;

pub const LINES: [&str; 5] = ["S1", "S2", "U1", "U2", "U3"];
pub const DAY_TYPES: [(&str, &str, i32); 3] = [
    ("working_day", "wd", 0),
    ("saturday", "sa", 600),
    ("sunday_holiday", "sh", 1200),
];

const HUB: (f64, f64) = (40.15, -8.35);

fn lon_of(index: usize) -> f64 {
    -8.42 + 0.01 * index as f64
}

fn source(id: &str, method: Option<&str>) -> SourceRecord {
    SourceRecord {
        id: id.to_owned(),
        title: format!("Title of {id}"),
        source: format!("Source of {id}"),
        url: None,
        checksum: None,
        retrieved_on: Some("2026-11-09".parse().unwrap()),
        licence: "not stated".to_owned(),
        attribution: Some(format!("Attribution of {id}")),
        prepared_by: "Test".to_owned(),
        method: method.map(str::to_owned),
    }
}

fn variant_stop(stop_id: &str, position: (f64, f64)) -> VariantStop {
    VariantStop {
        stop_id: stop_id.to_owned(),
        lat: Some(position.0),
        lon: Some(position.1),
        relation: Some(1),
    }
}

fn variant(
    id: String,
    line: &str,
    direction: &str,
    stops: Vec<(String, (f64, f64))>,
) -> RouteVariant {
    RouteVariant {
        id,
        line_id: line.to_owned(),
        direction: direction.to_owned(),
        shape: stops.iter().map(|(_, (lat, lon))| [*lon, *lat]).collect(),
        stops: stops
            .iter()
            .map(|(stop_id, position)| variant_stop(stop_id, *position))
            .collect(),
    }
}

fn trip(id: String, variant_id: String, start: i32) -> PlannedTrip {
    PlannedTrip {
        id,
        variant_id,
        source_ref: Some("1".to_owned()),
        times: vec![start, start + 300, start + 600],
        arrivals: vec![Some(start), Some(start + 300), Some(start + 600)],
    }
}

/// Replaces a trip's departures, with arrivals equal to them as in the real export (001b).
pub fn set_times(trip: &mut PlannedTrip, times: Vec<i32>) {
    trip.arrivals = times.iter().copied().map(Some).collect();
    trip.times = times;
}

/// Five lines, each with one variant per direction through a shared stop, `hub`.
pub fn mini_without_timetables() -> Snapshot {
    let mut stops = vec![Stop {
        id: "hub".to_owned(),
        name: "Hub".to_owned(),
        lat: Some(HUB.0),
        lon: Some(HUB.1),
    }];
    let mut lines = Vec::new();
    let mut variants = Vec::new();
    for (index, line) in LINES.iter().enumerate() {
        lines.push(Line {
            id: (*line).to_owned(),
            code: (*line).to_owned(),
            name: format!("Line {line}"),
            color: format!("#00000{index}"),
        });
        let start = (line.to_lowercase() + "-a", (40.10, lon_of(index)));
        let end = (line.to_lowercase() + "-b", (40.20, lon_of(index)));
        for (id, position) in [&start, &end] {
            stops.push(Stop {
                id: id.clone(),
                name: format!("Stop {id}"),
                lat: Some(position.0),
                lon: Some(position.1),
            });
        }
        let hub = ("hub".to_owned(), HUB);
        variants.push(variant(
            format!("{line}-out"),
            line,
            "outbound",
            vec![start.clone(), hub.clone(), end.clone()],
        ));
        variants.push(variant(
            format!("{line}-in"),
            line,
            "inbound",
            vec![end, hub, start],
        ));
    }
    Snapshot {
        schema_version: SCHEMA_VERSION,
        snapshot_date: "2026-11-09".parse().unwrap(),
        area: contracts::network::Area {
            min_lat: 40.0,
            max_lat: 40.3,
            min_lon: -8.5,
            max_lon: -8.3,
        },
        shape_tolerance_m: 10,
        sources: vec![
            source("osm-network", Some("Representative coordinate")),
            source("netex-metro-mondego", None),
        ],
        gaps: vec![GapRecord {
            id: "stop:example".to_owned(),
            subject: "stop:example".to_owned(),
            description: "Missing".to_owned(),
            handling: "Recorded".to_owned(),
            source_id: "netex-metro-mondego".to_owned(),
        }],
        lines,
        stops,
        variants,
        timetables: Vec::new(),
    }
}

/// `mini_without_timetables` with an official timetable per line and day type. Each day type
/// starts at a different time, so tests can tell them apart.
pub fn mini_snapshot() -> Snapshot {
    let mut snapshot = mini_without_timetables();
    for line in LINES {
        for (day_type, code, offset) in DAY_TYPES {
            snapshot.timetables.push(Timetable {
                id: format!("{line}.{code}.official"),
                line_id: line.to_owned(),
                day_type: day_type.to_owned(),
                kind: "official".to_owned(),
                valid_from: Some("2026-09-10".parse().unwrap()),
                source_id: "netex-metro-mondego".to_owned(),
                trips: vec![
                    trip(
                        format!("{line}-out.{code}.1"),
                        format!("{line}-out"),
                        28800 + offset,
                    ),
                    trip(
                        format!("{line}-out.{code}.2"),
                        format!("{line}-out"),
                        32400 + offset,
                    ),
                    trip(
                        format!("{line}-in.{code}.3"),
                        format!("{line}-in"),
                        36000 + offset,
                    ),
                ],
            });
        }
    }
    snapshot
}

/// `mini_without_timetables` plus a stop and a variant the next snapshot can drop.
pub fn with_extra_variant() -> Snapshot {
    let mut snapshot = mini_without_timetables();
    snapshot.stops.push(Stop {
        id: "extra".into(),
        name: "Extra".into(),
        lat: Some(40.12),
        lon: Some(-8.42),
    });
    snapshot.variants.push(RouteVariant {
        id: "S1-extra".into(),
        line_id: "S1".into(),
        direction: "outbound".into(),
        shape: vec![[-8.42, 40.10], [-8.42, 40.12]],
        stops: vec![
            VariantStop {
                stop_id: "s1-a".into(),
                lat: Some(40.10),
                lon: Some(-8.42),
                relation: Some(1),
            },
            VariantStop {
                stop_id: "extra".into(),
                lat: Some(40.12),
                lon: Some(-8.42),
                relation: Some(1),
            },
        ],
    });
    snapshot
}

pub fn bytes(snapshot: &Snapshot) -> Vec<u8> {
    serde_json::to_vec(snapshot).expect("a snapshot serializes")
}

/// Producer side of constitution III: the real body is exactly the contract type `T`, so a
/// missing or extra field fails.
pub fn assert_contract<T: Serialize + DeserializeOwned>(body: &Value) {
    let parsed: T = serde_json::from_value(body.clone()).expect("the body matches the contract");
    assert_eq!(&serde_json::to_value(parsed).unwrap(), body);
}
