//! NET-004: every invalid snapshot is refused, and each problem says what failed, why and how
//! to fix it, without needing knowledge of the code (SC-002).

mod common;

use common::network::{mini_snapshot, mini_without_timetables};
use core_api::network::{
    snapshot::{self, Line, Snapshot},
    validate::{Problem, validate},
};

fn assert_readable(problem: &Problem) {
    for text in [&problem.failed, &problem.why, &problem.how_to_fix] {
        assert!(!text.trim().is_empty(), "{problem:?}");
        for code in [".rs", "::", "fn ", "unwrap"] {
            assert!(!text.contains(code), "{text}");
        }
    }
}

/// Mutates a valid snapshot and asserts that it is refused, naming `item`.
fn refused(mutate: impl FnOnce(&mut Snapshot), item: &str) -> Vec<Problem> {
    let mut snapshot = mini_snapshot();
    mutate(&mut snapshot);
    let problems = validate(&snapshot);
    assert!(
        problems.iter().any(|p| p.failed.contains(item)),
        "no problem names {item}: {problems:?}"
    );
    problems.iter().for_each(assert_readable);
    problems
}

fn hub_position(snapshot: &mut Snapshot) -> &mut core_api::network::snapshot::VariantStop {
    snapshot.variants[0]
        .stops
        .iter_mut()
        .find(|s| s.stop_id == "hub")
        .unwrap()
}

#[test]
fn a_valid_snapshot_has_no_problems() {
    assert_eq!(validate(&mini_snapshot()), vec![]);
}

#[test]
fn an_empty_timetable_list_is_valid() {
    assert_eq!(validate(&mini_without_timetables()), vec![]);
}

#[test]
fn an_unsupported_schema_version_is_refused() {
    refused(|s| s.schema_version = 1, "schema version");
}

#[test]
fn a_missing_line_is_refused() {
    refused(|s| s.lines.retain(|l| l.id != "U3"), "U3");
}

#[test]
fn an_extra_line_is_refused() {
    refused(
        |s| {
            s.lines.push(Line {
                id: "X9".into(),
                code: "X9".into(),
                name: "Extra".into(),
                color: "#000000".into(),
            })
        },
        "X9",
    );
}

#[test]
fn a_variant_with_one_stop_is_refused() {
    refused(|s| s.variants[0].stops.truncate(1), "S1-out");
}

#[test]
fn positions_cannot_have_gaps_because_they_are_implicit() {
    let mut value = serde_json::to_value(mini_snapshot()).unwrap();
    value["variants"][0]["stops"][0]["position"] = 7.into();
    assert!(snapshot::parse(value.to_string().as_bytes()).is_err());
}

#[test]
fn a_coordinate_out_of_range_is_refused() {
    refused(|s| s.stops[0].lat = Some(91.0), "hub");
}

#[test]
fn a_coordinate_outside_the_area_is_refused() {
    refused(|s| s.stops[0].lat = Some(41.0), "hub");
}

#[test]
fn a_stop_beyond_tolerance_of_its_shape_is_refused() {
    let problems = refused(|s| hub_position(s).lon = Some(-8.34), "hub");
    assert!(problems.iter().any(|p| p.failed.contains("S1-out")));
}

#[test]
fn stops_out_of_order_along_the_shape_are_refused() {
    refused(|s| s.variants[0].stops.swap(0, 1), "S1-out");
}

#[test]
fn a_variant_stop_with_no_position_is_refused() {
    refused(
        |s| {
            let stop = hub_position(s);
            stop.lat = None;
            stop.lon = None;
            stop.relation = None;
        },
        "hub",
    );
}

#[test]
fn a_stop_with_no_coordinate_is_refused() {
    refused(
        |s| {
            s.stops[0].lat = None;
            s.stops[0].lon = None;
        },
        "hub",
    );
}

#[test]
fn a_variant_with_an_empty_shape_is_refused_once() {
    let problems = refused(|s| s.variants[0].shape.clear(), "S1-out");
    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[test]
fn a_shape_of_one_point_is_refused() {
    refused(|s| s.variants[0].shape.truncate(1), "S1-out");
}

#[test]
fn a_trip_on_an_unknown_variant_is_refused() {
    refused(
        |s| s.timetables[0].trips[0].variant_id = "nowhere".into(),
        "nowhere",
    );
}

#[test]
fn a_trip_with_the_wrong_number_of_times_is_refused() {
    let id = mini_snapshot().timetables[0].trips[0].id.clone();
    refused(
        |s| s.timetables[0].trips[0].times.pop().map(|_| ()).unwrap(),
        &id,
    );
}

#[test]
fn decreasing_times_are_refused() {
    let id = mini_snapshot().timetables[0].trips[0].id.clone();
    refused(|s| s.timetables[0].trips[0].times[1] = 1, &id);
}

#[test]
fn a_time_out_of_range_is_refused() {
    let id = mini_snapshot().timetables[0].trips[0].id.clone();
    refused(|s| s.timetables[0].trips[0].times[2] = 129_601, &id);
}

#[test]
fn a_timetable_with_an_unknown_source_is_refused() {
    refused(
        |s| s.timetables[0].source_id = "unknown-source".into(),
        "unknown-source",
    );
}

#[test]
fn a_timetable_with_no_valid_from_is_refused() {
    refused(|s| s.timetables[0].valid_from = None, "S1.wd.official");
}

#[test]
fn a_source_missing_any_required_field_is_refused() {
    refused(|s| s.sources[0].source.clear(), "osm-network");
    refused(|s| s.sources[0].retrieved_on = None, "osm-network");
    refused(|s| s.sources[0].licence.clear(), "osm-network");
    refused(|s| s.sources[0].prepared_by.clear(), "osm-network");
}

#[test]
fn a_derived_source_with_no_method_is_refused() {
    refused(
        |s| {
            s.timetables[0].kind = "derived".into();
            s.sources[1].method = None;
        },
        "netex-metro-mondego",
    );
}

#[test]
fn a_duplicate_identifier_is_refused() {
    refused(
        |s| {
            let copy = s.stops[0].clone();
            s.stops.push(copy);
        },
        "hub",
    );
}

#[test]
fn several_problems_are_reported_together() {
    let problems = refused(
        |s| {
            s.schema_version = 1;
            s.stops[0].lat = Some(91.0);
        },
        "hub",
    );
    assert!(problems.iter().any(|p| p.failed.contains("schema version")));
}

// 001b NET-032, SC-012. The first trip of the mini snapshot is `S1-out.wd.1`, over `s1-a`, `hub`
// and `s1-b`, with departures 28800, 29100 and 29400.

/// Mutates the first trip and asserts one problem names the trip, the stop and its position.
fn refused_at(mutate: impl FnOnce(&mut snapshot::PlannedTrip), stop: &str, position: usize) {
    let problems = refused(|s| mutate(&mut s.timetables[0].trips[0]), "S1-out.wd.1");
    assert!(
        problems.iter().any(|p| p.failed.contains("S1-out.wd.1")
            && p.failed.contains(stop)
            && p.failed.contains(&format!("position {position}"))),
        "no problem names the trip, {stop} and position {position}: {problems:?}"
    );
}

#[test]
fn arrivals_with_a_value_missing_are_refused() {
    refused(
        |s| {
            s.timetables[0].trips[0].arrivals.pop();
        },
        "S1-out.wd.1",
    );
}

#[test]
fn an_arrival_outside_the_range_is_refused() {
    refused_at(|t| t.arrivals[0] = Some(-1), "s1-a", 1);
    refused_at(|t| t.arrivals[2] = Some(129_601), "s1-b", 3);
}

#[test]
fn an_arrival_after_its_departure_is_refused() {
    refused_at(|t| t.arrivals[1] = Some(29_101), "hub", 2);
}

#[test]
fn an_arrival_before_the_previous_departure_is_refused() {
    refused_at(|t| t.arrivals[1] = Some(28_700), "hub", 2);
}

#[test]
fn departures_that_decrease_name_the_stop() {
    refused_at(
        |t| {
            t.times[2] = 29_000;
            t.arrivals[2] = Some(29_000);
        },
        "s1-b",
        3,
    );
}

#[test]
fn an_unknown_arrival_is_skipped() {
    let mut snapshot = mini_snapshot();
    snapshot.timetables[0].trips[0].arrivals[0] = None;
    snapshot.timetables[0].trips[0].arrivals[1] = Some(29_000);
    assert_eq!(validate(&snapshot), vec![]);
}

#[test]
fn arrival_problems_of_several_trips_are_reported_together() {
    let problems = refused(
        |s| {
            s.timetables[0].trips[0].arrivals[1] = Some(29_101);
            s.timetables[0].trips[1].arrivals.pop();
        },
        "S1-out.wd.1",
    );
    assert!(problems.iter().any(|p| p.failed.contains("S1-out.wd.2")));
}

// ---------------------------------------------------------------------------------------------
// 005 T035: the staff-edit rules flag skips the five-lines rule (NET-001, NET-004's "all five
// lines are present") and accepts a staff-entered stop position without an OpenStreetMap
// relation; every other check still applies (research R11, Clarifications 2026-11-29, owner
// decision 2026-11-30).

use core_api::network::validate::{Rules, validate_with};

const STAFF: Rules = Rules { staff_edit: true };

fn sixth_line(snapshot: &mut Snapshot) {
    snapshot.lines.push(Line {
        id: "L6".into(),
        code: "L6".into(),
        name: "Linha 6".into(),
        color: "#123456".into(),
    });
}

#[test]
fn a_sixth_line_passes_staff_rules_and_fails_snapshot_rules() {
    let mut snapshot = mini_snapshot();
    sixth_line(&mut snapshot);
    assert_eq!(validate_with(&snapshot, STAFF), Vec::<Problem>::new());
    assert!(validate(&snapshot).iter().any(|p| p.failed.contains("L6")));
    assert_eq!(
        validate(&snapshot),
        validate_with(&snapshot, Rules::default())
    );
}

#[test]
fn a_missing_one_of_the_five_lines_passes_staff_rules_only() {
    let mut snapshot = mini_without_timetables();
    snapshot.variants.retain(|v| v.line_id != "U3");
    snapshot.lines.retain(|l| l.id != "U3");
    assert_eq!(validate_with(&snapshot, STAFF), Vec::<Problem>::new());
    assert!(validate(&snapshot).iter().any(|p| p.failed.contains("U3")));
}

#[test]
fn a_position_without_a_relation_passes_staff_rules_only_when_it_has_coordinates() {
    let mut snapshot = mini_without_timetables();
    hub_position(&mut snapshot).relation = None;
    assert_eq!(validate_with(&snapshot, STAFF), Vec::<Problem>::new());
    assert!(validate(&snapshot).iter().any(|p| p.failed.contains("hub")));
    hub_position(&mut snapshot).lat = None;
    assert!(
        validate_with(&snapshot, STAFF)
            .iter()
            .any(|p| p.failed.contains("hub"))
    );
}

#[test]
fn every_other_check_still_applies_under_staff_rules() {
    type Mutation = fn(&mut Snapshot);
    let cases: [(Mutation, &str); 8] = [
        (|s| s.stops[1].lat = Some(41.5), "s1-a"),
        (|s| s.variants[0].line_id = "X9".into(), "X9"),
        (|s| s.variants[0].stops.truncate(1), "S1-out"),
        (|s| hub_position(s).lon = Some(-8.36), "hub"),
        (|s| s.timetables[0].trips[0].times[1] = 0, "S1-out.wd.1"),
        (
            |s| s.timetables[0].trips[0].arrivals[1] = Some(s.timetables[0].trips[0].times[1] + 1),
            "S1-out.wd.1",
        ),
        (
            |s| s.timetables[0].trips[0].times[2] = 129_601,
            "S1-out.wd.1",
        ),
        (
            |s| s.timetables[1].trips[0].id = s.timetables[0].trips[0].id.clone(),
            "S1-out.wd.1",
        ),
    ];
    for (mutate, item) in cases {
        let mut snapshot = mini_snapshot();
        sixth_line(&mut snapshot);
        mutate(&mut snapshot);
        let problems = validate_with(&snapshot, STAFF);
        assert!(
            problems.iter().any(|p| p.failed.contains(item)),
            "{item}: {problems:?}"
        );
    }
}
