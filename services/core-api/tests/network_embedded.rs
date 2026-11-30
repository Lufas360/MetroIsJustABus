//! The CI gate for an invalid snapshot (R2, R8): the file built into core-api is validated here,
//! and a failure prints what failed, why and how to fix it.

use std::collections::HashSet;

use core_api::network::{EMBEDDED, snapshot, validate::validate};

fn embedded() -> snapshot::Snapshot {
    let snapshot = snapshot::parse(EMBEDDED).expect("the embedded snapshot follows the format");
    let problems = validate(&snapshot);
    assert!(
        problems.is_empty(),
        "the embedded snapshot is invalid:\n{}",
        problems
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("\n")
    );
    snapshot
}

#[test]
fn the_embedded_snapshot_is_valid_and_has_the_real_network() {
    let snapshot = embedded();
    assert_eq!(snapshot.lines.len(), 5);
    assert_eq!(snapshot.variants.len(), 18);
    assert_eq!(snapshot.stops.len(), 36);
    let count = |line: &str| {
        snapshot
            .variants
            .iter()
            .filter(|v| v.line_id == line)
            .count()
    };
    assert_eq!(["S1", "S2", "U1", "U2", "U3"].map(count), [6, 6, 2, 2, 2]);
}

#[test]
fn alto_de_sao_joao_is_not_a_stop_and_each_stop_has_one_coordinate() {
    let snapshot = embedded();
    let ids: HashSet<&str> = snapshot.stops.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids.len(), snapshot.stops.len());
    assert!(!ids.contains("alto-de-sao-joao"));
    assert!(
        snapshot
            .stops
            .iter()
            .all(|s| s.lat.is_some() && s.lon.is_some())
    );
}

#[test]
fn solum_on_u1_inbound_borrows_its_position_from_another_relation() {
    let snapshot = embedded();
    let variant = snapshot
        .variants
        .iter()
        .find(|v| v.id == "U1-vale-das-flores-coimbra-b")
        .unwrap();
    let solum = variant.stops.iter().find(|s| s.stop_id == "solum").unwrap();
    assert_ne!(solum.relation, Some(19653947));
    assert!(solum.relation.is_some());
}

#[test]
fn the_official_timetable_is_complete() {
    let snapshot = embedded();
    let official: Vec<_> = snapshot
        .timetables
        .iter()
        .filter(|t| t.kind == "official")
        .collect();
    assert_eq!(official.len(), 15);
    assert_eq!(official.iter().map(|t| t.trips.len()).sum::<usize>(), 979);
    assert!(
        official
            .iter()
            .all(|t| t.valid_from == Some("2026-09-10".parse().unwrap()))
    );
}

#[test]
fn no_trip_has_a_time_for_alto_de_sao_joao() {
    let snapshot = embedded();
    assert!(
        snapshot
            .variants
            .iter()
            .all(|v| v.stops.iter().all(|s| s.stop_id != "alto-de-sao-joao"))
    );
}

#[test]
fn every_source_record_is_complete_and_attributed() {
    let snapshot = embedded();
    let attributions: Vec<String> = snapshot
        .sources
        .iter()
        .filter_map(|s| s.attribution.clone())
        .collect();
    assert!(attributions.iter().any(|a| a.contains("OpenStreetMap")));
    assert!(attributions.iter().any(|a| a.contains("AGIT")));
    let osm = snapshot
        .sources
        .iter()
        .find(|s| s.id == "osm-network")
        .unwrap();
    assert!(osm.method.as_deref().unwrap().contains("line mapping"));
    assert!(snapshot.sources.iter().all(|s| s.retrieved_on.is_some()));
}

#[test]
fn the_source_record_keeps_its_gaps_and_limits() {
    let snapshot = embedded();
    assert!(
        snapshot
            .gaps
            .iter()
            .any(|g| g.subject == "stop:alto-de-sao-joao")
    );
    let urban = snapshot
        .sources
        .iter()
        .find(|s| s.id == "pdf-urban")
        .unwrap();
    assert!(
        urban
            .method
            .as_deref()
            .unwrap()
            .contains("Only the first and last trips")
    );
    assert_eq!(urban.licence, "not stated");
}

/// Whether a 10-minute window, sliding by 60 s over the service period, has no trip under way.
fn has_empty_window(trips: &[&snapshot::PlannedTrip]) -> bool {
    let spans: Vec<(i32, i32)> = trips
        .iter()
        .map(|t| (t.times[0], t.times[t.times.len() - 1]))
        .collect();
    let start = spans.iter().map(|s| s.0).min().unwrap();
    let end = spans.iter().map(|s| s.1).max().unwrap();
    (start..=end - 600)
        .step_by(60)
        .any(|window| !spans.iter().any(|(a, b)| *a < window + 600 && *b > window))
}

#[test]
fn the_derived_timetable_is_dense_and_larger_than_the_official_one() {
    let snapshot = embedded();
    let derived: Vec<_> = snapshot
        .timetables
        .iter()
        .filter(|t| t.kind == "derived")
        .collect();
    assert_eq!(derived.len(), 15);
    for table in derived {
        let trips: Vec<_> = table.trips.iter().collect();
        assert!(
            !has_empty_window(&trips),
            "{} has an empty window",
            table.id
        );
        let official = snapshot
            .timetables
            .iter()
            .find(|t| {
                t.kind == "official" && t.line_id == table.line_id && t.day_type == table.day_type
            })
            .unwrap();
        assert!(table.trips.len() > official.trips.len(), "{}", table.id);
    }
}

/// 001b SC-010: the current export publishes every arrival equal to its departure, so every stop
/// time of the embedded snapshot, official and derived, has a known arrival equal to it.
#[test]
fn every_embedded_arrival_is_known_and_equal_to_its_departure() {
    let snapshot = embedded();
    let mut trips = [0, 0];
    for table in &snapshot.timetables {
        trips[usize::from(table.kind == "derived")] += table.trips.len();
        for trip in &table.trips {
            let departures: Vec<Option<i32>> = trip.times.iter().copied().map(Some).collect();
            assert_eq!(trip.arrivals, departures, "trip {}", trip.id);
        }
    }
    assert_eq!(trips, [979, 2842]);
}
