"""Small inputs for the network tool: a NeTEx zip, OSM relation files and a configuration."""
import copy
import csv
import hashlib
import json
from pathlib import Path
import zipfile

NS = "http://www.netex.org.uk/netex"
CONFIG = Path(__file__).with_name("config.json")
# A zip records when each entry was written, so the same content needs a fixed time to get the same SHA-1.
ZIP_ENTRY_TIME = (2026, 1, 1, 0, 0, 0)


def key_list(pairs):
    items = "".join(
        f"<KeyValue><Key>{k}</Key><Value>{v}</Value></KeyValue>" for k, v in pairs.items()
    )
    return f"<keyList>{items}</keyList>"


def default_netex():
    """Two lines. S1 has a full and a short outbound variant and an inbound one."""
    return {
        "stops": {
            "a-up": "Alpha (asc)",
            "a-down": "Alpha (desc)",
            "b": "Beta",
            "alto": "Alto de São João",
            "c": "Gamma",
            "d": "Delta",
        },
        "lines": {"L1": ("S1", "Azul", "0080FF"), "L2": ("U1", "Azul", "2B6CC4")},
        "patterns": {
            "S1-full": ("L1", "outbound", ["a-up", "b", "alto", "c", "d"]),
            "S1-short": ("L1", "outbound", ["a-up", "b", "c"]),
            "S1-back": ("L1", "inbound", ["d", "c", "b", "a-down"]),
            "U1-back": ("L2", "inbound", ["c", "b"]),
            "U1-out": ("L2", "outbound", ["b", "c"]),
        },
        "trips": [],
    }


def trip(trip_id, pattern, service, start, step=120, netex=None):
    """A trip of `pattern` with a time every `step` seconds from `start`."""
    count = len((netex or default_netex())["patterns"][pattern][2])
    return {
        "id": trip_id,
        "pattern": pattern,
        "service": service,
        "times": [start + step * i for i in range(count)],
    }


def clock(seconds):
    days, rest = divmod(seconds, 86400)
    return f"{rest // 3600:02d}:{rest % 3600 // 60:02d}:{rest % 60:02d}", days


def netex_xml(data):
    parts = [f'<PublicationDelivery xmlns="{NS}">']
    for stop_id, name in data["stops"].items():
        parts.append(f'<ScheduledStopPoint id="{stop_id}"><Name>{name}</Name></ScheduledStopPoint>')
    for line_id, (name, short, colour) in data["lines"].items():
        parts.append(
            f'<Line id="{line_id}"><Name>{name}</Name><ShortName>{short}</ShortName>'
            f"<Presentation><Colour>{colour}</Colour></Presentation></Line>"
        )
    for pattern_id, (line, direction, stops) in data["patterns"].items():
        parts.append(
            f'<Route id="route-{pattern_id}"><LineRef ref="{line}"/>'
            f"<DirectionType>{direction}</DirectionType></Route>"
        )
        points = "".join(
            f'<StopPointInJourneyPattern id="{pattern_id}-{i}" order="{i + 1}">'
            f'<ScheduledStopPointRef ref="{stop}"/></StopPointInJourneyPattern>'
            for i, stop in enumerate(stops)
        )
        parts.append(
            f'<ServiceJourneyPattern id="{pattern_id}"><RouteRef ref="route-{pattern_id}"/>'
            f"<pointsInSequence>{points}</pointsInSequence></ServiceJourneyPattern>"
        )
    for service in sorted({t["service"] for t in data["trips"]}):
        parts.append(f'<DayType id="day-{service}">{key_list({"gtfs:service_id": service})}</DayType>')
    for t in data["trips"]:
        keys = {} if t["id"] is None else {"gtfs:trip_id": t["id"]}
        passing = ""
        # Without "arrivals", each arrival equals its departure, as in the real export (001b R4).
        # None in "times" or "arrivals" writes no element for that time.
        arrivals = t.get("arrivals", t["times"])
        for i, (seconds, arrival) in enumerate(zip(t["times"], arrivals)):
            elements = ""
            if arrival is not None:
                text, offset = clock(arrival)
                elements += f"<ArrivalTime>{text}</ArrivalTime><ArrivalDayOffset>{offset}</ArrivalDayOffset>"
            if seconds is not None:
                text, offset = clock(seconds)
                elements += f"<DepartureTime>{text}</DepartureTime><DepartureDayOffset>{offset}</DepartureDayOffset>"
            passing += (
                f'<TimetabledPassingTime><StopPointInJourneyPatternRef ref="{t["pattern"]}-{i}"/>'
                f"{elements}</TimetabledPassingTime>"
            )
        parts.append(
            f'<ServiceJourney id="sj-{t["id"]}">{key_list(keys)}'
            f'<ServiceJourneyPatternRef ref="{t["pattern"]}"/>'
            f'<dayTypes><DayTypeRef ref="day-{t["service"]}"/></dayTypes>'
            f"<passingTimes>{passing}</passingTimes></ServiceJourney>"
        )
    parts.append("</PublicationDelivery>")
    return "".join(parts)


def relation(relation_id, version, line_lon, stops, split=True):
    """A relation along a meridian: `stops` are (name, lat), and the road runs through them."""
    lats = [lat for _, lat in stops]
    road = [(lat, line_lon) for lat in lats]
    # A point between each pair, so that shapes have nodes that are not stops.
    full = []
    for i, point in enumerate(road):
        full.append(point)
        if i + 1 < len(road):
            full.append(((point[0] + road[i + 1][0]) / 2, line_lon))
    nodes = [
        {"type": "node", "id": relation_id * 100 + i, "lat": lat, "lon": lon}
        for i, (lat, lon) in enumerate(full)
    ]
    ids = [n["id"] for n in nodes]
    stop_nodes = [
        {
            "type": "node",
            "id": relation_id * 1000 + i,
            "lat": lat,
            "lon": line_lon,
            "tags": {"name": name},
        }
        for i, (name, lat) in enumerate(stops)
    ]
    middle = len(ids) // 2 if split else len(ids) - 1
    # The second way runs against the direction of travel.
    ways = [
        {"type": "way", "id": relation_id * 10 + 1, "nodes": ids[: middle + 1]},
        {"type": "way", "id": relation_id * 10 + 2, "nodes": list(reversed(ids[middle:]))},
    ]
    members = [{"type": "node", "ref": n["id"], "role": "stop"} for n in stop_nodes]
    members += [{"type": "way", "ref": w["id"], "role": ""} for w in ways]
    return {
        "elements": nodes
        + stop_nodes
        + ways
        + [{"type": "relation", "id": relation_id, "version": version, "members": members, "tags": {}}]
    }


def default_relations():
    alpha, beta, gamma, delta = 40.10, 40.11, 40.12, 40.13
    return {
        1001: relation(1001, 1, -8.40, [("Alpha", alpha), ("Beta", beta), ("Gamma", gamma), ("Delta", delta)]),
        # The inbound S1 relation lacks Beta, which U1 inbound provides.
        1002: relation(1002, 1, -8.4002, [("Delta", delta), ("Gamma", gamma), ("Alpha", alpha)]),
        1003: relation(1003, 1, -8.4002, [("Gamma", gamma), ("Beta", beta)]),
        1004: relation(1004, 1, -8.40, [("Beta", beta), ("Gamma", gamma)]),
    }


def default_config():
    return json.loads(CONFIG.read_text(encoding="utf8"))


def suburban_rows(day, origin, destination, position, stops):
    """Rows of the suburban CSV for one PDF trip: `stops` are (name, "HH:MM")."""
    return [[day, origin, destination, position, stop, time] for stop, time in stops]


def write_pdf(folder, suburban, urban):
    folder = Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    with (folder / "suburban-trips.csv").open("w", encoding="utf8", newline="") as handle:
        writer = csv.writer(handle)
        writer.writerow(["day_type", "origin", "destination", "table_position", "stop", "time"])
        writer.writerows(suburban)
    with (folder / "urban-first-last.csv").open("w", encoding="utf8", newline="") as handle:
        writer = csv.writer(handle)
        writer.writerow(["day_type", "origin", "destination", "first_departure", "last_departure"])
        writer.writerows(urban)


def write_inputs(folder, netex=None, relations=None, config=None):
    """Writes the inputs into `folder` and returns the arguments of the tool."""
    folder = Path(folder)
    netex = netex if netex is not None else default_netex()
    relations = relations if relations is not None else default_relations()
    config = copy.deepcopy(config if config is not None else default_config())
    osm_dir = folder / "osm"
    osm_dir.mkdir(parents=True, exist_ok=True)
    for relation_id, body in relations.items():
        (osm_dir / f"{relation_id}.json").write_text(json.dumps(body), encoding="utf8")
    zip_path = folder / "netex.zip"
    with zipfile.ZipFile(zip_path, "w") as archive:
        archive.writestr(zipfile.ZipInfo("metadata.jsonld", ZIP_ENTRY_TIME), "{}")
        archive.writestr(zipfile.ZipInfo("netex.xml", ZIP_ENTRY_TIME), netex_xml(netex))
    if config.get("netex_sha1") == "auto":
        config["netex_sha1"] = hashlib.sha1(zip_path.read_bytes()).hexdigest()
    config_path = folder / "config.json"
    config_path.write_text(json.dumps(config, ensure_ascii=False), encoding="utf8")
    out = folder / "out" / "snapshot.json"
    return [
        "--netex", str(zip_path),
        "--osm-dir", str(osm_dir),
        "--config", str(config_path),
        "--out", str(out),
    ], out
