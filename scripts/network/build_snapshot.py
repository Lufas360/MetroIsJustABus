#!/usr/bin/env python3
"""Builds the network snapshot from the NeTEx, OpenStreetMap and the PDF values (feature 001).

A disagreement between sources never stops the tool: it prints a warning and is recorded in
the source record. The tool stops only when an input cannot be read. It does not check NET-004:
the validator in core-api does, and its test of the embedded snapshot in CI is the gate.
"""
import argparse
import json
from pathlib import Path
import sys

import derive
from emit import render, render_sources, write_file
from identifiers import assign_trip_ids, plain, slug, stop_id, variant_id
import netex
import osm
import precedence
from report import Reporter, stop_unreadable

ROOT = Path(__file__).resolve().parents[2]
SOURCE_FIELDS = (
    "id", "title", "source", "url", "checksum", "retrieved_on", "licence", "attribution",
    "prepared_by", "method",
)


def read_config(path):
    try:
        return json.loads(Path(path).read_text(encoding="utf8"))
    except (OSError, ValueError) as cause:
        stop_unreadable(path, type(cause).__name__)


def read_relations(config, folder, reporter):
    """All relations of the configuration, by id."""
    relations = {}
    for directions in config["relations"].values():
        for relation_id in directions.values():
            if relation_id not in relations:
                expected = config["relation_versions"].get(str(relation_id))
                relations[relation_id] = osm.read_relation(folder, relation_id, expected, reporter)
    return relations


def source_records(config, data, relations):
    records = []
    for source in config["sources"]:
        record = {field: source.get(field) for field in SOURCE_FIELDS}
        if source["id"] == netex.SOURCE_ID:
            record["checksum"] = f"sha1:{data.sha1}"
            # 001b NET-042: where arrivals come from, appended to the configured method.
            record["method"] = " ".join(part for part in (record["method"], netex.ARRIVAL_METHOD) if part)
        elif source["id"] == osm.SOURCE_ID:
            versions = ",".join(f"{r.id}@{r.version}" for r in sorted(relations.values(), key=lambda r: r.id))
            record["checksum"] = f"relation-versions:{versions}"
        records.append(record)
    return records


def build_variant(pattern, config, relations, reporter, aliases):
    """One route variant with its positions and shape."""
    identifier = variant_id(pattern.line, pattern.stops[0], pattern.stops[-1], aliases)
    relation_id = config["relations"].get(pattern.line, {}).get(pattern.direction)
    relation = relations.get(relation_id)
    others = [
        relations[directions[pattern.direction]]
        for directions in config["relations"].values()
        if pattern.direction in directions and directions[pattern.direction] != relation_id
    ]
    others = sorted({r.id: r for r in others}.values(), key=lambda r: r.id)
    stops = []
    positions = []
    for name in pattern.stops:
        found = osm.position_in(relation, name, others, reporter)
        if found is None:
            reporter.warn(
                f"stop:{slug(name)}",
                f"No OSM relation of this direction has a position for {name}, on {identifier}.",
                "Written with no position, which validation refuses.",
                osm.SOURCE_ID,
            )
        positions.append(found)
        lat, lon, used = found if found else (None, None, None)
        stops.append({"stop_id": stop_id(name, aliases), "lat": lat, "lon": lon, "relation": used})
    shape = []
    if relation is None:
        outcome = f"{pattern.line} {pattern.direction} has no relation in the configuration."
    elif positions[0] is None or positions[-1] is None:
        outcome = f"A terminus of {identifier} has no position."
    else:
        outcome = None
        shape = osm.cut(relation.line, positions[0][:2], positions[-1][:2])
    if outcome is None and not shape:
        outcome = f"The shape of {identifier} could not be cut between its termini."
    if outcome:
        reporter.warn(
            f"variant:{identifier}:shape",
            outcome,
            "Written with an empty shape, which validation refuses.",
            osm.SOURCE_ID,
        )
    return {
        "id": identifier,
        "line_id": pattern.line,
        "direction": pattern.direction,
        "shape": shape,
        "stops": stops,
    }


def build_geometry(config, data, relations, reporter):
    """Lines, stops and variants."""
    aliases = config["stop_aliases"]
    variants = {}
    names = set()
    for pattern in data.patterns:
        identifier = variant_id(pattern.line, pattern.stops[0], pattern.stops[-1], aliases)
        names.update(pattern.stops)
        if identifier in variants:
            continue
        variants[identifier] = build_variant(pattern, config, relations, reporter, aliases)

    all_relations = sorted(relations.values(), key=lambda r: r.id)
    stops = []
    for name in names:
        position = osm.representative(name, all_relations)
        lat, lon = position if position else (None, None)
        stops.append({"id": stop_id(name, aliases), "name": name, "lat": lat, "lon": lon})

    known = {plain(name): name for name in names}
    for relation in all_relations:
        for key, (osm_name, _, _) in sorted(relation.positions.items()):
            if key not in known:
                reporter.warn(
                    f"stop:{slug(osm_name)}",
                    f"OSM has the stop {osm_name}, and the NeTEx and the PDFs do not.",
                    "Not added.",
                    osm.SOURCE_ID,
                )
            elif known[key] != osm_name:
                reporter.warn(
                    f"stop:{slug(known[key])}:name",
                    f"OSM names the stop {osm_name!r}, and the NeTEx names it {known[key]!r}.",
                    "The NeTEx name is kept.",
                    osm.SOURCE_ID,
                )

    lines = []
    line_colours = config.get("line_colours", {})
    for line in sorted({p.line for p in data.patterns}):
        name = config["line_names"].get(line)
        if name is None:
            reporter.warn(
                f"line:{line}:name",
                f"The configuration has no name for line {line}.",
                "The line uses its id as its name.",
                netex.SOURCE_ID,
            )
            name = line
        colour = line_colours.get(line, data.colours.get(line, ""))
        lines.append({"id": line, "code": line, "name": name, "color": colour})
    return (
        lines,
        sorted(stops, key=lambda s: s["id"]),
        [variants[identifier] for identifier in sorted(variants)],
    )


def build_timetables(config, trips):
    """One official timetable per line and day type, in stable order."""
    tables = {}
    for trip in trips:
        tables.setdefault((trip["line"], trip["day_type"]), []).append(trip)
    result = []
    for (line, day_type), group in sorted(tables.items()):
        code = config["day_codes"][day_type]
        result.append(
            {
                "id": f"{line}.{code}.official",
                "line_id": line,
                "day_type": day_type,
                "kind": "official",
                "valid_from": config["official_valid_from"],
                "source_id": netex.SOURCE_ID,
                "trips": [
                    {
                        "id": t["id"],
                        "variant_id": t["variant"],
                        "source_ref": t["source_ref"],
                        "times": t["times"],
                        "arrivals": t["arrivals"],
                    }
                    for t in sorted(group, key=lambda t: (t["times"][0], t["id"]))
                ],
            }
        )
    return result


def build(args):
    config = read_config(args.config)
    reporter = Reporter(config["gaps"])
    data = netex.read(args.netex, config, reporter)
    relations = read_relations(config, args.osm_dir, reporter)
    lines, stops, variants = build_geometry(config, data, relations, reporter)
    timetables = []
    if not args.no_timetables:
        pdf = precedence.read_values(args.pdf_reference)
        trips = precedence.official_trips(config, data, pdf, reporter)
        assign_trip_ids(trips, config["day_codes"], args.out)
        timetables = build_timetables(config, trips)
        timetables += derive.derived_timetables(config, timetables, trips, reporter)
    snapshot = {
        "schema_version": 2,
        "snapshot_date": config["snapshot_date"],
        "area": config["area"],
        "shape_tolerance_m": config["shape_tolerance_m"],
        "sources": source_records(config, data, relations)
        + ([derive.source_record(config)] if not args.no_timetables else []),
        "gaps": reporter.sorted_gaps(),
        "lines": lines,
        "stops": stops,
        "variants": variants,
        "timetables": timetables,
    }
    write_file(args.out, render(snapshot))
    write_file(Path(args.out).with_name("SOURCES.md"), render_sources(snapshot))
    return 0


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--netex", required=True, help="the NeTEx zip, kept outside the repository")
    parser.add_argument("--osm-dir", required=True, help="folder with one {relation_id}.json per relation")
    parser.add_argument("--config", default=str(ROOT / "data/network/build-config.json"))
    parser.add_argument("--out", default=str(ROOT / "services/core-api/data/network/snapshot.json"))
    parser.add_argument("--pdf-reference", default=str(ROOT / "data/network/pdf-reference"))
    parser.add_argument("--no-timetables", action="store_true", help="geometry only (NET-023)")
    return build(parser.parse_args(argv))


if __name__ == "__main__":
    sys.exit(main())
