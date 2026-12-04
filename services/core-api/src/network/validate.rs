//! NET-004: the only implementation of the snapshot rules (R2). Each problem says what failed,
//! why and how to fix it, for a person who does not know the code.

use std::{
    collections::{HashMap, HashSet},
    fmt,
};

use contracts::network::Area;

use super::snapshot::{PlannedTrip, RouteVariant, SCHEMA_VERSION, Snapshot};

const REQUIRED_LINES: [&str; 5] = ["S1", "S2", "U1", "U2", "U3"];
const MAX_ELAPSED_SECONDS: i32 = 129_600;
const REBUILD: &str = "Correct the input named here and rebuild the snapshot with the network tool";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub failed: String,
    pub why: String,
    pub how_to_fix: String,
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "FAILED: {} WHY: {} HOW TO FIX: {}",
            self.failed, self.why, self.how_to_fix
        )
    }
}

fn problem(failed: String, why: &str, how_to_fix: &str) -> Problem {
    Problem {
        failed,
        why: why.to_owned(),
        how_to_fix: how_to_fix.to_owned(),
    }
}

/// Which rules apply. The default is a snapshot load's rules.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Rules {
    /// A staff edit (005 research R11): NET-001 and "all five lines are present" are not applied
    /// (Clarifications 2026-11-29), and a stop position entered by staff, which has coordinates
    /// but no OpenStreetMap relation, is accepted (owner decision 2026-11-30). Every other check
    /// applies.
    pub staff_edit: bool,
}

/// Every problem of the snapshot; empty means it may be loaded.
pub fn validate(snapshot: &Snapshot) -> Vec<Problem> {
    validate_with(snapshot, Rules::default())
}

/// Every problem of the network under `rules`; empty means it may be stored.
pub fn validate_with(snapshot: &Snapshot, rules: Rules) -> Vec<Problem> {
    let mut problems = Vec::new();
    if snapshot.schema_version != SCHEMA_VERSION {
        problems.push(problem(
            format!(
                "The snapshot has schema version {}, and only version {SCHEMA_VERSION} is supported.",
                snapshot.schema_version
            ),
            "The service cannot be sure of the meaning of a format it does not know.",
            "Rebuild the snapshot with the network tool of this version of the project.",
        ));
    }
    check_duplicates(snapshot, &mut problems);
    if !rules.staff_edit {
        check_lines(snapshot, &mut problems);
    }
    check_sources(snapshot, &mut problems);
    check_stops(snapshot, &mut problems);
    let variants: HashMap<&str, &RouteVariant> = snapshot
        .variants
        .iter()
        .map(|v| (v.id.as_str(), v))
        .collect();
    for variant in &snapshot.variants {
        check_variant(snapshot, variant, rules, &mut problems);
    }
    check_timetables(snapshot, &variants, &mut problems);
    problems
}

fn check_duplicates(snapshot: &Snapshot, problems: &mut Vec<Problem>) {
    let mut report = |kind: &str, ids: Vec<&str>| {
        let mut seen = HashSet::new();
        for id in ids {
            if !seen.insert(id) {
                problems.push(problem(
                    format!("The {kind} identifier {id} appears more than once."),
                    "Each item needs its own identifier, or consumers would get the wrong one.",
                    REBUILD,
                ));
            }
        }
    };
    report(
        "line",
        snapshot.lines.iter().map(|l| l.id.as_str()).collect(),
    );
    report(
        "stop",
        snapshot.stops.iter().map(|s| s.id.as_str()).collect(),
    );
    report(
        "variant",
        snapshot.variants.iter().map(|v| v.id.as_str()).collect(),
    );
    report(
        "source",
        snapshot.sources.iter().map(|s| s.id.as_str()).collect(),
    );
    report("gap", snapshot.gaps.iter().map(|g| g.id.as_str()).collect());
    report(
        "timetable",
        snapshot.timetables.iter().map(|t| t.id.as_str()).collect(),
    );
    report(
        "trip",
        snapshot
            .timetables
            .iter()
            .flat_map(|t| t.trips.iter().map(|trip| trip.id.as_str()))
            .collect(),
    );
}

fn check_lines(snapshot: &Snapshot, problems: &mut Vec<Problem>) {
    let present: HashSet<&str> = snapshot.lines.iter().map(|l| l.id.as_str()).collect();
    for line in REQUIRED_LINES {
        if !present.contains(line) {
            problems.push(problem(
                format!("Line {line} is missing from the snapshot."),
                "The network has exactly the lines S1, S2, U1, U2 and U3.",
                "Check that the NeTEx file lists the line and rebuild the snapshot with the network tool.",
            ));
        }
    }
    for line in &snapshot.lines {
        if !REQUIRED_LINES.contains(&line.id.as_str()) {
            problems.push(problem(
                format!("Line {} is not one of the lines of the network.", line.id),
                "The network has exactly the lines S1, S2, U1, U2 and U3.",
                "Remove the line from the inputs and rebuild the snapshot with the network tool.",
            ));
        }
    }
}

fn check_sources(snapshot: &Snapshot, problems: &mut Vec<Problem>) {
    const WHY: &str = "Every dataset must be traceable to its source, date, licence and author.";
    const FIX: &str = "Fill in that field for this source in data/network/build-config.json and rebuild the snapshot with the network tool.";
    for source in &snapshot.sources {
        for (field, missing) in [
            ("source", source.source.trim().is_empty()),
            ("retrieval date", source.retrieved_on.is_none()),
            ("licence", source.licence.trim().is_empty()),
            ("author", source.prepared_by.trim().is_empty()),
        ] {
            if missing {
                problems.push(problem(
                    format!("Source record {} has no {field}.", source.id),
                    WHY,
                    FIX,
                ));
            }
        }
    }
    let sources: HashSet<&str> = snapshot.sources.iter().map(|s| s.id.as_str()).collect();
    for gap in &snapshot.gaps {
        if !sources.contains(gap.source_id.as_str()) {
            problems.push(problem(
                format!("Gap {} names the unknown source {}.", gap.id, gap.source_id),
                WHY,
                FIX,
            ));
        }
    }
}

fn outside(area: &Area, lat: f64, lon: f64) -> Option<&'static str> {
    if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) {
        Some("is not a valid coordinate")
    } else if lat < area.min_lat || lat > area.max_lat || lon < area.min_lon || lon > area.max_lon {
        Some("is outside the declared area")
    } else {
        None
    }
}

const COORDINATE_WHY: &str = "Positions must be real places inside the area of the network.";
const COORDINATE_FIX: &str = "Correct the coordinate in OpenStreetMap, or the area in data/network/build-config.json, and rebuild the snapshot with the network tool.";

fn check_stops(snapshot: &Snapshot, problems: &mut Vec<Problem>) {
    for stop in &snapshot.stops {
        match (stop.lat, stop.lon) {
            (Some(lat), Some(lon)) => {
                if let Some(reason) = outside(&snapshot.area, lat, lon) {
                    problems.push(problem(
                        format!("The position ({lat}, {lon}) of stop {} {reason}.", stop.id),
                        COORDINATE_WHY,
                        COORDINATE_FIX,
                    ));
                }
            }
            _ => problems.push(problem(
                format!("Stop {} has no coordinate.", stop.id),
                "No coordinate may be made up, and a stop with none cannot be shown.",
                "Add the stop to an OpenStreetMap relation of its line and rebuild the snapshot with the network tool.",
            )),
        }
    }
}

/// Metres on an equirectangular projection at the latitude of Coimbra.
fn xy(lat: f64, lon: f64) -> (f64, f64) {
    (
        lon * 111_320.0 * 40.2_f64.to_radians().cos(),
        lat * 110_540.0,
    )
}

/// Distance in metres from a point to the shape, and how far along the shape it projects.
fn project(lat: f64, lon: f64, shape: &[[f64; 2]]) -> (f64, f64) {
    let (px, py) = xy(lat, lon);
    let mut best = (f64::INFINITY, 0.0);
    let mut along = 0.0;
    for pair in shape.windows(2) {
        let (ax, ay) = xy(pair[0][1], pair[0][0]);
        let (bx, by) = xy(pair[1][1], pair[1][0]);
        let (dx, dy) = (bx - ax, by - ay);
        let length = dx.hypot(dy);
        let t = if length == 0.0 {
            0.0
        } else {
            (((px - ax) * dx + (py - ay) * dy) / (length * length)).clamp(0.0, 1.0)
        };
        let distance = (px - ax - t * dx).hypot(py - ay - t * dy);
        if distance < best.0 - 1e-6 {
            best = (distance, along + t * length);
        }
        along += length;
    }
    best
}

fn check_variant(
    snapshot: &Snapshot,
    variant: &RouteVariant,
    rules: Rules,
    problems: &mut Vec<Problem>,
) {
    let lines: HashSet<&str> = snapshot.lines.iter().map(|l| l.id.as_str()).collect();
    let stops: HashSet<&str> = snapshot.stops.iter().map(|s| s.id.as_str()).collect();
    let id = &variant.id;
    if !lines.contains(variant.line_id.as_str()) {
        problems.push(problem(
            format!(
                "Variant {id} belongs to the unknown line {}.",
                variant.line_id
            ),
            "Every variant must belong to a line of the network.",
            REBUILD,
        ));
    }
    if variant.direction != "outbound" && variant.direction != "inbound" {
        problems.push(problem(
            format!("Variant {id} has the direction {:?}.", variant.direction),
            "A direction is outbound or inbound.",
            "Check the direction of this route in the NeTEx file and rebuild the snapshot with the network tool.",
        ));
    }
    if variant.stops.len() < 2 {
        problems.push(problem(
            format!("Variant {id} has {} stop(s).", variant.stops.len()),
            "A variant needs at least two stops.",
            "Check the stop list of this route in the NeTEx file and rebuild the snapshot with the network tool.",
        ));
    }
    for point in &variant.shape {
        if let Some(reason) = outside(&snapshot.area, point[1], point[0]) {
            problems.push(problem(
                format!(
                    "A shape point ({}, {}) of variant {id} {reason}.",
                    point[1], point[0]
                ),
                COORDINATE_WHY,
                COORDINATE_FIX,
            ));
        }
    }
    let has_shape = variant.shape.len() >= 2;
    if !has_shape {
        problems.push(problem(
            format!(
                "Variant {id} has a shape of {} point(s), and needs at least two.",
                variant.shape.len()
            ),
            "Stops are placed and buses are drawn along the route shape.",
            "Check the OpenStreetMap relation of this line and direction in data/network/build-config.json, and that its termini have positions, and rebuild the snapshot with the network tool.",
        ));
    }
    let tolerance = f64::from(snapshot.shape_tolerance_m);
    let mut previous: Option<(&str, f64)> = None;
    for stop in &variant.stops {
        let stop_id = &stop.stop_id;
        if !stops.contains(stop_id.as_str()) {
            problems.push(problem(
                format!("Variant {id} uses the unknown stop {stop_id}."),
                "Every stop of a variant must be a stop of the network.",
                REBUILD,
            ));
        }
        let traced = stop.relation.is_some() || rules.staff_edit;
        let (Some(lat), Some(lon), true) = (stop.lat, stop.lon, traced) else {
            problems.push(problem(
                format!("Stop {stop_id} has no position in variant {id}."),
                "No coordinate may be made up (NET-003).",
                "Add the stop to the OpenStreetMap relation of this variant, or of another relation of the same direction, and rebuild the snapshot with the network tool.",
            ));
            continue;
        };
        if let Some(reason) = outside(&snapshot.area, lat, lon) {
            problems.push(problem(
                format!("The position ({lat}, {lon}) of stop {stop_id} in variant {id} {reason}."),
                COORDINATE_WHY,
                COORDINATE_FIX,
            ));
            continue;
        }
        if !has_shape {
            continue;
        }
        let (distance, along) = project(lat, lon, &variant.shape);
        if distance > tolerance {
            problems.push(problem(
                format!(
                    "Stop {stop_id} is {distance:.0} m from the shape of variant {id}, and the limit is {tolerance:.0} m."
                ),
                "A stop far from its route would be drawn away from the line.",
                "Correct the stop position or the route in OpenStreetMap, or the tolerance in data/network/build-config.json, and rebuild the snapshot with the network tool.",
            ));
        }
        if let Some((before, before_along)) = previous
            && along <= before_along
        {
            problems.push(problem(
                format!("Stop {stop_id} comes before stop {before} along the shape of variant {id}, and the stop order says the opposite."),
                "Stops must occur along the shape in travel order.",
                "Check the stop order in the NeTEx file and the direction of the OpenStreetMap relation of this variant, and rebuild the snapshot with the network tool.",
            ));
        }
        previous = Some((stop_id, along));
    }
}

fn check_timetables(
    snapshot: &Snapshot,
    variants: &HashMap<&str, &RouteVariant>,
    problems: &mut Vec<Problem>,
) {
    let lines: HashSet<&str> = snapshot.lines.iter().map(|l| l.id.as_str()).collect();
    let sources: HashMap<&str, _> = snapshot
        .sources
        .iter()
        .map(|s| (s.id.as_str(), s))
        .collect();
    let mut combinations = HashSet::new();
    for table in &snapshot.timetables {
        let id = &table.id;
        if !lines.contains(table.line_id.as_str()) {
            problems.push(problem(
                format!(
                    "Timetable {id} belongs to the unknown line {}.",
                    table.line_id
                ),
                "Every timetable must belong to a line of the network.",
                REBUILD,
            ));
        }
        if !["working_day", "saturday", "sunday_holiday"].contains(&table.day_type.as_str()) {
            problems.push(problem(
                format!("Timetable {id} has the day type {:?}.", table.day_type),
                "A day type is working_day, saturday or sunday_holiday.",
                "Check service_day_type in data/network/build-config.json and rebuild the snapshot with the network tool.",
            ));
        }
        if !["official", "derived"].contains(&table.kind.as_str()) {
            problems.push(problem(
                format!("Timetable {id} has the kind {:?}.", table.kind),
                "A timetable is official or derived, so a derived one can always be labelled.",
                REBUILD,
            ));
        }
        if !combinations.insert((&table.line_id, &table.day_type, &table.kind)) {
            problems.push(problem(
                format!("Timetable {id} repeats a line, day type and kind."),
                "An environment serves exactly one timetable for each of these.",
                REBUILD,
            ));
        }
        if table.valid_from.is_none() {
            problems.push(problem(
                format!("Timetable {id} has no valid-from date."),
                "A date before it must be answered as having no timetable (NET-028).",
                "Set official_valid_from in data/network/build-config.json and rebuild the snapshot with the network tool.",
            ));
        }
        match sources.get(table.source_id.as_str()) {
            None => problems.push(problem(
                format!("Timetable {id} names the unknown source {}.", table.source_id),
                "Every timetable must be traceable to its source.",
                "Add that source to data/network/build-config.json and rebuild the snapshot with the network tool.",
            )),
            Some(source)
                if table.kind == "derived"
                    && source.method.as_deref().unwrap_or("").trim().is_empty() =>
            {
                problems.push(problem(
                    format!("Source record {} of the derived timetable {id} has no method.", source.id),
                    "A derived timetable must say how it was derived (NET-007).",
                    "Add the method to that source in data/network/build-config.json and rebuild the snapshot with the network tool.",
                ));
            }
            Some(_) => {}
        }
        for trip in &table.trips {
            let trip_id = &trip.id;
            let Some(variant) = variants.get(trip.variant_id.as_str()) else {
                problems.push(problem(
                    format!(
                        "Trip {trip_id} follows the unknown variant {}.",
                        trip.variant_id
                    ),
                    "Every trip must follow a variant of the network.",
                    REBUILD,
                ));
                continue;
            };
            if variant.line_id != table.line_id {
                problems.push(problem(
                    format!(
                        "Trip {trip_id} follows a variant of line {}, in a timetable of line {}.",
                        variant.line_id, table.line_id
                    ),
                    "A timetable holds the trips of one line.",
                    REBUILD,
                ));
            }
            if trip.times.len() != variant.stops.len() {
                problems.push(problem(
                    format!(
                        "Trip {trip_id} has {} time(s) for {} stop(s).",
                        trip.times.len(),
                        variant.stops.len()
                    ),
                    "A trip has one expected time at every stop it serves.",
                    "Check this trip in the NeTEx file and the PDF values, and rebuild the snapshot with the network tool.",
                ));
            }
            if trip
                .times
                .iter()
                .any(|t| !(0..=MAX_ELAPSED_SECONDS).contains(t))
            {
                problems.push(problem(
                    format!("Trip {trip_id} has a time outside 0 to {MAX_ELAPSED_SECONDS} seconds."),
                    "Times are counted from local midnight of the service date.",
                    "Check this trip in the NeTEx file and the PDF values, and rebuild the snapshot with the network tool.",
                ));
            }
            check_arrivals(trip, variant, problems);
        }
    }
}

const CHECK_TRIP: &str = "Check this trip in the NeTEx file and the PDF values, and rebuild the snapshot with the network tool.";

/// 001b NET-032, research R6: arrivals have one value per stop, are in range, and the sequence
/// arrival, departure, arrival, departure, ... never decreases, skipping unknown arrivals.
fn check_arrivals(trip: &PlannedTrip, variant: &RouteVariant, problems: &mut Vec<Problem>) {
    let trip_id = &trip.id;
    if trip.arrivals.len() != variant.stops.len() {
        problems.push(problem(
            format!(
                "Trip {trip_id} has {} arrival(s) for {} stop(s).",
                trip.arrivals.len(),
                variant.stops.len()
            ),
            "A trip has one arrival, known or unknown, at every stop it serves.",
            CHECK_TRIP,
        ));
    }
    if trip.times.len() != variant.stops.len() || trip.arrivals.len() != variant.stops.len() {
        return;
    }
    let stops = variant.stops.iter().enumerate();
    for ((index, stop), arrival) in stops.clone().zip(&trip.arrivals) {
        if let Some(arrival) = arrival
            && !(0..=MAX_ELAPSED_SECONDS).contains(arrival)
        {
            problems.push(problem(
                format!(
                    "Trip {trip_id} has an arrival outside 0 to {MAX_ELAPSED_SECONDS} seconds at stop {} (position {}).",
                    stop.stop_id,
                    index + 1
                ),
                "Times are counted from local midnight of the service date.",
                CHECK_TRIP,
            ));
        }
    }
    // The latest known time so far, and how to name it relative to the next time checked.
    let mut previous: Option<(i32, &str)> = None;
    for ((index, stop), (departure, arrival)) in stops.zip(trip.times.iter().zip(&trip.arrivals)) {
        for (time, what, name_for_next) in [
            (*arrival, "arrival", "its arrival there"),
            (
                Some(*departure),
                "departure",
                "the departure from the previous stop",
            ),
        ] {
            let Some(time) = time else { continue };
            if let Some((before, before_name)) = previous
                && time < before
            {
                problems.push(problem(
                    format!(
                        "The {what} of trip {trip_id} at stop {} (position {}) comes before {before_name}.",
                        stop.stop_id,
                        index + 1
                    ),
                    "A bus cannot leave a stop before it reaches it, nor reach a stop before it leaves the one before.",
                    CHECK_TRIP,
                ));
                return;
            }
            previous = Some((time, name_for_next));
        }
    }
}
