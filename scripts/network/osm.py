"""Reads OpenStreetMap route relations: stop positions and shapes (R5, R6)."""
from dataclasses import dataclass
import json
import math
from pathlib import Path

from identifiers import plain, slug
import report

SOURCE_ID = "osm-network"
COS_LAT = math.cos(math.radians(40.2))


@dataclass
class Relation:
    id: int
    version: int
    # plain(name) -> (name, lat, lon)
    positions: dict
    # [(lat, lon), ...]
    line: list


def xy(lat, lon):
    return lon * 111320 * COS_LAT, lat * 110540


def project(point, line):
    """(distance to `line`, index of the nearest segment, position along it from 0 to 1)."""
    px, py = xy(*point)
    best = (math.inf, 0, 0.0)
    points = [xy(*p) for p in line]
    for index, ((ax, ay), (bx, by)) in enumerate(zip(points, points[1:])):
        dx, dy = bx - ax, by - ay
        length2 = dx * dx + dy * dy
        t = 0.0 if length2 == 0 else max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / length2))
        distance = math.hypot(px - ax - t * dx, py - ay - t * dy)
        if distance < best[0] - 1e-6:
            best = (distance, index, t)
    return best


def join_ways(relation_id, ways, reporter):
    """Joins ways in member order, turning each one as needed. A break is warned about."""
    chain = []
    breaks = 0
    for index, way in enumerate(ways):
        way = list(way)
        if not chain:
            if len(ways) > 1 and way[0] in (ways[1][0], ways[1][-1]):
                way.reverse()
            chain = way
        elif way[0] == chain[-1]:
            chain += way[1:]
        elif way[-1] == chain[-1]:
            chain += list(reversed(way))[1:]
        else:
            breaks += 1
            chain += way
    if breaks:
        reporter.warn(
            f"relation:{relation_id}",
            f"OSM relation {relation_id} has {breaks} break(s) between its ways.",
            "Ways are joined in member order, and validation judges the shape.",
            SOURCE_ID,
        )
    return chain


def read_relation(folder, relation_id, expected_version, reporter):
    path = Path(folder) / f"{relation_id}.json"
    try:
        elements = json.loads(path.read_text(encoding="utf8"))["elements"]
        body = next(e for e in elements if e["type"] == "relation" and e["id"] == relation_id)
    except (OSError, ValueError, KeyError, StopIteration) as cause:
        report.stop_unreadable(path, type(cause).__name__)
    if expected_version != body.get("version"):
        reporter.warn(
            f"relation:{relation_id}:version",
            f"OSM relation {relation_id} has version {body.get('version')}, "
            f"and the configuration expects {expected_version}.",
            "Built from the file given. Review every warning, because the relation may have changed.",
            SOURCE_ID,
        )
    nodes = {e["id"]: e for e in elements if e["type"] == "node"}
    ways = {e["id"]: e["nodes"] for e in elements if e["type"] == "way"}
    positions = {}
    for member in body["members"]:
        if member["type"] == "node" and member["role"].startswith("stop"):
            node = nodes.get(member["ref"], {})
            name = node.get("tags", {}).get("name")
            if name:
                positions[plain(name)] = (name, node["lat"], node["lon"])
    way_list = [ways[m["ref"]] for m in body["members"] if m["type"] == "way" and m["role"] == ""]
    chain = join_ways(relation_id, way_list, reporter)
    line = [(nodes[i]["lat"], nodes[i]["lon"]) for i in chain if i in nodes]
    return Relation(relation_id, body.get("version"), positions, line)


def position_in(relation, name, candidates, reporter):
    """The stop's position for a variant: its own relation, else the closest of `candidates`.

    Returns (lat, lon, relation id), or None when no relation has the stop. The tolerance is
    judged by the validator (NET-003).
    """
    key = plain(name)
    if relation is not None and key in relation.positions:
        found = relation.positions[key]
        return found[1], found[2], relation.id
    options = [
        (project(c.positions[key][1:], relation.line)[0] if relation and len(relation.line) > 1 else 0.0, c.id, c)
        for c in candidates
        if key in c.positions
    ]
    options.sort(key=lambda option: option[:2])
    if not options:
        return None
    chosen = options[0][2]
    found = chosen.positions[key]
    reporter.warn(
        f"stop:{slug(name)}",
        f"OSM relation {relation.id if relation else 'of this direction'} lacks {name}.",
        f"Uses the position from relation {chosen.id} of the same direction.",
        SOURCE_ID,
    )
    return found[1], found[2], chosen.id


def representative(name, relations):
    """The arithmetic mean of the stop's distinct positions (R5), or None."""
    key = plain(name)
    points = sorted({r.positions[key][1:] for r in relations if key in r.positions})
    if not points:
        return None
    return (
        round(sum(p[0] for p in points) / len(points), 7),
        round(sum(p[1] for p in points) / len(points), 7),
    )


def cut(line, first, last):
    """The part of `line` between two stop positions as [[lon, lat], ...], or [] if impossible."""
    if len(line) < 2:
        return []
    _, start_index, start_t = project(first, line)
    _, end_index, end_t = project(last, line)
    if (end_index, end_t) <= (start_index, start_t):
        return []
    points = [first] + line[start_index + 1 : end_index + 1] + [last]
    shape = []
    for lat, lon in points:
        point = [lon, lat]
        if not shape or shape[-1] != point:
            shape.append(point)
    return shape
