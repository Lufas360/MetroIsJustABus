"""Reads the NeTEx export: lines, stop order, trips and times (R3)."""
from dataclasses import dataclass, field
import hashlib
import re
import xml.etree.ElementTree as ElementTree
import zipfile

import report

NS = "{http://www.netex.org.uk/netex}"
SOURCE_ID = "netex-metro-mondego"
# Printed with no times in the suburban PDF, which prevails (ASM-20).
EXCLUDED_STOPS = {"Alto de São João": "stop:alto-de-sao-joao"}


def q(tag):
    return NS + tag


def text(element, tag):
    child = element.find(q(tag))
    return None if child is None else child.text


def key_values(element):
    keys = element.find(q("keyList"))
    if keys is None:
        return {}
    return {text(k, "Key"): text(k, "Value") for k in keys.findall(q("KeyValue"))}


def base_name(name):
    return re.sub(r"\s*\((asc|desc)\)\s*$", "", name).strip()


@dataclass
class Pattern:
    id: str
    line: str
    direction: str
    stops: list


@dataclass
class Trip:
    source_ref: str
    pattern: Pattern
    service: str
    # (stop base name, elapsed seconds) in travel order.
    times: list = field(default_factory=list)


@dataclass
class Netex:
    sha1: str
    colours: dict
    patterns: list
    trips: list


def read_root(path):
    try:
        with open(path, "rb") as handle:
            digest = hashlib.sha1(handle.read()).hexdigest()
        with zipfile.ZipFile(path) as archive:
            with archive.open("netex.xml") as member:
                return digest, ElementTree.parse(member).getroot()
    except (OSError, KeyError, zipfile.BadZipFile, ElementTree.ParseError) as cause:
        report.stop_unreadable(path, type(cause).__name__)


def seconds(clock, offset):
    hours, minutes, secs = (int(part) for part in clock.split(":"))
    return hours * 3600 + minutes * 60 + secs + 86400 * int(offset or 0)


def read(path, config, reporter):
    digest, root = read_root(path)
    if digest != config["netex_sha1"]:
        reporter.warn(
            "netex:checksum",
            f"The NeTEx file has SHA-1 {digest}, and the configuration expects {config['netex_sha1']}.",
            "Built from the file given. Review every warning, because the export may have changed.",
            SOURCE_ID,
        )

    stop_names = {s.get("id"): text(s, "Name") for s in root.iter(q("ScheduledStopPoint"))}
    if any(base_name(n) != n for n in stop_names.values()):
        reporter.warn(
            "stop:per-direction-listings",
            "The NeTEx lists some stops once per direction, as (asc) and (desc).",
            "One stop each (NET-003).",
            SOURCE_ID,
        )

    lines = {}
    colours = {}
    for line in root.iter(q("Line")):
        name = text(line, "Name")
        lines[line.get("id")] = name
        presentation = line.find(q("Presentation"))
        colour = None if presentation is None else text(presentation, "Colour")
        colours[name] = f"#{colour}" if colour else ""

    routes = {
        r.get("id"): (lines.get(r.find(q("LineRef")).get("ref")), text(r, "DirectionType"))
        for r in root.iter(q("Route"))
        if r.find(q("LineRef")) is not None
    }

    excluded_seen = set()
    patterns = {}
    point_stop = {}
    for element in root.iter(q("ServiceJourneyPattern")):
        line, direction = routes.get(element.find(q("RouteRef")).get("ref"), (None, None))
        stops = []
        for point in element.find(q("pointsInSequence")):
            name = base_name(stop_names[point.find(q("ScheduledStopPointRef")).get("ref")])
            point_stop[point.get("id")] = name
            if name in EXCLUDED_STOPS:
                excluded_seen.add(name)
            else:
                stops.append(name)
        patterns[element.get("id")] = Pattern(element.get("id"), line, direction, stops)

    for name in sorted(excluded_seen):
        reporter.warn(
            EXCLUDED_STOPS[name],
            f"The NeTEx gives {name} times, and the suburban PDF prints it with none.",
            "Removed from variants and trips, and recorded as a gap (ASM-20).",
            SOURCE_ID,
        )

    services = {
        d.get("id"): key_values(d).get("gtfs:service_id") for d in root.iter(q("DayType"))
    }
    trips = []
    for journey in root.iter(q("ServiceJourney")):
        pattern = patterns[journey.find(q("ServiceJourneyPatternRef")).get("ref")]
        references = journey.find(q("dayTypes"))
        service = services.get(references[0].get("ref")) if len(references) else None
        times = []
        for passing in journey.find(q("passingTimes")):
            name = point_stop[passing.find(q("StopPointInJourneyPatternRef")).get("ref")]
            if name not in EXCLUDED_STOPS:
                times.append(
                    (name, seconds(text(passing, "DepartureTime"), text(passing, "DepartureDayOffset")))
                )
        trips.append(Trip(key_values(journey).get("gtfs:trip_id"), pattern, service, times))

    return Netex(digest, colours, sorted(patterns.values(), key=lambda p: p.id), trips)
