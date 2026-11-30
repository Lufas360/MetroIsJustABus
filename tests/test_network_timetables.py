"""R3: applying the source precedence, and R7: identifiers across snapshots."""
import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts" / "network"))
sys.path.insert(0, str(ROOT / "tests" / "fixtures" / "network"))

import build_snapshot  # noqa: E402
import builders  # noqa: E402

HOUR8 = 8 * 3600
SHORT = "S1-alpha-gamma"
URBAN = "U1-beta-gamma"
DAY = "working_day"


def sub(position, times, origin="Alpha", destination="Gamma", stops=("Alpha", "Beta", "Gamma"), day=DAY):
    return builders.suburban_rows(day, origin, destination, position, list(zip(stops, times)))


def netex_with(trips):
    netex = builders.default_netex()
    netex["trips"] = trips
    return netex


def short(trip_id, start, service="11"):
    return builders.trip(trip_id, "S1-short", service, start)


class Run:
    def __init__(self, test, trips, suburban=(), urban=(), config=None, previous=None, netex=None):
        folder = tempfile.TemporaryDirectory()
        test.addCleanup(folder.cleanup)
        base = Path(folder.name)
        self.args, self.out = builders.write_inputs(base, netex or netex_with(trips), None, config)
        builders.write_pdf(base / "pdf", [r for rows in suburban for r in rows], list(urban))
        self.args += ["--pdf-reference", str(base / "pdf")]
        if previous is not None:
            self.out.parent.mkdir(parents=True, exist_ok=True)
            self.out.write_text(json.dumps(previous), encoding="utf8")
        errors = io.StringIO()
        with contextlib.redirect_stderr(errors):
            try:
                self.status = build_snapshot.main(self.args) or 0
            except SystemExit as stop:
                self.status = stop.code
        self.errors = errors.getvalue()
        self.snapshot = json.loads(self.out.read_text(encoding="utf8"))

    def trips(self, kind="official"):
        return {
            t["id"]: t
            for table in self.snapshot["timetables"]
            if table["kind"] == kind
            for t in table["trips"]
        }

    def gap(self, subject):
        return [g for g in self.snapshot["gaps"] if g["subject"] == subject]


# Times of PDF rows at 2-minute steps from 08:00, matching short(..., HOUR8).
P8 = ("08:00", "08:02", "08:04")


class PrecedenceTest(unittest.TestCase):
    def test_a_difference_of_30_s_or_less_keeps_the_netex_time(self):
        run = Run(self, [short("7", HOUR8 + 30)], [sub(1, P8)])
        self.assertEqual(run.status, 0, run.errors)
        self.assertEqual(run.trips()[f"{SHORT}.wd.7"]["times"], [28830, 28950, 29070])
        self.assertEqual(run.gap("trip:7:times"), [])

    def test_more_than_30_s_uses_the_pdf_time_and_records_it(self):
        run = Run(self, [short("7", HOUR8 + 31)], [sub(1, P8)])
        self.assertEqual(run.trips()[f"{SHORT}.wd.7"]["times"], [28800, 28920, 29040])
        self.assertEqual(len(run.gap("trip:7:times")), 1)
        self.assertIn("trip:7:times", run.errors)

    def test_pairing_is_one_to_one_and_takes_the_smallest_differences_first(self):
        # PDF trip 1 is closest to NeTEx 8; NeTEx 7 must then take PDF trip 2, not trip 1 again.
        trips = [short("7", HOUR8 + 40), short("8", HOUR8 + 10)]
        run = Run(self, trips, [sub(1, P8), sub(2, ("08:01", "08:03", "08:05"))])
        result = run.trips()
        self.assertEqual(result[f"{SHORT}.wd.8"]["times"][0], HOUR8 + 10)
        self.assertEqual(result[f"{SHORT}.wd.7"]["times"][0], HOUR8 + 40)
        self.assertEqual(len(result), 2)

    def test_one_missing_trip_does_not_change_the_later_pairs(self):
        trips = [short("7", HOUR8), short("9", HOUR8 + 7200)]
        pdf = [sub(1, P8), sub(2, ("09:00", "09:02", "09:04")), sub(3, ("10:00", "10:02", "10:04"))]
        run = Run(self, trips, pdf)
        result = run.trips()
        self.assertIn(f"{SHORT}.wd.7", result)
        self.assertIn(f"{SHORT}.wd.9", result)
        self.assertIn(f"{SHORT}.wd.p2", result)
        self.assertEqual(run.gap("trip:9:times"), [])

    def test_a_pair_exactly_10_minutes_apart_is_still_a_pair(self):
        run = Run(self, [short("7", HOUR8 - 600)], [sub(1, P8)])
        self.assertEqual(list(run.trips()), [f"{SHORT}.wd.7"])
        self.assertEqual(run.trips()[f"{SHORT}.wd.7"]["times"][0], HOUR8)

    def test_a_pair_more_than_10_minutes_apart_counts_as_only_in_one_source(self):
        run = Run(self, [short("7", HOUR8 - 601)], [sub(1, P8)])
        self.assertEqual(list(run.trips()), [f"{SHORT}.wd.p1"])
        self.assertEqual(len(run.gap("trip:7:only-netex")), 1)
        self.assertEqual(len(run.gap("trip:working_day:Alpha:Gamma:p1:only-pdf")), 1)

    def test_a_trip_only_in_the_pdfs_is_added_with_its_times(self):
        run = Run(self, [], [sub(4, P8)])
        trip = run.trips()[f"{SHORT}.wd.p4"]
        self.assertEqual(trip["times"], [28800, 28920, 29040])
        self.assertEqual(trip["source_ref"], "p4")

    def test_a_pdf_only_trip_matching_no_variant_is_not_added(self):
        rows = sub(4, ("08:00", "08:04"), stops=("Alpha", "Gamma"))
        run = Run(self, [], [rows])
        self.assertEqual(run.trips(), {})
        self.assertEqual(run.status, 0, run.errors)
        self.assertEqual(len(run.gap("trip:working_day:Alpha:Gamma:p4:no-variant")), 1)

    def test_a_trip_only_in_the_netex_is_removed_and_recorded(self):
        run = Run(self, [short("7", HOUR8), short("8", HOUR8 + 3600)], [sub(1, P8)])
        self.assertNotIn(f"{SHORT}.wd.8", run.trips())
        self.assertEqual(len(run.gap("trip:8:only-netex")), 1)

    def test_a_different_stop_list_keeps_the_netex_trip_and_records_it(self):
        rows = sub(1, ("08:00", "08:04"), stops=("Alpha", "Gamma"))
        run = Run(self, [short("7", HOUR8 + 45)], [rows])
        self.assertEqual(run.trips()[f"{SHORT}.wd.7"]["times"][0], HOUR8 + 45)
        self.assertEqual(len(run.gap("trip:7:stop-list")), 1)

    def urban_run(self, first, last, trips=None):
        netex_trips = trips or [
            builders.trip("21", "U1-out", "11", 6 * 3600),
            builders.trip("22", "U1-out", "11", 24 * 3600 + 600),
        ]
        return Run(self, netex_trips, urban=[[DAY, "Beta", "Gamma", first, last]])

    def test_an_urban_first_or_last_trip_within_30_s_agrees(self):
        run = self.urban_run("06:00", "24:10")
        self.assertEqual(run.trips()[f"{URBAN}.wd.21"]["times"], [21600, 21720])
        self.assertEqual(run.gap("trip:21:urban-departure"), [])

    def test_an_urban_trip_more_than_30_s_away_takes_only_the_pdf_departure(self):
        run = self.urban_run("05:59", "24:12")
        self.assertEqual(run.status, 0, run.errors)
        self.assertEqual(run.trips()[f"{URBAN}.wd.21"]["times"], [21540, 21720])
        self.assertEqual(run.trips()[f"{URBAN}.wd.22"]["times"][0], 87120)
        self.assertEqual(len(run.gap("trip:21:urban-departure")), 1)

    def test_if_the_pdf_departure_makes_times_decrease_the_file_is_still_written(self):
        run = self.urban_run("06:05", "24:10")
        self.assertEqual(run.status, 0, run.errors)
        self.assertEqual(run.trips()[f"{URBAN}.wd.21"]["times"], [21900, 21720])

    def test_a_stop_name_difference_keeps_the_netex_name_and_records_it(self):
        rows = sub(1, P8, stops=("ALPHA", "Beta", "Gamma"), origin="ALPHA")
        run = Run(self, [short("7", HOUR8)], [rows])
        names = {s["id"]: s["name"] for s in run.snapshot["stops"]}
        self.assertEqual(names["alpha"], "Alpha")
        self.assertEqual(len(run.gap("stop:alpha:name")), 1)
        self.assertIn(f"{SHORT}.wd.7", run.trips())

    def test_a_stop_only_in_osm_is_not_added_and_is_a_gap(self):
        relations = builders.default_relations()
        body = relations[1001]
        body["elements"].append({"type": "node", "id": 777, "lat": 40.11, "lon": -8.4, "tags": {"name": "Only OSM"}})
        relation = next(e for e in body["elements"] if e["type"] == "relation")
        relation["members"].append({"type": "node", "ref": 777, "role": "stop"})
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        args, out = builders.write_inputs(folder.name, relations=relations)
        with contextlib.redirect_stderr(io.StringIO()):
            build_snapshot.main(args + ["--no-timetables"])
        snapshot = json.loads(out.read_text(encoding="utf8"))
        self.assertNotIn("only-osm", [s["id"] for s in snapshot["stops"]])
        self.assertEqual(len([g for g in snapshot["gaps"] if g["subject"] == "stop:only-osm"]), 1)

    def test_no_source_disagreement_stops_the_tool_and_warnings_name_the_item(self):
        run = Run(self, [short("7", HOUR8 + 400), short("8", HOUR8 + 7000)], [sub(1, P8)])
        self.assertEqual(run.status, 0)
        self.assertIn("trip:7:times", run.errors)
        self.assertIn("trip:8:only-netex", run.errors)

    def test_calendar_dates_only_assign_the_day_type(self):
        run = Run(self, [short("7", HOUR8, service="10")], [sub(1, P8, day="saturday")])
        table = next(t for t in run.snapshot["timetables"] if t["trips"])
        self.assertEqual(table["day_type"], "saturday")
        self.assertEqual(table["valid_from"], "2026-09-10")

    def test_a_service_with_no_day_type_or_a_trip_with_no_number_is_left_out(self):
        trips = [short("7", HOUR8, service="99"), short(None, HOUR8)]
        run = Run(self, trips)
        self.assertEqual(run.status, 0, run.errors)
        self.assertEqual(run.trips(), {})
        self.assertEqual(len(run.gap("service:99")), 1)
        self.assertEqual(len(run.gap("pattern:S1-short:no-trip-number")), 1)

    def test_times_add_a_day_per_departure_offset(self):
        run = Run(self, [builders.trip("31", "U1-out", "11", 24 * 3600 + 60)])
        self.assertEqual(run.trips()[f"{URBAN}.wd.31"]["times"][0], 86460)

    def test_a_missing_pdf_file_stops_the_tool(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        args, out = builders.write_inputs(folder.name)
        errors = io.StringIO()
        with contextlib.redirect_stderr(errors), self.assertRaises(SystemExit):
            build_snapshot.main(args + ["--pdf-reference", str(Path(folder.name) / "nope")])
        self.assertIn("suburban-trips.csv", errors.getvalue())
        self.assertFalse(out.exists())


class ArrivalTest(unittest.TestCase):
    """001b: arrivals kept next to departures, each with its own day offset (NET-030, R3, R4)."""

    def test_an_arrival_and_its_departure_keep_their_own_day_offsets(self):
        trip = builders.trip("31", "U1-out", "11", 86420)
        trip["arrivals"] = [86380, trip["times"][1]]
        run = Run(self, [trip])
        self.assertEqual(run.status, 0, run.errors)
        written = run.trips()[f"{URBAN}.wd.31"]
        self.assertEqual(written["arrivals"][0], 86380)
        self.assertEqual(written["times"][0], 86420)

    def test_every_trip_has_one_arrival_per_stop_written_after_its_times(self):
        run = Run(self, [short("7", HOUR8), short("8", HOUR8 + 3600)])
        self.assertEqual(run.status, 0, run.errors)
        for kind in ("official", "derived"):
            for written in run.trips(kind).values():
                self.assertEqual(list(written), ["id", "variant_id", "source_ref", "times", "arrivals"])
                self.assertEqual(len(written["arrivals"]), len(written["times"]))


class ImportRuleTest(unittest.TestCase):
    """001b R4: passing times with a missing arrival, a missing departure, or neither (NET-030)."""

    def test_a_passing_time_without_an_arrival_gives_none(self):
        trip = builders.trip("31", "U1-out", "11", 6 * 3600)
        trip["arrivals"] = [None, trip["times"][1]]
        run = Run(self, [trip])
        self.assertEqual(run.status, 0, run.errors)
        self.assertEqual(run.trips()[f"{URBAN}.wd.31"]["arrivals"], [None, trip["times"][1]])
        self.assertEqual([g for g in run.snapshot["gaps"] if g["subject"].startswith("trip:31:")], [])

    def test_a_passing_time_without_a_departure_takes_the_arrival_and_is_recorded(self):
        trip = builders.trip("31", "U1-out", "11", 6 * 3600)
        trip["arrivals"] = list(trip["times"])
        trip["times"] = [None, trip["times"][1]]
        run = Run(self, [trip])
        self.assertEqual(run.status, 0, run.errors)
        written = run.trips()[f"{URBAN}.wd.31"]
        self.assertEqual(written["times"][0], 6 * 3600)
        self.assertEqual(written["arrivals"][0], 6 * 3600)
        self.assertEqual(len(run.gap("trip:31:departure:1")), 1)
        self.assertIn("trip:31:departure:1", run.errors)

    def test_positions_count_after_the_excluded_stop_and_its_times_are_ignored(self):
        # S1-full is a-up, b, alto, c, d; Alto de São João is excluded, so c is position 3.
        trip = builders.trip("41", "S1-full", "11", 6 * 3600)
        trip["arrivals"] = list(trip["times"])
        trip["times"][2] = None
        trip["arrivals"][2] = None
        trip["times"][3] = None
        run = Run(self, [trip])
        self.assertEqual(run.status, 0, run.errors)
        self.assertEqual(len(run.gap("trip:41:departure:3")), 1)

    def test_a_passing_time_with_neither_time_stops_the_tool(self):
        trip = builders.trip("31", "U1-out", "11", 6 * 3600)
        trip["times"] = [None, trip["times"][1]]
        trip["arrivals"] = [None, trip["times"][1]]
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        args, out = builders.write_inputs(folder.name, netex_with([trip]))
        errors = io.StringIO()
        with contextlib.redirect_stderr(errors), self.assertRaises(SystemExit):
            build_snapshot.main(args + ["--pdf-reference", str(Path(folder.name) / "pdf")])
        self.assertIn("31", errors.getvalue())
        self.assertIn("Beta", errors.getvalue())
        self.assertIn("HOW TO FIX", errors.getvalue())
        self.assertFalse(out.exists())


class ArrivalPrecedenceTest(unittest.TestCase):
    """001b R5: the PDFs verify departures only, and a replaced departure clears its arrival."""

    def test_a_difference_of_30_s_or_less_keeps_both_netex_times(self):
        run = Run(self, [short("7", HOUR8 + 30)], [sub(1, P8)])
        written = run.trips()[f"{SHORT}.wd.7"]
        self.assertEqual(written["arrivals"], written["times"])
        self.assertEqual([g for g in run.snapshot["gaps"] if ":arrival" in g["subject"]], [])

    def test_a_replaced_departure_clears_only_that_arrival_and_is_recorded(self):
        trip = short("7", HOUR8)
        trip["times"] = [28800, 28920, 29100]
        run = Run(self, [trip], [sub(1, P8)])
        written = run.trips()[f"{SHORT}.wd.7"]
        self.assertEqual(written["times"], [28800, 28920, 29040])
        self.assertEqual(written["arrivals"], [28800, 28920, None])
        self.assertEqual(len(run.gap("trip:7:arrival:3")), 1)
        self.assertEqual(run.gap("trip:7:arrival:1"), [])

    def test_an_urban_pdf_departure_clears_only_the_first_arrival(self):
        run = PrecedenceTest.urban_run(self, "05:59", "24:12")
        first = run.trips()[f"{URBAN}.wd.21"]
        self.assertEqual(first["arrivals"], [None, 21720])
        self.assertEqual(len(run.gap("trip:21:arrival:1")), 1)
        self.assertIsNone(run.trips()[f"{URBAN}.wd.22"]["arrivals"][0])

    def test_a_pdf_only_trip_has_every_arrival_unknown_and_one_gap(self):
        run = Run(self, [], [sub(4, P8)])
        self.assertEqual(run.trips()[f"{SHORT}.wd.p4"]["arrivals"], [None, None, None])
        self.assertEqual(len(run.gap("trip:p4:arrivals")), 1)

    def test_arrivals_take_no_part_in_recognising_a_renumbered_trip(self):
        first = Run(self, [short("7", HOUR8)])
        renumbered = short("70", HOUR8)
        renumbered["arrivals"] = [t - 20 for t in renumbered["times"]]
        second = Run(self, [renumbered], previous=first.snapshot)
        self.assertEqual(list(second.trips()), [f"{SHORT}.wd.7"])
        self.assertEqual(second.trips()[f"{SHORT}.wd.7"]["arrivals"], renumbered["arrivals"])


class IdentifierTest(unittest.TestCase):
    def test_the_official_id_is_variant_day_and_trip_number(self):
        self.assertIn(f"{SHORT}.wd.7", Run(self, [short("7", HOUR8)]).trips())

    def test_only_times_changing_keeps_the_id(self):
        first = Run(self, [short("7", HOUR8)])
        second = Run(self, [short("7", HOUR8 + 300)], previous=first.snapshot)
        self.assertIn(f"{SHORT}.wd.7", second.trips())

    def test_renumbered_trips_keep_their_previous_id(self):
        first = Run(self, [short("7", HOUR8)])
        second = Run(self, [short("70", HOUR8)], previous=first.snapshot)
        self.assertEqual(list(second.trips()), [f"{SHORT}.wd.7"])

    def test_a_trip_that_moves_day_type_gets_a_new_id(self):
        first = Run(self, [short("7", HOUR8)])
        second = Run(self, [short("7", HOUR8, service="10")], previous=first.snapshot)
        self.assertEqual(list(second.trips()), [f"{SHORT}.sa.7"])

    def test_a_build_with_no_previous_snapshot_works(self):
        self.assertEqual(Run(self, [short("7", HOUR8)]).status, 0)


if __name__ == "__main__":
    unittest.main()
