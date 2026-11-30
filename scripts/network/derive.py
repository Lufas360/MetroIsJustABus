"""The denser demo timetable, derived from the official one and labelled as such (R12)."""

SOURCE_ID = "derived-demo"
WINDOW = 600
STEP = 60
MAX_ROUNDS = 4
METHOD = (
    "For each line and day type, every official trip is kept and one trip is inserted at the "
    "midpoint between consecutive trips of the same variant, with the running times of the "
    "earlier trip. Rounds repeat until no 10-minute window of the service period lacks a trip "
    "under way on that line, with at least one round and at most four (R12). "
    "An inserted trip keeps the arrival and departure at every stop of the earlier trip, shifted "
    "together, and a trip is under way from its first departure to its last arrival."
)


def has_empty_window(spans):
    """Whether a 10-minute window, sliding by one minute over the service period, has no trip."""
    spans = sorted(spans)
    start = spans[0][0]
    end = max(b for _, b in spans)
    reach = spans[0][1]
    # A window is empty when it fits between the end of one trip and the start of the next.
    for a, b in spans[1:] + [(end, end)]:
        if a > reach:
            first = start + max(0, (reach - start)) // STEP * STEP
            if first < reach:
                first += STEP
            if first + WINDOW <= a:
                return True
        reach = max(reach, b)
    return False


def insert_round(entries):
    """Adds the midpoints of consecutive trips of one variant."""
    result = []
    for earlier, later in zip(entries, entries[1:]):
        result.append(earlier)
        midpoint = (earlier["times"][0] + later["times"][0]) // 2
        offset = midpoint - earlier["times"][0]
        result.append(
            {
                "official": False,
                "times": [t + offset for t in earlier["times"]],
                # Arrivals move with the departures, and an unknown one stays unknown (001b R10).
                "arrivals": [None if a is None else a + offset for a in earlier["arrivals"]],
            }
        )
    result.append(entries[-1])
    return result


def spans_of(by_variant):
    """When each trip is under way: from its first departure to its last arrival, or to its last
    departure when that arrival is unknown (001b NET-039)."""
    return [
        (e["times"][0], e["times"][-1] if e["arrivals"][-1] is None else e["arrivals"][-1])
        for entries in by_variant.values()
        for e in entries
    ]


def derive_group(trips):
    """Returns (entries by variant, whether a window is still empty)."""
    by_variant = {}
    for trip in sorted(trips, key=lambda t: (t["times"][0], t["id"])):
        entry = {
            "official": True,
            "id": trip["id"],
            "source_ref": trip["source_ref"],
            "times": trip["times"],
            "arrivals": trip["arrivals"],
        }
        by_variant.setdefault(trip["variant"], []).append(entry)
    rounds = 0
    while True:
        by_variant = {variant: insert_round(entries) for variant, entries in by_variant.items()}
        rounds += 1
        empty = has_empty_window(spans_of(by_variant))
        if not empty or rounds == MAX_ROUNDS:
            return by_variant, empty


def numbered(by_variant):
    """The trips with their identifiers: `.d0` for official ones, `.dN` for insertions."""
    result = []
    for variant, entries in by_variant.items():
        current = None
        count = 0
        for entry in entries:
            if entry["official"]:
                current = entry["id"]
                count = 0
                identifier, ref = f"{current}.d0", entry["source_ref"]
            else:
                count += 1
                identifier, ref = f"{current}.d{count}", None
            result.append(
                {
                    "id": identifier,
                    "variant_id": variant,
                    "source_ref": ref,
                    "times": entry["times"],
                    "arrivals": entry["arrivals"],
                }
            )
    return sorted(result, key=lambda t: (t["times"][0], t["id"]))


def derived_timetables(config, official_tables, trips, reporter):
    """One derived timetable per official one."""
    tables = []
    for table in official_tables:
        group = [t for t in trips if t["line"] == table["line_id"] and t["day_type"] == table["day_type"]]
        by_variant, empty = derive_group(group)
        if empty:
            reporter.warn(
                f"derived:{table['line_id']}:{table['day_type']}:density",
                f"After {MAX_ROUNDS} rounds, the derived timetable of {table['line_id']} on {table['day_type']} still has a 10-minute window with no trip.",
                "Written as it is, and the density test reports the failure (SC-008).",
                SOURCE_ID,
            )
        code = config["day_codes"][table["day_type"]]
        tables.append(
            {
                "id": f"{table['line_id']}.{code}.derived",
                "line_id": table["line_id"],
                "day_type": table["day_type"],
                "kind": "derived",
                "valid_from": table["valid_from"],
                "source_id": SOURCE_ID,
                "trips": numbered(by_variant),
            }
        )
    return tables


def source_record(config):
    return {
        "id": SOURCE_ID,
        "title": "Derived demo timetable",
        "source": "derived from the official timetable",
        "url": None,
        "checksum": None,
        "retrieved_on": config["snapshot_date"],
        "licence": "not stated",
        "attribution": None,
        "prepared_by": config["sources"][0]["prepared_by"],
        "method": METHOD,
    }
