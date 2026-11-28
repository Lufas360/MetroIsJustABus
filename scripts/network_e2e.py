"""End-to-end checks of network consultation against a running Compose stack (feature 001).

Uses only the published contract (specs/001-network-and-schedules/contracts/) and the Python
standard library. Run after `docker compose up -d --wait`:
    python3 scripts/network_e2e.py               quickstart scenarios 2, 4, 5 and 10
    python3 scripts/network_e2e.py --consult-only   consultation with other components stopped
    python3 scripts/network_e2e.py --recovery    stops PostgreSQL, then checks recovery
"""
import argparse
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request

CORE = f"http://127.0.0.1:{os.environ.get('CORE_PORT', '8080')}"
API = f"{CORE}/api/v1"
WORKING_DAY = "2026-11-10"
ROUTES = (
    "/lines",
    "/lines/S1",
    "/stops",
    "/stops/portagem",
    f"/trips?line=S1&date={WORKING_DAY}",
    f"/trips?stop=portagem&date={WORKING_DAY}",
    "/network/sources",
)


def get(url):
    """Returns (status, parsed body)."""
    try:
        with urllib.request.urlopen(url, timeout=10) as response:
            return response.status, json.load(response)
    except urllib.error.HTTPError as error:
        return error.code, json.load(error)


def ok(url):
    status, body = get(url)
    assert status == 200, f"{url}: {status} {body}"
    return body


def check(label, condition):
    assert condition, f"failed: {label}"
    print(f"ok    {label}")


def eventually(label, condition, seconds=90):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            if condition():
                print(f"ok    {label}")
                return
        except (OSError, urllib.error.URLError, AssertionError, ValueError):
            pass
        time.sleep(1)
    raise AssertionError(f"timed out: {label}")


def network():
    check("five lines", [l["id"] for l in ok(f"{API}/lines")] == ["S1", "S2", "U1", "U2", "U3"])
    line = ok(f"{API}/lines/S1")
    check("S1 has six variants", len(line["variants"]) == 6)
    check("every variant has ordered stops and a shape", all(
        [s["position"] for s in v["stops"]] == list(range(1, len(v["stops"]) + 1)) and v["shape"]
        for v in line["variants"]
    ))
    stops = ok(f"{API}/stops")
    ids = [s["id"] for s in stops]
    check("36 stops, each once", len(ids) == 36 and len(set(ids)) == 36)
    check("no Alto de São João", "alto-de-sao-joao" not in ids)
    check("Portagem lists its lines", {"S1", "U1"} <= set(ok(f"{API}/stops/portagem")["lines"]))
    check("an unknown line is 404", get(f"{API}/lines/X9")[0] == 404)


def day_types():
    for date, day_type, code in (
        (WORKING_DAY, "working_day", ".wd."),
        ("2026-11-14", "saturday", ".sa."),
        ("2026-11-15", "sunday_holiday", ".sh."),
        ("2026-12-08", "sunday_holiday", ".sh."),
    ):
        answer = ok(f"{API}/trips?line=S1&date={date}")
        check(
            f"{date} is {day_type} and returns only its trips",
            answer["day_type"] == day_type
            and answer["trips"]
            and all(code in t["planned_trip_id"] for t in answer["trips"]),
        )


def after_midnight():
    answer = ok(f"{API}/trips?line=U1&date={WORKING_DAY}")
    towards = [t for t in answer["trips"] if t["variant_id"] == "U1-coimbra-b-vale-das-flores"]
    check("after-midnight trip is last and on the next calendar date",
          towards[-1]["stop_times"][0]["expected_local"].startswith("2026-11-11"))



def arrivals():
    """001b: every stop time carries both arrival fields; the current export has them equal."""
    answers = [
        ok(f"{API}/trips?line=S1&date={WORKING_DAY}"),
        ok(f"{API}/trips?stop=portagem&date={WORKING_DAY}"),
    ]
    first = answers[0]["trips"][0]["planned_trip_id"]
    single = ok(f"{API}/trips/{first}?date={WORKING_DAY}")["trip"]
    stops = [s for a in answers for t in a["trips"] for s in t["stop_times"]] + single["stop_times"]
    check("every stop time has arrival_local and arrival_at",
          stops and all("arrival_local" in s and "arrival_at" in s for s in stops))
    check("on the current data each arrival equals its departure", all(
        s["arrival_local"] == s["expected_local"] and s["arrival_at"] == s["expected_at"] for s in stops
    ))


def provenance():
    answer = ok(f"{API}/network/sources")
    check("every dataset has source, date, licence and author", answer["sources"] and all(
        s["source"] and s["retrieved_on"] and s["licence"] and s["prepared_by"] for s in answer["sources"]
    ))
    text = " ".join(answer["attributions"])
    check("attributions name OpenStreetMap and AGIT", "OpenStreetMap" in text and "AGIT" in text)
    check("area and tolerance are present",
          answer["validation"]["shape_tolerance_m"] == 10 and answer["validation"]["area"]["min_lat"])


def consult():
    for route in ROUTES:
        check(f"{route} answers", bool(ok(API + route)))


def recovery():
    compose = ["docker", "compose"]
    subprocess.run(compose + ["stop", "postgres"], check=True, capture_output=True)
    try:
        def unavailable(route):
            status, body = get(API + route)
            return status == 503 and body.get("error") == "database_unavailable"

        for route in ROUTES:
            eventually(f"{route} answers 503, never an empty list", lambda r=route: unavailable(r), 30)
    finally:
        subprocess.run(compose + ["start", "postgres"], check=True, capture_output=True)
    eventually("consultation recovers without restarting core-api", lambda: all(
        get(API + route)[0] == 200 for route in ROUTES
    ))
    eventually("/readyz recovers", lambda: get(f"{CORE}/readyz")[0] == 200)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--consult-only", action="store_true")
    parser.add_argument("--recovery", action="store_true")
    args = parser.parse_args()
    if args.recovery:
        recovery()
    elif args.consult_only:
        consult()
    else:
        network()
        day_types()
        after_midnight()
        arrivals()
        provenance()
    print("all network checks passed")


if __name__ == "__main__":
    try:
        main()
    except AssertionError as error:
        print(error, file=sys.stderr)
        sys.exit(1)
