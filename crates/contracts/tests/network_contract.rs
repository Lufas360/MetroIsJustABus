//! The network contract keeps its published names and shapes (NET-022).

use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use contracts::network::{
    Area, Availability, DayType, Direction, Gap, NETWORK_CONTRACT_VERSION, Source, SourcesAnswer,
    StopTime, TimetableKind, TimetableRef, Trip, TripAnswer, TripsAnswer, Validation, Variant,
    error,
};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::fmt::Debug;

fn round_trip<T: Serialize + DeserializeOwned + PartialEq + Debug>(value: &T) {
    let text = serde_json::to_string(value).unwrap();
    let back: T = serde_json::from_str(&text).unwrap();
    assert_eq!(&back, value);
}

fn date(text: &str) -> NaiveDate {
    text.parse().unwrap()
}

fn trip() -> Trip {
    let local: DateTime<FixedOffset> = "2026-11-11T00:08:00+00:00".parse().unwrap();
    Trip {
        planned_trip_id: "S1-a-b.wd.1".into(),
        dated_trip_id: "S1-a-b.wd.1@2026-11-10".into(),
        line_id: "S1".into(),
        variant_id: "S1-a-b".into(),
        direction: Direction::Outbound,
        timetable_kind: TimetableKind::Official,
        stop_times: vec![StopTime {
            position: 1,
            stop_id: "a".into(),
            name: "A".into(),
            expected_local: local,
            expected_at: local.with_timezone(&Utc),
            arrival_local: None,
            arrival_at: None,
        }],
    }
}

fn sources_answer() -> SourcesAnswer {
    SourcesAnswer {
        snapshot_date: date("2026-11-09"),
        active_timetable: TimetableKind::Derived,
        attributions: vec!["OpenStreetMap and contributors".into()],
        validation: Validation {
            area: Area {
                min_lat: 40.0,
                max_lat: 40.3,
                min_lon: -8.5,
                max_lon: -8.2,
            },
            shape_tolerance_m: 10,
        },
        sources: vec![Source {
            id: "osm-network".into(),
            title: "Relations".into(),
            source: "OpenStreetMap API".into(),
            url: None,
            retrieved_on: date("2026-11-09"),
            licence: "not stated".into(),
            attribution: None,
            prepared_by: "Owner".into(),
            method: None,
        }],
        gaps: vec![Gap {
            id: "stop:x".into(),
            subject: "stop:x".into(),
            description: "Missing".into(),
            handling: "Recorded".into(),
            source_id: "osm-network".into(),
        }],
        staff_edits: None,
    }
}

#[test]
fn the_contract_version_is_one() {
    assert_eq!(NETWORK_CONTRACT_VERSION, 1);
}

#[test]
fn enum_values_keep_their_published_names() {
    assert_eq!(json!(Direction::Outbound), json!("outbound"));
    assert_eq!(json!(Direction::Inbound), json!("inbound"));
    assert_eq!(json!(DayType::WorkingDay), json!("working_day"));
    assert_eq!(json!(DayType::Saturday), json!("saturday"));
    assert_eq!(json!(DayType::SundayHoliday), json!("sunday_holiday"));
    assert_eq!(json!(Availability::Service), json!("service"));
    assert_eq!(json!(Availability::NoService), json!("no_service"));
    assert_eq!(json!(Availability::NoTimetable), json!("no_timetable"));
    assert_eq!(json!(TimetableKind::Official), json!("official"));
    assert_eq!(json!(TimetableKind::Derived), json!("derived"));
}

#[test]
fn error_constants_keep_their_published_values() {
    assert_eq!(error::INVALID_DATE, "invalid_date");
    assert_eq!(error::INVALID_QUERY, "invalid_query");
    assert_eq!(error::TRIP_OUT_OF_SERVICE, "trip_out_of_service");
    assert_eq!(error::NETWORK_NOT_LOADED, "network_not_loaded");
}

#[test]
fn answers_round_trip() {
    round_trip(&trip());
    round_trip(&TripsAnswer {
        service_date: date("2026-11-10"),
        day_type: DayType::WorkingDay,
        availability: Availability::Service,
        timetable: Some(TimetableRef {
            kind: TimetableKind::Official,
            valid_from: date("2026-09-10"),
        }),
        trips: vec![trip()],
    });
    round_trip(&sources_answer());
}

#[test]
fn a_missing_trip_round_trips_as_null() {
    let answer = TripAnswer {
        service_date: date("2026-11-10"),
        day_type: DayType::Saturday,
        availability: Availability::NoService,
        timetable: None,
        trip: None,
    };
    assert_eq!(serde_json::to_value(&answer).unwrap()["trip"], Value::Null);
    round_trip(&answer);
}

#[test]
fn expected_local_is_rfc3339_with_its_offset() {
    let local: DateTime<FixedOffset> = "2026-07-01T08:30:00+01:00".parse().unwrap();
    assert_eq!(json!(local), json!("2026-07-01T08:30:00+01:00"));
}

fn stop_time(arrival: Option<&str>) -> StopTime {
    let departure: DateTime<FixedOffset> = "2026-07-01T08:31:30+01:00".parse().unwrap();
    let arrival: Option<DateTime<FixedOffset>> = arrival.map(|text| text.parse().unwrap());
    StopTime {
        position: 2,
        stop_id: "b".into(),
        name: "B".into(),
        expected_local: departure,
        expected_at: departure.with_timezone(&Utc),
        arrival_local: arrival,
        arrival_at: arrival.map(|time| time.with_timezone(&Utc)),
    }
}

/// An unknown arrival is shown by both fields being null, never by their absence (001b NET-034).
#[test]
fn an_unknown_arrival_serialises_both_fields_as_null() {
    let value = serde_json::to_value(stop_time(None)).unwrap();
    let object = value.as_object().unwrap();
    assert_eq!(object.get("arrival_local"), Some(&Value::Null));
    assert_eq!(object.get("arrival_at"), Some(&Value::Null));
}

#[test]
fn a_known_arrival_round_trips_with_its_offset() {
    let stop = stop_time(Some("2026-07-01T08:30:00+01:00"));
    let value = serde_json::to_value(&stop).unwrap();
    assert_eq!(value["arrival_local"], json!("2026-07-01T08:30:00+01:00"));
    assert_eq!(value["arrival_at"], json!("2026-07-01T07:30:00Z"));
    round_trip(&stop);
}

/// A consumer on the new types can still read an answer from a producer without the fields
/// (001b research R1). This test is the guarantee, not the `serde(default)` attribute.
#[test]
fn a_stop_time_without_arrival_fields_reads_as_unknown() {
    let stop: StopTime = serde_json::from_value(json!({
        "position": 1,
        "stop_id": "a",
        "name": "A",
        "expected_local": "2026-07-01T08:30:00+01:00",
        "expected_at": "2026-07-01T07:30:00Z"
    }))
    .unwrap();
    assert_eq!(stop.arrival_local, None);
    assert_eq!(stop.arrival_at, None);
}

#[test]
fn a_shape_is_lon_lat_pairs() {
    let variant = Variant {
        id: "v".into(),
        direction: Direction::Inbound,
        origin_stop_id: "a".into(),
        destination_stop_id: "b".into(),
        stops: vec![],
        shape: vec![[-8.4, 40.2], [-8.3, 40.1]],
    };
    assert_eq!(
        serde_json::to_value(&variant).unwrap()["shape"],
        json!([[-8.4, 40.2], [-8.3, 40.1]])
    );
}

#[test]
fn no_field_marks_urban_times_as_simplified_or_estimated() {
    let text = serde_json::to_string(&trip()).unwrap();
    assert!(!text.contains("simplified") && !text.contains("estimated"));
}
