"""Applies the source precedence between the NeTEx and the official PDFs (NET-006, R3)."""
import csv
from pathlib import Path

from identifiers import plain, slug, variant_id
import netex
import report

SUBURBAN = "pdf-suburban"
URBAN = "pdf-urban"
AGREEMENT_SECONDS = 30
MAX_PAIR_SECONDS = 600


def seconds(text):
    hours, minutes = text.split(":")
    return int(hours) * 3600 + int(minutes) * 60


def read_csv(path):
    try:
        with open(path, encoding="utf8", newline="") as handle:
            return list(csv.DictReader(handle))
    except (OSError, UnicodeDecodeError, csv.Error) as cause:
        report.stop_unreadable(path, type(cause).__name__)


def read_values(folder):
    """The PDF values kept in the repository: suburban trips and urban first and last trips."""
    suburban_path = Path(folder) / "suburban-trips.csv"
    urban_path = Path(folder) / "urban-first-last.csv"
    suburban = {}
    try:
        for row in read_csv(suburban_path):
            key = (row["day_type"], row["origin"], row["destination"], int(row["table_position"]))
            suburban.setdefault(key, []).append((row["stop"], seconds(row["time"])))
        urban = [
            (r["day_type"], r["origin"], r["destination"], seconds(r["first_departure"]), seconds(r["last_departure"]))
            for r in read_csv(urban_path)
        ]
    except (KeyError, ValueError) as cause:
        report.stop_unreadable(suburban_path.parent, type(cause).__name__)
    return suburban, urban


def netex_trips(config, data, reporter):
    """The NeTEx trips the configuration covers, as editable records."""
    records = []
    warned = set()
    for trip in data.trips:
        day_type = config["service_day_type"].get(trip.service)
        pattern = trip.pattern
        if day_type is None:
            subject = f"service:{trip.service}"
            if subject not in warned:
                warned.add(subject)
                reporter.warn(
                    subject,
                    f"The NeTEx service {trip.service} has no day type in the configuration.",
                    "Its trips are left out.",
                    netex.SOURCE_ID,
                )
            continue
        if trip.source_ref is None:
            subject = f"pattern:{pattern.id}:no-trip-number"
            if subject not in warned:
                warned.add(subject)
                reporter.warn(
                    subject,
                    f"A NeTEx trip of pattern {pattern.id} has no gtfs:trip_id.",
                    "The trip is left out.",
                    netex.SOURCE_ID,
                )
            continue
        records.append(
            {
                "line": pattern.line,
                "day_type": day_type,
                "origin": pattern.stops[0],
                "destination": pattern.stops[-1],
                "names": [name for name, _, _ in trip.times],
                "times": [departure for _, departure, _ in trip.times],
                "arrivals": [arrival for _, _, arrival in trip.times],
                "source_ref": trip.source_ref,
                "variant": variant_id(pattern.line, pattern.stops[0], pattern.stops[-1], config["stop_aliases"]),
            }
        )
    return records


def mean_difference(trip, pdf_stops):
    """Mean difference over the stops both serve, or None if they share none."""
    pdf_times = {plain(name): time for name, time in pdf_stops}
    differences = [
        abs(time - pdf_times[plain(name)])
        for name, time in zip(trip["names"], trip["times"])
        if plain(name) in pdf_times
    ]
    return sum(differences) / len(differences) if differences else None


def pair_group(trips, pdf_trips):
    """One-to-one pairs, smallest differences first. Pairs too far apart do not count."""
    candidates = []
    for trip_index, trip in enumerate(trips):
        for position, stops in pdf_trips.items():
            difference = mean_difference(trip, stops)
            if difference is not None and difference <= MAX_PAIR_SECONDS:
                candidates.append((difference, trip_index, position))
    pairs = {}
    used = set()
    for _, trip_index, position in sorted(candidates):
        if trip_index not in pairs and position not in used:
            pairs[trip_index] = position
            used.add(position)
    return pairs, used


def clear_arrival(trip, index, source_id, reporter):
    """A PDF time replaced the departure at `index`, so its NeTEx arrival is unknown (001b R5)."""
    trip["arrivals"][index] = None
    reporter.warn(
        f"trip:{trip['source_ref']}:arrival:{index + 1}",
        f"The PDF time replaced the departure of trip {trip['source_ref']} at position {index + 1}.",
        "The arrival is unknown, because the PDF time replaced the departure (NET-031).",
        source_id,
    )


def apply_pair(trip, stops, reporter):
    ref = trip["source_ref"]
    if [plain(n) for n in trip["names"]] != [plain(n) for n, _ in stops]:
        reporter.warn(
            f"trip:{ref}:stop-list",
            f"NeTEx trip {ref} and its PDF trip have different stop lists.",
            "The NeTEx trip is kept: the one case where the PDF cannot be applied (NET-006).",
            SUBURBAN,
        )
        return
    changed = 0
    for index, (_, pdf_time) in enumerate(stops):
        if abs(trip["times"][index] - pdf_time) > AGREEMENT_SECONDS:
            trip["times"][index] = pdf_time
            clear_arrival(trip, index, SUBURBAN, reporter)
            changed += 1
    if changed:
        reporter.warn(
            f"trip:{ref}:times",
            f"{changed} time(s) of NeTEx trip {ref} differ from the PDF by more than 30 seconds.",
            "The PDF times are used.",
            SUBURBAN,
        )


def warn_name_differences(data, pdf_names, reporter):
    names = {name for pattern in data.patterns for name in pattern.stops}
    by_plain = {plain(name): name for name in names}
    for pdf_name in sorted(pdf_names):
        known = by_plain.get(plain(pdf_name))
        if known is not None and known != pdf_name:
            reporter.warn(
                f"stop:{slug(known)}:name",
                f"The PDF names the stop {pdf_name!r}, and the NeTEx names it {known!r}.",
                "The NeTEx name is kept.",
                SUBURBAN,
            )


def apply_suburban(config, data, trips, suburban, termini, reporter):
    """Returns the trips to keep and the trips the PDFs add."""
    pdf_groups = {}
    for (day_type, origin, destination, position), stops in suburban.items():
        pattern = termini.get((plain(origin), plain(destination)))
        line = pattern.line if pattern else None
        key = (line, day_type, plain(origin), plain(destination))
        pdf_groups.setdefault(key, {})[position] = (day_type, origin, destination, stops)
    covered_lines = {key[0] for key in pdf_groups if key[0]}

    kept = [trip for trip in trips if trip["line"] not in covered_lines]
    groups = {}
    for trip in trips:
        if trip["line"] in covered_lines:
            key = (trip["line"], trip["day_type"], plain(trip["origin"]), plain(trip["destination"]))
            groups.setdefault(key, []).append(trip)

    added = []
    for key in sorted(set(groups) | set(pdf_groups), key=lambda k: tuple(str(part) for part in k)):
        group = sorted(groups.get(key, []), key=lambda t: t["source_ref"])
        pdf_trips = pdf_groups.get(key, {})
        pairs, used = pair_group(group, {p: entry[3] for p, entry in pdf_trips.items()})
        for index, trip in enumerate(group):
            if index in pairs:
                apply_pair(trip, pdf_trips[pairs[index]][3], reporter)
                kept.append(trip)
            else:
                reporter.warn(
                    f"trip:{trip['source_ref']}:only-netex",
                    f"NeTEx trip {trip['source_ref']} has no PDF trip within 10 minutes.",
                    "Removed, because the PDFs prevail.",
                    SUBURBAN,
                )
        for position in sorted(set(pdf_trips) - used):
            added += pdf_only_trip(config, data, position, pdf_trips[position], reporter)
    return kept + added


def pdf_only_trip(config, data, position, entry, reporter):
    day_type, origin, destination, stops = entry
    subject = f"trip:{day_type}:{origin}:{destination}:p{position}"
    names = [plain(name) for name, _ in stops]
    pattern = next((p for p in data.patterns if [plain(n) for n in p.stops] == names), None)
    if pattern is None:
        reporter.warn(
            f"{subject}:no-variant",
            f"The PDF trip at position {position} from {origin} to {destination} matches no variant.",
            "Not added: the PDF cannot be applied without a stop list the NeTEx supports (NET-006).",
            SUBURBAN,
        )
        return []
    reporter.warn(
        f"{subject}:only-pdf",
        f"The PDF trip at position {position} from {origin} to {destination} has no NeTEx trip within 10 minutes.",
        "Added with the PDF times.",
        SUBURBAN,
    )
    reporter.warn(
        f"trip:p{position}:arrivals",
        f"The PDF trip at position {position} from {origin} to {destination} has no NeTEx arrivals.",
        "Every arrival is unknown, because the trip comes from the PDFs only (NET-031).",
        SUBURBAN,
    )
    return [
        {
            "line": pattern.line,
            "day_type": day_type,
            "origin": pattern.stops[0],
            "destination": pattern.stops[-1],
            "names": pattern.stops,
            "times": [time for _, time in stops],
            # The PDFs publish no arrivals (001b NET-031).
            "arrivals": [None for _ in stops],
            "source_ref": f"p{position}",
            "variant": variant_id(pattern.line, pattern.stops[0], pattern.stops[-1], config["stop_aliases"]),
        }
    ]


def apply_urban(trips, urban, termini, reporter):
    """Compares the first and last trips only. The interval ranges are not compared."""
    for day_type, origin, destination, first, last in urban:
        pattern = termini.get((plain(origin), plain(destination)))
        matching = sorted(
            (
                t
                for t in trips
                if pattern
                and t["line"] == pattern.line
                and t["day_type"] == day_type
                and plain(t["origin"]) == plain(origin)
                and plain(t["destination"]) == plain(destination)
            ),
            key=lambda t: t["times"][0],
        )
        if not matching:
            reporter.warn(
                f"urban:{day_type}:{origin}:{destination}",
                f"The urban PDF publishes {origin} to {destination} on {day_type}, and the NeTEx has no such trips.",
                "Nothing to compare.",
                URBAN,
            )
            continue
        for trip, published in ((matching[0], first), (matching[-1], last)):
            if abs(trip["times"][0] - published) > AGREEMENT_SECONDS:
                reporter.warn(
                    f"trip:{trip['source_ref']}:urban-departure",
                    f"The departure of NeTEx trip {trip['source_ref']} differs from the urban PDF by more than 30 seconds.",
                    "The PDF departure is used, and the NeTEx times are kept for the other stops (NET-006).",
                    URBAN,
                )
                trip["times"][0] = published
                clear_arrival(trip, 0, URBAN, reporter)


def official_trips(config, data, pdf, reporter):
    """The official trips after applying every rule of R3."""
    suburban, urban = pdf
    termini = {(plain(p.stops[0]), plain(p.stops[-1])): p for p in data.patterns}
    warn_name_differences(data, {name for stops in suburban.values() for name, _ in stops}, reporter)
    trips = netex_trips(config, data, reporter)
    apply_urban(trips, urban, termini, reporter)
    return apply_suburban(config, data, trips, suburban, termini, reporter)
