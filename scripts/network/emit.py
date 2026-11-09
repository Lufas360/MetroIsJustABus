"""Writes the snapshot: stable order, one item per line, so diffs are reviewable (R1)."""
import json
import os
from pathlib import Path


def dumps(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"))


def array(items):
    if not items:
        return "[]"
    return "[\n" + ",\n".join(dumps(item) for item in items) + "\n]"


def timetable(table):
    header = {key: value for key, value in table.items() if key != "trips"}
    return dumps(header)[:-1] + ',"trips":' + array(table["trips"]) + "}"


def render(snapshot):
    parts = []
    for key in ("schema_version", "snapshot_date", "area", "shape_tolerance_m"):
        parts.append(f"{dumps(key)}:{dumps(snapshot[key])}")
    for key in ("sources", "gaps", "lines", "stops", "variants"):
        parts.append(f"{dumps(key)}:{array(snapshot[key])}")
    tables = ",\n".join(timetable(table) for table in snapshot["timetables"])
    parts.append('"timetables":[' + (f"\n{tables}\n" if tables else "") + "]")
    return "{\n" + ",\n".join(parts) + "\n}\n"


def write_file(path, content):
    """Replaces `path` in one step, so a failed build leaves no partial file."""
    path = Path(path)
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(path.suffix + ".tmp")
    temporary.write_text(content, encoding="utf8")
    os.replace(temporary, path)
