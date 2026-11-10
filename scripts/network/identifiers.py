"""Stable identifiers built from stable parts (R7). Consumers treat them as opaque."""
import json
from pathlib import Path
import re
import unicodedata

import report


def plain(text):
    """Lowercase ASCII words of `text`, without diacritics."""
    decomposed = unicodedata.normalize("NFKD", text)
    ascii_only = "".join(c for c in decomposed if not unicodedata.combining(c))
    return re.sub(r"[^a-z0-9]+", " ", ascii_only.lower()).strip()


def slug(text):
    return plain(text).replace(" ", "-")


def stop_id(name, aliases):
    return aliases.get(name, slug(name))


def variant_id(line, origin, destination, aliases):
    return f"{line}-{stop_id(origin, aliases)}-{stop_id(destination, aliases)}"


def trip_id(variant, day_code, source_ref):
    return f"{variant}.{day_code}.{source_ref}"


def previous_official_trips(path):
    """Trips of the committed snapshot: {(variant, day type, times): id}, and all their ids."""
    path = Path(path)
    if not path.exists():
        return {}, set()
    try:
        snapshot = json.loads(path.read_text(encoding="utf8"))
    except (OSError, ValueError) as cause:
        report.stop_unreadable(path, type(cause).__name__)
    by_content = {}
    identifiers = set()
    for table in snapshot.get("timetables", []):
        if table.get("kind") == "official":
            for trip in table["trips"]:
                by_content[(trip["variant_id"], table["day_type"], tuple(trip["times"]))] = trip["id"]
                identifiers.add(trip["id"])
    return by_content, identifiers


def assign_trip_ids(trips, day_codes, previous_path):
    """Sets each trip's id. A renumbered trip keeps the id of the same variant, day and times."""
    by_content, known = previous_official_trips(previous_path)
    for trip in trips:
        trip["id"] = trip_id(trip["variant"], day_codes[trip["day_type"]], trip["source_ref"])
    taken = {trip["id"] for trip in trips}
    for trip in trips:
        if trip["id"] in known:
            continue
        old = by_content.get((trip["variant"], trip["day_type"], tuple(trip["times"])))
        if old is not None and old not in taken:
            trip["id"] = old
            taken.add(old)
