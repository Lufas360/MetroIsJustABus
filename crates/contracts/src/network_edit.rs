//! HTTP contract of staff network editing (feature 005; FR-36, FR-41, FR-44; NED-001 to
//! NED-010), as described in `specs/005-disruptions/contracts/network-editing.md`.
//!
//! Each kind of item has its values type; [`Input`] adds the staff-chosen id, [`Edit`] the
//! version the edit was based on, and [`Item`] what is stored about the item.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

pub use crate::auth::NetworkItemKind as ItemKind;
pub use crate::network::{DayType, Direction, TimetableKind};

/// Values of `ApiError::error` used by these routes; the codes are shared with 005's disruption
/// routes. `not_found`, `invalid_request` and `database_unavailable` are [`crate::auth::error`]
/// values.
pub mod error {
    pub use crate::disruptions::error::{
        ALREADY_EXISTS, IN_USE, VALIDATION_FAILED, VERSION_CONFLICT,
    };
}

/// 36:00:00, the latest stop time 001 stores (`elapsed_seconds` 0 to 129600).
pub const MAX_ELAPSED_SECONDS: i32 = 129_600;
/// Longest staff-chosen identifier, as for disruption scopes.
pub const MAX_ID_CHARS: usize = 64;

/// The 001 identifier rules (NET-021, NED-007): 1 to 64 ASCII letters, digits, `-` and `.`.
pub fn valid_id(id: &str) -> bool {
    (1..=MAX_ID_CHARS).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

/// Reads `HH:MM:SS`, elapsed from the service date's midnight, as seconds. Two digits each,
/// minutes and seconds below 60; `None` when malformed. Times after 36:00:00 are read, so the
/// 001 validator can state the problem.
pub fn parse_local_time(text: &str) -> Option<i32> {
    let bytes = text.as_bytes();
    if bytes.len() != 8 || bytes[2] != b':' || bytes[5] != b':' {
        return None;
    }
    let part = |at: usize| -> Option<i32> {
        let digits = &bytes[at..at + 2];
        digits
            .iter()
            .all(u8::is_ascii_digit)
            .then(|| i32::from(digits[0] - b'0') * 10 + i32::from(digits[1] - b'0'))
    };
    let (hours, minutes, seconds) = (part(0)?, part(3)?, part(6)?);
    (minutes < 60 && seconds < 60).then_some(hours * 3600 + minutes * 60 + seconds)
}

/// Writes elapsed seconds as `HH:MM:SS`.
pub fn format_local_time(elapsed: i32) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        elapsed / 3600,
        elapsed % 3600 / 60,
        elapsed % 60
    )
}

/// Who created an item: a snapshot load or staff (research R12).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Snapshot,
    Staff,
}

/// A create body: the id staff choose and the item's values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Input<V> {
    pub id: String,
    #[serde(flatten)]
    pub values: V,
}

/// An edit body: the new values, and the version they were based on (NED-008).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edit<V> {
    #[serde(flatten)]
    pub values: V,
    pub expected_version: i32,
}

/// `POST /api/v1/admin/{kind}/{id}/retire`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetireInput {
    pub expected_version: i32,
}

/// What the routes answer about an item, in service or retired.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item<V> {
    pub id: String,
    #[serde(flatten)]
    pub values: V,
    pub origin: Origin,
    pub in_service: bool,
    pub version: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineValues {
    pub code: String,
    pub name: String,
    pub color: String,
}

/// A stop's representative position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StopValues {
    pub name: String,
    pub lat: f64,
    pub lon: f64,
}

/// A stop of a variant, at its position in that direction (NET-003).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantStopInput {
    pub stop_id: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VariantValues {
    pub line_id: String,
    pub direction: Direction,
    /// In travel order, at least two.
    pub stops: Vec<VariantStopInput>,
    /// GeoJSON order: `[lon, lat]`.
    pub shape: Vec<[f64; 2]>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimetableValues {
    pub line_id: String,
    pub day_type: DayType,
    pub kind: TimetableKind,
    pub valid_from: NaiveDate,
}

/// One stop time of a trip: `HH:MM:SS` elapsed from the service date's midnight, 00:00:00 to
/// 36:00:00; the arrival is `null` when unknown (001b NET-029).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopTimeInput {
    pub position: i32,
    pub departure_local_time: String,
    pub arrival_local_time: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TripValues {
    pub timetable_id: String,
    pub variant_id: String,
    /// One per stop of the variant, positions 1 to n in order.
    pub stop_times: Vec<StopTimeInput>,
}

pub type LineInput = Input<LineValues>;
pub type StopInput = Input<StopValues>;
pub type VariantInput = Input<VariantValues>;
pub type TimetableInput = Input<TimetableValues>;
pub type TripInput = Input<TripValues>;

/// One problem found by the 001 validator, in the shape the snapshot load reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    pub failed: String,
    pub why: String,
    pub how_to_fix: String,
}

/// `422 validation_failed`: the network after the change fails a 001 or 001b check (NED-003).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ValidationFailed {
    pub error: String,
    pub message: String,
    pub problems: Vec<Problem>,
}

impl ValidationFailed {
    pub fn new(problems: Vec<Problem>) -> Self {
        Self {
            error: error::VALIDATION_FAILED.to_owned(),
            message: "the network after this change fails the network checks".to_owned(),
            problems,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRef {
    pub kind: ItemKind,
    pub id: String,
}

/// `409 in_use`: in-service items use the item to retire (NED-004).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InUse {
    pub error: String,
    pub message: String,
    pub used_by: Vec<ItemRef>,
}

impl InUse {
    pub fn new(used_by: Vec<ItemRef>) -> Self {
        Self {
            error: error::IN_USE.to_owned(),
            message: "in-service items use this item; retire or change them first".to_owned(),
            used_by,
        }
    }
}

/// `409 version_conflict`, with the stored item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct VersionConflict<V> {
    pub error: String,
    pub message: String,
    pub current: Item<V>,
}

impl<V> VersionConflict<V> {
    pub fn new(current: Item<V>) -> Self {
        Self {
            error: error::VERSION_CONFLICT.to_owned(),
            message: "the item changed since it was read".to_owned(),
            current,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn local_times_are_read_and_written_as_elapsed_hh_mm_ss() {
        assert_eq!(parse_local_time("00:00:00"), Some(0));
        assert_eq!(parse_local_time("08:05:30"), Some(29_130));
        assert_eq!(parse_local_time("36:00:00"), Some(MAX_ELAPSED_SECONDS));
        // Past 36:00:00 is a well-formed time the validator refuses with its problem.
        assert_eq!(parse_local_time("36:00:01"), Some(129_601));
        for bad in [
            "8:00:00",
            "08:00",
            "08:60:00",
            "08:00:60",
            "-1:00:00",
            "08:00:00.5",
            "",
            "ab:cd:ef",
            "100:00:00",
        ] {
            assert_eq!(parse_local_time(bad), None, "{bad:?}");
        }
        assert_eq!(format_local_time(29_130), "08:05:30");
        assert_eq!(format_local_time(MAX_ELAPSED_SECONDS), "36:00:00");
    }

    #[test]
    fn identifiers_follow_the_001_rules() {
        for good in ["S1", "S1-out.wd.1", "new-stop", &"x".repeat(MAX_ID_CHARS)] {
            assert!(valid_id(good), "{good:?}");
        }
        for bad in [
            "",
            "has space",
            "ümlaut",
            "a/b",
            "a@b",
            &"x".repeat(MAX_ID_CHARS + 1),
        ] {
            assert!(!valid_id(bad), "{bad:?}");
        }
    }

    #[test]
    fn bodies_carry_the_values_with_their_id_version_and_state() {
        let input: TripInput = serde_json::from_value(json!({
            "id": "S1-new.wd.1",
            "timetable_id": "S1.wd.official",
            "variant_id": "S1-new",
            "stop_times": [
                { "position": 1, "departure_local_time": "09:00:00", "arrival_local_time": null },
                { "position": 2, "departure_local_time": "09:05:00", "arrival_local_time": "09:04:00" }
            ]
        }))
        .unwrap();
        assert_eq!(input.id, "S1-new.wd.1");
        assert_eq!(
            input.values.stop_times[1].arrival_local_time.as_deref(),
            Some("09:04:00")
        );
        let edit: Edit<StopValues> = serde_json::from_value(
            json!({ "name": "New", "lat": 40.1, "lon": -8.4, "expected_version": 3 }),
        )
        .unwrap();
        assert_eq!(edit.expected_version, 3);
        let item = Item {
            id: "new-stop".to_owned(),
            values: edit.values,
            origin: Origin::Staff,
            in_service: true,
            version: 4,
        };
        assert_eq!(
            serde_json::to_value(&item).unwrap(),
            json!({ "id": "new-stop", "name": "New", "lat": 40.1, "lon": -8.4,
                    "origin": "staff", "in_service": true, "version": 4 })
        );
        let line: LineInput = serde_json::from_value(
            json!({ "id": "L6", "code": "L6", "name": "Linha 6", "color": "#123456" }),
        )
        .unwrap();
        assert_eq!(line.values.code, "L6");
        let table: TimetableInput = serde_json::from_value(json!({
            "id": "t", "line_id": "S1", "day_type": "sunday_holiday", "kind": "derived",
            "valid_from": "2026-09-10"
        }))
        .unwrap();
        assert_eq!(table.values.day_type, DayType::SundayHoliday);
        let variant: VariantInput = serde_json::from_value(json!({
            "id": "v", "line_id": "S1", "direction": "inbound",
            "stops": [{ "stop_id": "a", "lat": 40.1, "lon": -8.4 }],
            "shape": [[-8.4, 40.1]]
        }))
        .unwrap();
        assert_eq!(variant.values.direction, Direction::Inbound);
        assert!(
            serde_json::from_value::<VariantInput>(json!({
                "id": "v", "line_id": "S1", "direction": "sideways", "stops": [], "shape": []
            }))
            .is_err()
        );
    }

    #[test]
    fn refusals_have_their_fixed_shapes() {
        assert_eq!(
            serde_json::to_value(InUse::new(vec![ItemRef {
                kind: ItemKind::Variant,
                id: "S1-out".into()
            }]))
            .unwrap(),
            json!({
                "error": "in_use",
                "message": "in-service items use this item; retire or change them first",
                "used_by": [{ "kind": "variant", "id": "S1-out" }]
            })
        );
        let failed = ValidationFailed::new(vec![Problem {
            failed: "f".into(),
            why: "w".into(),
            how_to_fix: "h".into(),
        }]);
        assert_eq!(
            serde_json::to_value(&failed).unwrap()["error"],
            "validation_failed"
        );
        assert_eq!(
            serde_json::to_value(&failed).unwrap()["problems"],
            json!([{ "failed": "f", "why": "w", "how_to_fix": "h" }])
        );
    }
}
