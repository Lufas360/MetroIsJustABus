"""The offline network tool (feature 001): geometry, warnings and when it stops."""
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


def run(args):
    """Runs the tool; returns (exit status, stderr)."""
    errors = io.StringIO()
    with contextlib.redirect_stderr(errors):
        try:
            status = build_snapshot.main(args)
        except SystemExit as stop:
            status = stop.code
    return status or 0, errors.getvalue()


class Build:
    def __init__(self, test, netex=None, relations=None, config=None, extra=("--no-timetables",)):
        folder = tempfile.TemporaryDirectory()
        test.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.args, self.out = builders.write_inputs(self.folder, netex, relations, config)
        self.args += list(extra)
        self.status, self.errors = run(self.args)
        self.snapshot = json.loads(self.out.read_text(encoding="utf8")) if self.out.exists() else None

    def variant(self, variant_id):
        return next(v for v in self.snapshot["variants"] if v["id"] == variant_id)

    def gap(self, subject):
        return [g for g in self.snapshot["gaps"] if g["subject"] == subject]


class GeometryTest(unittest.TestCase):
    def test_lines_stops_and_variants_are_built(self):
        build = Build(self)
        self.assertEqual(build.status, 0, build.errors)
        self.assertEqual(build.snapshot["schema_version"], 2)
        self.assertEqual([l["id"] for l in build.snapshot["lines"]], ["S1", "U1"])
        self.assertEqual(build.snapshot["lines"][0]["name"], "Suburbano 1")
        self.assertEqual(build.snapshot["timetables"], [])
        self.assertEqual(
            sorted(v["id"] for v in build.snapshot["variants"]),
            ["S1-alpha-delta", "S1-alpha-gamma", "S1-delta-alpha", "U1-beta-gamma", "U1-gamma-beta"],
        )

    def test_a_line_colour_gets_a_leading_hash(self):
        self.assertEqual(Build(self).snapshot["lines"][0]["color"], "#0080FF")

    def test_configured_colours_override_netex_without_changing_other_lines(self):
        config = builders.default_config()
        config["line_colours"] = {"S1": "#014A99"}
        build = Build(self, config=config)
        self.assertEqual(build.status, 0, build.errors)
        self.assertEqual(
            {line["id"]: line["color"] for line in build.snapshot["lines"]},
            {"S1": "#014A99", "U1": "#2B6CC4"},
        )

    def test_embedded_snapshot_uses_the_configured_palette(self):
        config = json.loads((ROOT / "data/network/build-config.json").read_text(encoding="utf-8"))
        path = ROOT / "services/core-api/data/network/snapshot.json"
        snapshot = json.loads(path.read_text(encoding="utf-8"))
        self.assertEqual(
            {line["id"]: line["color"] for line in snapshot["lines"]},
            config["line_colours"],
        )

    def test_ways_join_in_either_orientation_into_one_shape(self):
        build = Build(self)
        shape = build.variant("S1-alpha-delta")["shape"]
        lats = [lat for _, lat in shape]
        self.assertEqual(lats, sorted(lats))
        self.assertAlmostEqual(lats[0], 40.10)
        self.assertAlmostEqual(lats[-1], 40.13)
        self.assertEqual(build.gap("relation:1001"), [])

    def test_a_break_in_a_relation_warns_and_still_produces_a_result(self):
        relations = builders.default_relations()
        body = relations[1001]
        way = next(e for e in body["elements"] if e["type"] == "way")
        way["nodes"] = way["nodes"][:-1]
        build = Build(self, relations=relations)
        self.assertEqual(build.status, 0, build.errors)
        self.assertIn("relation:1001", build.errors)
        self.assertEqual(len(build.gap("relation:1001")), 1)
        self.assertIsNotNone(build.snapshot)

    def test_the_shape_is_cut_between_the_first_and_last_stop_of_a_short_trip(self):
        shape = Build(self).variant("S1-alpha-gamma")["shape"]
        self.assertAlmostEqual(shape[0][1], 40.10)
        self.assertAlmostEqual(shape[-1][1], 40.12)

    def test_the_representative_coordinate_is_the_mean_of_distinct_positions(self):
        stops = {s["id"]: s for s in Build(self).snapshot["stops"]}
        self.assertAlmostEqual(stops["beta"]["lon"], (-8.40 - 8.4002) / 2)
        self.assertAlmostEqual(stops["beta"]["lat"], 40.11)

    def test_a_missing_stop_borrows_the_closest_position_of_the_same_direction(self):
        build = Build(self)
        beta = next(s for s in build.variant("S1-delta-alpha")["stops"] if s["stop_id"] == "beta")
        self.assertEqual(beta["relation"], 1003)
        self.assertAlmostEqual(beta["lon"], -8.4002)
        self.assertEqual(len(build.gap("stop:beta")), 1)

    def test_with_no_position_the_file_is_written_with_null_and_a_warning(self):
        relations = builders.default_relations()
        del relations[1003]
        config = builders.default_config()
        config["relations"]["U1"]["inbound"] = 1002
        config["relation_versions"].pop("1003")
        build = Build(self, relations=relations, config=config)
        self.assertEqual(build.status, 0, build.errors)
        beta = next(s for s in build.variant("S1-delta-alpha")["stops"] if s["stop_id"] == "beta")
        self.assertIsNone(beta["lat"])
        self.assertIsNone(beta["relation"])
        self.assertIn("stop:beta", build.errors)

    def test_asc_and_desc_stops_merge(self):
        ids = [s["id"] for s in Build(self).snapshot["stops"]]
        self.assertEqual(ids.count("alpha"), 1)
        self.assertNotIn("alpha-asc", ids)

    def test_alto_is_removed_and_listed_as_a_gap(self):
        build = Build(self)
        self.assertNotIn("alto-de-sao-joao", [s["id"] for s in build.snapshot["stops"]])
        self.assertEqual(len(build.gap("stop:alto-de-sao-joao")), 1)

    def test_a_different_netex_or_relation_version_warns_and_still_builds(self):
        config = builders.default_config()
        config["netex_sha1"] = "0" * 40
        config["relation_versions"]["1001"] = 99
        build = Build(self, config=config)
        self.assertEqual(build.status, 0, build.errors)
        self.assertEqual(len(build.gap("netex:checksum")), 1)
        self.assertEqual(len(build.gap("relation:1001:version")), 1)

    def test_a_gap_id_is_its_subject_and_a_seeded_gap_is_not_duplicated(self):
        config = builders.default_config()
        config["gaps"] = [
            {
                "id": "stop:alto-de-sao-joao",
                "subject": "stop:alto-de-sao-joao",
                "description": "Seeded",
                "handling": "Seeded",
                "source_id": "netex-metro-mondego",
            }
        ]
        build = Build(self, config=config)
        self.assertIn("stop:alto-de-sao-joao", build.errors)
        gaps = build.gap("stop:alto-de-sao-joao")
        self.assertEqual([g["description"] for g in gaps], ["Seeded"])
        self.assertTrue(all(g["id"] == g["subject"] for g in build.snapshot["gaps"]))

    def test_a_direction_with_no_relation_warns_and_writes_an_empty_shape(self):
        config = builders.default_config()
        del config["relations"]["U1"]["inbound"]
        build = Build(self, config=config)
        self.assertEqual(build.status, 0, build.errors)
        self.assertEqual(build.variant("U1-gamma-beta")["shape"], [])
        self.assertEqual(len(build.gap("variant:U1-gamma-beta:shape")), 1)

    def test_a_terminus_with_no_position_warns_and_writes_an_empty_shape(self):
        relations = builders.default_relations()
        for body in relations.values():
            for element in body["elements"]:
                if element.get("tags", {}).get("name") == "Delta":
                    element["tags"]["name"] = "Omega"
        build = Build(self, relations=relations)
        self.assertEqual(build.status, 0, build.errors)
        self.assertEqual(build.variant("S1-alpha-delta")["shape"], [])

    def test_a_line_with_no_configured_name_uses_its_id_with_a_warning(self):
        config = builders.default_config()
        del config["line_names"]["U1"]
        build = Build(self, config=config)
        self.assertEqual(build.snapshot["lines"][1]["name"], "U1")
        self.assertEqual(len(build.gap("line:U1:name")), 1)

    def test_identifiers_use_ascii_slugs(self):
        netex = builders.default_netex()
        netex["stops"]["d"] = "Lousã - Estação"
        relations = builders.default_relations()
        for body in relations.values():
            for element in body["elements"]:
                if element.get("tags", {}).get("name") == "Delta":
                    element["tags"]["name"] = "Lousã - Estação"
        build = Build(self, netex=netex, relations=relations)
        self.assertIn("lousa-estacao", [s["id"] for s in build.snapshot["stops"]])
        self.assertIn("S1-alpha-lousa-estacao", [v["id"] for v in build.snapshot["variants"]])

    def test_a_stop_alias_keeps_the_old_identifier(self):
        config = builders.default_config()
        config["stop_aliases"] = {"Beta": "old-beta"}
        self.assertIn("old-beta", [s["id"] for s in Build(self, config=config).snapshot["stops"]])

    def test_a_result_invalid_under_net_004_is_still_written(self):
        """A stop far from its shape: only the validator judges that."""
        relations = builders.default_relations()
        for element in relations[1001]["elements"]:
            if element.get("tags", {}).get("name") == "Beta":
                element["lon"] = -8.31
        build = Build(self, relations=relations)
        self.assertEqual(build.status, 0, build.errors)
        self.assertIsNotNone(build.snapshot)

    def test_two_builds_are_byte_identical(self):
        first = Build(self)
        run(first.args)
        again = first.out.read_bytes()
        second = Build(self)
        self.assertEqual(again, second.out.read_bytes())


class SourceRecordTest(unittest.TestCase):
    def test_the_readable_record_lists_datasets_gaps_area_and_tolerance(self):
        config = builders.default_config()
        config["gaps"] = [
            {
                "id": "calendar:end-date",
                "subject": "calendar:end-date",
                "description": "The NeTEx calendar ends.",
                "handling": "No end date.",
                "source_id": "netex-metro-mondego",
            }
        ]
        build = Build(self, config=config)
        record = build.out.with_name("SOURCES.md").read_text(encoding="utf8")
        for source in build.snapshot["sources"]:
            self.assertIn(source["title"], record)
            self.assertIn(source["licence"], record)
            self.assertIn(source["prepared_by"], record)
        for gap in build.snapshot["gaps"]:
            self.assertIn(gap["subject"], record)
            self.assertIn(gap["handling"], record)
        self.assertIn("The NeTEx calendar ends.", record)
        self.assertIn("40.0", record)
        self.assertIn("10 m", record)

    def test_the_readable_record_states_the_configured_tolerance(self):
        config = builders.default_config()
        config["shape_tolerance_m"] = 25
        record = Build(self, config=config).out.with_name("SOURCES.md").read_text(encoding="utf8")
        self.assertIn("25 m", record)

    def test_the_readable_record_is_byte_identical_between_builds(self):
        first = Build(self).out.with_name("SOURCES.md").read_bytes()
        second = Build(self).out.with_name("SOURCES.md").read_bytes()
        self.assertEqual(first, second)


ARRIVAL_STATEMENT = (
    "Arrivals come from ArrivalTime with ArrivalDayOffset, and departures from DepartureTime with "
    "DepartureDayOffset. The PDFs publish one time per stop and are compared with departures only (001b)."
)


class ArrivalSourceRecordTest(unittest.TestCase):
    """001b NET-042, SC-016: where arrivals come from, and every unknown one, in the record."""

    def test_the_netex_method_ends_with_the_arrival_statement(self):
        build = Build(self)
        netex = next(s for s in build.snapshot["sources"] if s["id"] == "netex-metro-mondego")
        self.assertTrue(netex["method"].endswith(ARRIVAL_STATEMENT), netex["method"])
        record = build.out.with_name("SOURCES.md").read_text(encoding="utf8")
        self.assertIn(ARRIVAL_STATEMENT, record)

    def test_the_readable_record_lists_every_arrival_gap(self):
        sys.path.insert(0, str(Path(__file__).resolve().parent))
        from test_network_timetables import HOUR8, P8, Run, short, sub

        no_departure = builders.trip("31", "U1-out", "11", 6 * 3600)
        no_departure["arrivals"] = list(no_departure["times"])
        no_departure["times"] = [None, no_departure["times"][1]]
        replaced = short("7", HOUR8)
        replaced["times"] = [28800, 28920, 29100]
        run = Run(self, [no_departure, replaced], [sub(1, P8), sub(4, ("10:00", "10:02", "10:04"))])
        self.assertEqual(run.status, 0, run.errors)
        record = run.out.with_name("SOURCES.md").read_text(encoding="utf8")
        for subject in ("trip:31:departure:1", "trip:7:arrival:3", "trip:p4:arrivals"):
            self.assertIn(f"| {subject} |", record)


class UnreadableInputTest(unittest.TestCase):
    def assert_stops(self, status, errors, out, item):
        self.assertNotEqual(status, 0)
        self.assertFalse(out.exists())
        for section in ("FAILED:", "WHY:", "HOW TO FIX:"):
            self.assertIn(section, errors)
        self.assertIn(item, errors)
        for word in (".py", "Traceback", "def "):
            self.assertNotIn(word, errors)

    def inputs(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        return builders.write_inputs(folder.name), Path(folder.name)

    def test_a_missing_netex_file_stops_the_tool(self):
        (args, out), folder = self.inputs()
        (folder / "netex.zip").unlink()
        status, errors = run(args + ["--no-timetables"])
        self.assert_stops(status, errors, out, "netex.zip")

    def test_a_corrupt_netex_file_stops_the_tool(self):
        (args, out), folder = self.inputs()
        (folder / "netex.zip").write_bytes(b"not a zip")
        status, errors = run(args + ["--no-timetables"])
        self.assert_stops(status, errors, out, "netex.zip")

    def test_a_missing_relation_file_stops_the_tool(self):
        (args, out), folder = self.inputs()
        (folder / "osm" / "1001.json").unlink()
        status, errors = run(args + ["--no-timetables"])
        self.assert_stops(status, errors, out, "1001.json")

    def test_an_unreadable_configuration_stops_the_tool(self):
        (args, out), folder = self.inputs()
        (folder / "config.json").write_text("{", encoding="utf8")
        status, errors = run(args + ["--no-timetables"])
        self.assert_stops(status, errors, out, "config.json")


if __name__ == "__main__":
    unittest.main()
