"""R12: the denser demo timetable derived from the official one, always labelled."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))

from test_network_timetables import HOUR8, Run, short  # noqa: E402

SHORT = "S1-alpha-gamma"
WINDOW = 600


def empty_window(trips):
    """Whether a 10-minute window, sliding by 60 s over the service period, has no trip."""
    spans = [(t["times"][0], t["times"][-1]) for t in trips]
    start, end = min(a for a, _ in spans), max(b for _, b in spans)
    return any(
        not any(a < w + WINDOW and b > w for a, b in spans)
        for w in range(start, end - WINDOW + 1, 60)
    )


class DerivedTest(unittest.TestCase):
    def run_two(self, gap):
        trips = [short("1", HOUR8), short("2", HOUR8 + gap)]
        return Run(self, trips)

    def test_every_official_trip_is_kept_with_a_d0_id_and_its_number(self):
        run = self.run_two(300)
        derived = run.trips("derived")
        for number in ("1", "2"):
            trip = derived[f"{SHORT}.wd.{number}.d0"]
            self.assertEqual(trip["source_ref"], number)

    def test_an_inserted_trip_is_at_the_midpoint_with_the_earlier_running_times(self):
        run = self.run_two(300)
        inserted = run.trips("derived")[f"{SHORT}.wd.1.d1"]
        self.assertEqual(inserted["times"], [HOUR8 + 150, HOUR8 + 270, HOUR8 + 390])
        self.assertIsNone(inserted["source_ref"])

    def test_at_least_one_round_always_runs(self):
        run = self.run_two(300)
        self.assertEqual(len(run.trips("derived")), 3)
        self.assertGreater(len(run.trips("derived")), len(run.trips("official")))

    def test_insertions_are_numbered_in_time_order_after_the_earlier_official_trip(self):
        run = self.run_two(3600)
        derived = sorted(run.trips("derived").values(), key=lambda t: t["times"][0])
        ids = [t["id"] for t in derived if t["id"].startswith(f"{SHORT}.wd.1.")]
        self.assertEqual(ids[0], f"{SHORT}.wd.1.d0")
        self.assertEqual(ids[1:], [f"{SHORT}.wd.1.d{n}" for n in range(1, len(ids))])

    def test_rounds_repeat_until_no_window_is_empty(self):
        run = self.run_two(3600)
        self.assertEqual(run.status, 0, run.errors)
        self.assertFalse(empty_window(list(run.trips("derived").values())))
        self.assertEqual(run.gap("derived:S1:working_day:density"), [])

    def test_after_four_rounds_with_a_window_empty_it_warns_and_still_writes(self):
        run = self.run_two(12 * 3600)
        self.assertEqual(run.status, 0, run.errors)
        self.assertTrue(empty_window(list(run.trips("derived").values())))
        self.assertEqual(len(run.gap("derived:S1:working_day:density")), 1)
        self.assertIn("derived:S1:working_day:density", run.errors)

    def test_lines_and_stop_sequences_are_unchanged(self):
        run = self.run_two(1800)
        variants = {t["variant_id"] for t in run.trips("derived").values()}
        self.assertEqual(variants, {SHORT})
        for trip in run.trips("derived").values():
            self.assertEqual(len(trip["times"]), 3)

    def test_the_timetable_is_labelled_and_has_a_method(self):
        run = self.run_two(300)
        table = next(t for t in run.snapshot["timetables"] if t["kind"] == "derived")
        self.assertEqual(table["id"], "S1.wd.derived")
        self.assertEqual(table["valid_from"], "2026-09-10")
        self.assertEqual(table["source_id"], "derived-demo")
        source = next(s for s in run.snapshot["sources"] if s["id"] == "derived-demo")
        self.assertTrue(source["method"])
        self.assertEqual(source["licence"], "not stated")
        self.assertEqual(source["retrieved_on"], "2026-11-09")


if __name__ == "__main__":
    unittest.main()
