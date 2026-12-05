//! Pure occupancy rules, no I/O: the series in recorded order, the level, the capacity in
//! effect at an instant (OCC-002, OCC-004, OCC-008, OCC-012; research R3, R5, R6).

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use contracts::api::OccupancyLevel;

/// Capacity and seated places of a bus with no saved change (OCC-012, FR-47).
pub const DEFAULT_CAPACITY: (i32, i32) = (136, 54);

/// One matched count of a bus on a trip, as the series needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountInput {
    pub recorded_at: DateTime<Utc>,
    pub sequence: i64,
    pub boarded: i64,
    pub alighted: i64,
}

/// A count with the values derived from its recorded place (never stored, research R3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CountValue {
    pub input: CountInput,
    /// People on board after this count: the running sum, unclamped (OCC-002).
    pub count_after: i64,
    /// `count_after < 0 OR count_after > capacity` (OCC-011).
    pub flagged: bool,
}

/// What `trip_occupancy` stores for a trip and bus (data-model.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub raw_count: i64,
    pub out_of_range: bool,
    pub flagged_counts: i32,
    pub count_events: i32,
    pub first_recorded_at: DateTime<Utc>,
    pub last_recorded_at: DateTime<Utc>,
    pub last_sequence: i64,
}

/// The counts in recorded order with their derived values, and the summary; no summary when
/// there is no count.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Series {
    pub counts: Vec<CountValue>,
    pub summary: Option<Summary>,
}

/// Sorts the counts by `(recorded_at, sequence)` and runs the sum, so neither the values nor the
/// flags depend on delivery order (OCC-004, research R3). Sums are `i64`: a trip has a few dozen
/// `u32` counts, far from overflow.
pub fn series(counts: &[CountInput], capacity: i32) -> Series {
    let mut ordered = counts.to_vec();
    ordered.sort_by_key(|count| (count.recorded_at, count.sequence));
    let capacity = i64::from(capacity);
    let mut running = 0i64;
    let values: Vec<CountValue> = ordered
        .into_iter()
        .map(|input| {
            running += input.boarded - input.alighted;
            CountValue {
                input,
                count_after: running,
                flagged: running < 0 || running > capacity,
            }
        })
        .collect();
    let summary = match (values.first(), values.last()) {
        (Some(first), Some(last)) => Some(Summary {
            raw_count: last.count_after,
            out_of_range: last.flagged,
            flagged_counts: saturating_i32(values.iter().filter(|v| v.flagged).count()),
            count_events: saturating_i32(values.len()),
            first_recorded_at: first.input.recorded_at,
            last_recorded_at: last.input.recorded_at,
            last_sequence: last.input.sequence,
        }),
        _ => None,
    };
    Series {
        counts: values,
        summary,
    }
}

fn saturating_i32(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// A row of `bus_capacity_changes` as the lookup needs it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapacityRow {
    pub id: i64,
    pub effective_from: DateTime<Utc>,
    pub capacity: i32,
    pub seated: i32,
}

/// `(capacity, seated)` of a bus at instant `t`: the change with the greatest
/// `(effective_from, id)` among those with `effective_from <= t`, else [`DEFAULT_CAPACITY`]
/// (OCC-012, research R5).
pub fn capacity_at(changes: &[CapacityRow], t: DateTime<Utc>) -> (i32, i32) {
    changes
        .iter()
        .filter(|change| change.effective_from <= t)
        .max_by_key(|change| (change.effective_from, change.id))
        .map_or(DEFAULT_CAPACITY, |change| (change.capacity, change.seated))
}

/// The coarse level of `raw` people on a bus of `capacity` (OCC-008, research R6). The count is
/// clamped to `0..=capacity`, then compared with integers only, so there is no rounding edge:
/// `low` when `5c < 2·capacity` (below 40%), `full` when `5c > 4·capacity` (above 80%), else
/// `medium`. A capacity below 1 cannot be stored (CHECK); it is read as 1 instead of panicking.
pub fn level(raw: i64, capacity: i32) -> OccupancyLevel {
    let capacity = i64::from(capacity.max(1));
    let c = raw.clamp(0, capacity);
    if 5 * c < 2 * capacity {
        OccupancyLevel::Low
    } else if 5 * c > 4 * capacity {
        OccupancyLevel::Full
    } else {
        OccupancyLevel::Medium
    }
}

/// When one bus served one dated trip: from the first to the last `recorded_at` of its matched
/// stop events and counts on that trip (research R12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub dated_trip_id: String,
    pub bus_id: String,
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
}

/// A 007 validation as the report needs it: `kind` and `outcome` as stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationRow {
    pub bus_id: String,
    pub occurred_at: DateTime<Utc>,
    pub kind: String,
    pub outcome: String,
}

impl ValidationRow {
    /// Only an accepted `first` or `transfer` is a journey; rescans and rejections are not.
    pub fn is_journey(&self) -> bool {
        self.outcome == "accepted" && (self.kind == "first" || self.kind == "transfer")
    }
}

/// Journeys per dated trip, and journeys outside every window of their bus, per bus.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Attribution {
    pub journeys: BTreeMap<String, i64>,
    pub unattributed: BTreeMap<String, i64>,
}

/// Attributes each journey to the trip whose window of the same bus contains it, edges
/// included. Overlapping windows, which only bad data produces, give it to the window that starts
/// later (ties by trip id, so the result is deterministic). Non-journeys are ignored (R12).
pub fn attribute(windows: &[Window], validations: &[ValidationRow]) -> Attribution {
    let mut attribution = Attribution::default();
    for validation in validations.iter().filter(|v| v.is_journey()) {
        let trip = windows
            .iter()
            .filter(|w| {
                w.bus_id == validation.bus_id
                    && w.from <= validation.occurred_at
                    && validation.occurred_at <= w.to
            })
            .max_by(|a, b| (a.from, &a.dated_trip_id).cmp(&(b.from, &b.dated_trip_id)));
        let (map, key) = match trip {
            Some(window) => (&mut attribution.journeys, &window.dated_trip_id),
            None => (&mut attribution.unattributed, &validation.bus_id),
        };
        *map.entry(key.clone()).or_default() += 1;
    }
    attribution
}

#[cfg(test)]
mod tests {
    use super::*;
    use OccupancyLevel::{Full, Low, Medium};

    /// Quickstart 1, SC-001: the thresholds at the default capacity and at 100.
    #[test]
    fn the_level_follows_the_documented_thresholds() {
        for (raw, expected) in [
            (-1, Low),
            (0, Low),
            (54, Low),
            (55, Medium),
            (108, Medium),
            (109, Full),
            (136, Full),
            (137, Full),
        ] {
            assert_eq!(level(raw, 136), expected, "{raw} on 136");
        }
        for (raw, expected) in [(39, Low), (40, Medium), (80, Medium), (81, Full)] {
            assert_eq!(level(raw, 100), expected, "{raw} on 100");
        }
    }

    #[test]
    fn the_smallest_and_largest_capacities_work() {
        assert_eq!(level(0, 1), Low);
        assert_eq!(level(1, 1), Full);
        assert_eq!(level(i64::MAX, i32::MAX), Full);
        assert_eq!(level(i64::MIN, i32::MAX), Low);
        assert_eq!(level(i64::from(i32::MAX) / 2, i32::MAX), Medium);
    }

    // T012: the series in recorded order (quickstart 2, SC-002, OCC-004).

    fn t(minute: i64) -> DateTime<Utc> {
        "2026-11-16T08:00:00Z".parse::<DateTime<Utc>>().unwrap() + chrono::Duration::minutes(minute)
    }

    fn input(minute: i64, sequence: i64, boarded: i64, alighted: i64) -> CountInput {
        CountInput {
            recorded_at: t(minute),
            sequence,
            boarded,
            alighted,
        }
    }

    fn afters(series: &Series) -> Vec<(i64, bool)> {
        series
            .counts
            .iter()
            .map(|c| (c.count_after, c.flagged))
            .collect()
    }

    #[test]
    fn the_count_after_each_stop_is_the_running_sum() {
        let counts = [input(0, 1, 10, 0), input(5, 2, 5, 3), input(10, 3, 0, 4)];
        let series = series(&counts, 136);
        assert_eq!(afters(&series), [(10, false), (12, false), (8, false)]);
        assert_eq!(
            series.summary,
            Some(Summary {
                raw_count: 8,
                out_of_range: false,
                flagged_counts: 0,
                count_events: 3,
                first_recorded_at: t(0),
                last_recorded_at: t(10),
                last_sequence: 3,
            })
        );
    }

    fn permutations(items: &[CountInput]) -> Vec<Vec<CountInput>> {
        if items.len() <= 1 {
            return vec![items.to_vec()];
        }
        let mut all = Vec::new();
        for index in 0..items.len() {
            let mut rest = items.to_vec();
            let first = rest.remove(index);
            for mut tail in permutations(&rest) {
                tail.insert(0, first);
                all.push(tail);
            }
        }
        all
    }

    #[test]
    fn every_delivery_order_gives_the_same_values_flags_and_summary() {
        // Recorded order on capacity 10: 4, -1 (below 0), 8, 13 (above capacity), 9.
        let recorded = [
            input(0, 1, 4, 0),
            input(1, 2, 0, 5),
            input(2, 3, 9, 0),
            input(3, 4, 5, 0),
            input(4, 5, 0, 4),
        ];
        let expected = series(&recorded, 10);
        assert_eq!(
            afters(&expected),
            [(4, false), (-1, true), (8, false), (13, true), (9, false)]
        );
        let orders = permutations(&recorded);
        assert_eq!(orders.len(), 120);
        for order in orders {
            assert_eq!(series(&order, 10), expected, "{order:?}");
        }
        let summary = expected.summary.unwrap();
        assert_eq!(summary.flagged_counts, 2);
        assert!(!summary.out_of_range);
        assert_eq!(summary.first_recorded_at, t(0));
        assert_eq!((summary.last_recorded_at, summary.last_sequence), (t(4), 5));
    }

    #[test]
    fn equal_recorded_times_are_ordered_by_sequence() {
        // In sequence order: 3, then -2 (one flag). The other order would flag both.
        let counts = [input(0, 2, 0, 5), input(0, 1, 3, 0)];
        let series = series(&counts, 136);
        assert_eq!(afters(&series), [(3, false), (-2, true)]);
        let summary = series.summary.unwrap();
        assert_eq!(summary.flagged_counts, 1);
        assert!(summary.out_of_range);
        assert_eq!(summary.last_sequence, 2);
    }

    #[test]
    fn a_count_ending_out_of_range_is_out_of_range_and_an_empty_trip_has_no_summary() {
        let above = series(&[input(0, 1, 140, 0)], 136);
        assert_eq!(afters(&above), [(140, true)]);
        assert!(above.summary.unwrap().out_of_range);
        let at_capacity = series(&[input(0, 1, 136, 0)], 136);
        assert!(!at_capacity.summary.unwrap().out_of_range);
        let empty = series(&[], 136);
        assert_eq!(empty, Series::default());
        assert_eq!(empty.summary, None);
    }

    /// An empty bus and a bus at capacity are in range (OCC-011). Found by cargo-mutants (T041):
    /// no test reached exactly 0, so `< 0` could become `<= 0`.
    #[test]
    fn exactly_empty_and_exactly_full_are_not_flagged() {
        let series = series(
            &[input(0, 1, 5, 0), input(1, 2, 0, 5), input(2, 3, 136, 0)],
            136,
        );
        assert_eq!(afters(&series), [(5, false), (0, false), (136, false)]);
        assert_eq!(series.summary.unwrap().flagged_counts, 0);
    }

    #[test]
    fn counts_far_beyond_u32_sums_do_not_overflow() {
        let max = i64::from(u32::MAX);
        let counts: Vec<_> = (1..=4).map(|s| input(s, s, max, 0)).collect();
        assert_eq!(series(&counts, 136).summary.unwrap().raw_count, 4 * max);
    }

    // T017: the capacity in effect at an instant (OCC-012, research R5).

    fn change(id: i64, minute: i64, capacity: i32, seated: i32) -> CapacityRow {
        CapacityRow {
            id,
            effective_from: t(minute),
            capacity,
            seated,
        }
    }

    #[test]
    fn the_capacity_at_an_instant_is_the_latest_change_not_after_it() {
        assert_eq!(capacity_at(&[], t(0)), DEFAULT_CAPACITY);
        assert_eq!(DEFAULT_CAPACITY, (136, 54));
        let changes = [
            change(1, 10, 100, 40),
            change(2, 20, 80, 30),
            change(3, 20, 90, 35),
            change(4, 30, 70, 20),
        ];
        assert_eq!(capacity_at(&changes, t(9)), (136, 54));
        assert_eq!(capacity_at(&changes, t(10)), (100, 40));
        assert_eq!(capacity_at(&changes, t(19)), (100, 40));
        // Same effective_from: the greater id wins, whatever the slice order.
        assert_eq!(capacity_at(&changes, t(20)), (90, 35));
        let mut reversed = changes;
        reversed.reverse();
        assert_eq!(capacity_at(&reversed, t(25)), (90, 35));
        assert_eq!(capacity_at(&changes, t(30)), (70, 20));
    }

    // T033: attributing validations to trips (research R12, OCC-018).

    fn window(trip: &str, bus: &str, from: i64, to: i64) -> Window {
        Window {
            dated_trip_id: trip.into(),
            bus_id: bus.into(),
            from: t(from),
            to: t(to),
        }
    }

    fn validation(bus: &str, minute: i64, kind: &str, outcome: &str) -> ValidationRow {
        ValidationRow {
            bus_id: bus.into(),
            occurred_at: t(minute),
            kind: kind.into(),
            outcome: outcome.into(),
        }
    }

    fn journey(bus: &str, minute: i64) -> ValidationRow {
        validation(bus, minute, "first", "accepted")
    }

    fn pairs<V: Copy>(map: &std::collections::BTreeMap<String, V>) -> Vec<(&str, V)> {
        map.iter().map(|(k, v)| (k.as_str(), *v)).collect()
    }

    #[test]
    fn a_journey_inside_a_window_or_on_its_edges_belongs_to_that_trip() {
        let windows = [window("T1", "bus-01", 0, 10)];
        let attribution = attribute(
            &windows,
            &[
                journey("bus-01", 0),
                journey("bus-01", 5),
                journey("bus-01", 10),
            ],
        );
        assert_eq!(pairs(&attribution.journeys), [("T1", 3)]);
        assert!(attribution.unattributed.is_empty());
    }

    #[test]
    fn a_journey_outside_every_window_of_its_bus_is_unattributed() {
        let windows = [
            window("T1", "bus-01", 0, 10),
            window("T2", "bus-02", 20, 30),
        ];
        let attribution = attribute(
            &windows,
            &[
                journey("bus-01", -1),
                journey("bus-01", 11),
                // Inside a window, but of another bus.
                journey("bus-01", 25),
                journey("bus-03", 5),
            ],
        );
        assert!(attribution.journeys.is_empty());
        assert_eq!(
            pairs(&attribution.unattributed),
            [("bus-01", 3), ("bus-03", 1)]
        );
    }

    #[test]
    fn overlapping_windows_of_one_bus_give_the_journey_to_the_later_one() {
        let windows = [
            window("T1", "bus-01", 0, 20),
            window("T2", "bus-01", 10, 30),
        ];
        let attribution = attribute(
            &windows,
            &[
                journey("bus-01", 5),
                journey("bus-01", 15),
                journey("bus-01", 25),
            ],
        );
        assert_eq!(pairs(&attribution.journeys), [("T1", 1), ("T2", 2)]);
    }

    #[test]
    fn only_accepted_first_and_transfer_validations_are_journeys() {
        let windows = [window("T1", "bus-01", 0, 10)];
        let attribution = attribute(
            &windows,
            &[
                validation("bus-01", 1, "first", "accepted"),
                validation("bus-01", 2, "transfer", "accepted"),
                validation("bus-01", 3, "rescan", "accepted"),
                validation("bus-01", 4, "rejected", "rejected"),
                // Outside: still not counted anywhere unless it is a journey.
                validation("bus-01", 20, "rescan", "accepted"),
                validation("bus-01", 20, "rejected", "rejected"),
            ],
        );
        assert_eq!(pairs(&attribution.journeys), [("T1", 2)]);
        assert!(attribution.unattributed.is_empty());
    }
}
