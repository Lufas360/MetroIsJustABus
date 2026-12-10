# Research: Network and Schedules

Date: 2026-11-09. Decisions the spec left to the plan. "Reviewers" are the owners listed in
[plan.md](plan.md). Numbers marked **prototype** were measured on 2026-11-09 with throwaway scripts
over the real NeTEx export and the ten OSM relations. They are design evidence, not test results.
Crate versions are pinned when added and verified by `cargo build --locked` in CI.

The team approved the NeTEx as the timetable source (ASM-25).

## R1. How data reaches the database

- **Decision**: three steps. An offline tool merges the raw sources and writes one normalised
  `snapshot.json`, which is committed. `core-api` embeds that file at build time. After migrations,
  `core-api` validates it and loads it in one transaction, using the same background task and retry
  loop as the 002 bootstrap.
- **Rationale**: ASM-14 requires a reproducible load of a recorded snapshot. Embedding ties the data
  to the build (NFR-05) and needs no mounted file. Placing the file under `services/core-api/data/`
  means the existing Dockerfile already copies it. The service still starts without the database
  (NFR-10), because the load runs in the background.
- **Alternatives**: SQL seed migration (a new snapshot could only be added, and applied migrations
  cannot express "retire what is absent"); fetching the sources at startup (not reproducible, and an
  external outage would affect the service); a separate load job (one more deployable for no gain at
  this scope).

## R2. Language of the offline tool

- **Decision**: Python 3, standard library only, in `scripts/network/`. It parses XML and JSON and
  never runs in a deployed service.
- **Rationale**: `scripts/` already holds Python, and the constitution's Rust rule applies to services.
  Avoids an XML crate in the workspace for code that runs only when data changes.
- **Consequence**: the tool does not check NET-004. The Rust validator that runs on every load is the
  only implementation of those rules, and its test of the embedded snapshot in CI is the gate (R8).
- **Alternatives**: a Rust binary with an XML crate (more code and a new dependency, no runtime use).

## R3. Applying the source precedence (NET-005, NET-006)

- **Decision**: the tool takes lines, variants, stop order, trips and times from the NeTEx, then
  applies these rules and writes each outcome to the source record:

  | Case | Rule |
  | --- | --- |
  | Suburban trip | Matched one to one with a PDF trip in its group (line, day type, direction and termini), taking the smallest differences first, so that no trip is paired twice. The difference of a pair is the mean difference over the stops both serve. A pair more than 10 minutes apart is not a match: each trip counts as only in one source |
  | Time differs by 30 s or less | Agreement, NeTEx time kept |
  | Time differs by more than 30 s | PDF time used, warning |
  | Suburban trip only in the PDFs | Added with the PDF times, warning. Identifier in R7. If its stop list matches no variant, it is not added, warning (NET-006) |
  | Suburban trip only in the NeTEx | Removed, warning |
  | Suburban trip with a different stop list | NeTEx trip kept, warning. The one case where the PDF cannot be applied (NET-006) |
  | Urban first or last trip within 30 s | Agreement, NeTEx time kept |
  | Urban first or last trip differs by more than 30 s | PDF departure time used, NeTEx times kept for the other stops, warning (NET-006) |
  | Urban interval ranges | Not compared |
  | PDF headline intervals differ from its tables | Tables prevail. The person extracting the PDF values compares them and records each difference as a gap in the configuration |
  | Alto de São João | Removed from variants and trips, recorded as a gap |
  | NeTEx calendar dates | Ignored for date selection; used only to assign each trip to a day type |
  | `(asc)` and `(desc)` stops | Merged into one stop by base name |
  | Stop name differs between sources | NeTEx name kept, warning (Edge Cases) |
  | Stop in OSM and in neither the NeTEx nor the PDFs | Not added, warning |

- **Warnings**: a disagreement between sources never stops the tool. It prints a warning naming the
  item, the values and the outcome, and records the outcome in `gaps`. A gap's `id` is its subject,
  and a warning about a subject already in `gaps` prints but adds no second entry.
- **Unexpected content**: content the tool can read but the configuration does not cover is not an
  unreadable input. The tool warns and continues. A trip with a service that has no day type, or with
  no source trip number, is left out. A direction with no relation, or a terminus with no position,
  gets an empty `shape`, which the validator refuses. A line with no configured name uses its id.
- **When the tool stops**: only when an input cannot be read. The message says what failed, why and
  how to fix it, without needing knowledge of the code, and no file is written.
- **Invalid results**: the tool still writes them. The Rust validator refuses them, and each of its
  problems says what failed, why and how to fix it, without needing knowledge of the code (R2, R8).

- **Prototype**: 214 of 214 suburban trips matched with identical stop lists. All 6414 compared times
  are within 30 s. All 36 urban first and last trips agree. No time needs replacing today. No stop name
  differs between the NeTEx, the OSM stop members and the suburban PDF, and no OSM stop member is
  missing from the NeTEx.

## R4. PDF values used for verification

- **Decision** (owner): the PDFs stay outside the repository (ASM-21). The values needed for
  verification are committed as two CSV files: suburban trip tables, and urban first and last trips.
  Their source record states the licence as "not stated".
- **Rationale**: verification must be repeatable without the PDFs, and SC-003 needs a reviewer to
  compare the values with the official PDFs.
- **For the reviewer**: the SC-003 review covers only the first and last trips. The other CSV values
  have no separate human review. An extraction error above 30 s would appear as a recorded difference
  from the NeTEx.
- **Alternatives**: parse the PDFs on each build (needs PDF tooling and the files); commit only the
  verification result (cannot be re-run).

## R5. Representative coordinate (ASM-07)

- **Decision**: the arithmetic mean of the distinct OSM stop positions with that stop's name. A stop
  with one position uses that position. The method is written in the source record.
- **Rationale**: symmetric and deterministic, and gives one map marker between the two platforms.
- **Prototype**: 35 of 36 stops have two positions. The largest separation is 49.4 m (República), then
  26.3 m.
- **Alternatives**: the outbound position (arbitrary and off-centre); the NeTEx coordinate (NET-005
  keeps OSM as the source).

## R6. Shapes, tolerance and area (ASM-16, ASM-23)

- **Decision**: each OSM relation's ways are joined into one polyline. Each variant's shape is that
  polyline cut between its first and last stop, including the Corvo and Lousã - Estação short trips.
  Tolerance is **10 m**. Stops must project at strictly increasing distance along the shape. The area
  is the NeTEx bounding box plus 0.01°: latitude 40.079569 to 40.234741, longitude -8.449876 to
  -8.200009. Both values are part of the source record (NET-004, ASM-16), so `SOURCES.md` and
  `GET /network/sources` publish them. A break between ways, or a relation version other than the one
  in the configuration, warns and is recorded. Ways are joined in member order, and NET-004 then
  judges the shape.
- **Rationale**: 10 m allows small coordinate edits in a future OSM export and still catches a
  misplaced stop.
- **Prototype**: all 10 relations join with no breaks. In all 18 variants, stops lie on the shape
  (largest distance effectively 0 m) and in strictly increasing order.
- **Solum on U1 Vale das Flores to Coimbra B**: uses OSM node 13140482314, which the S1, S2 and U2
  relations of the same direction use, and passes tolerance and order.

## R7. Identifiers and recognising a trip across snapshots (NET-021, ASM-26)

- **Decision**: identifiers are opaque to consumers and built by the tool from stable parts:

  | Item | Form | Example |
  | --- | --- | --- |
  | Line | existing id | `S1` |
  | Stop | ASCII slug of the base name | `casa-do-sal` |
  | Variant | line, origin slug, destination slug | `S1-coimbra-b-serpins` |
  | Official planned trip | variant, day type, source trip number | `S1-coimbra-b-serpins.wd.123` |
  | Official planned trip only in the PDFs (R3) | variant, day type, `p` and its position in the PDF table | `S1-coimbra-b-serpins.wd.p12` |
  | Official trip kept in the derived timetable (R12) | official trip id and `d0` | `S1-coimbra-b-serpins.wd.123.d0` |
  | Inserted derived trip | id of the official trip before it, and insertion number from 1 in time order | `S1-coimbra-b-serpins.wd.123.d1` |
  | Dated trip | planned trip and service date | `S1-coimbra-b-serpins.wd.123@2026-11-10` |

- **Source trip number**: the NeTEx `gtfs:trip_id`, because the journey `name` is shared between trips.
  **Prototype**: present and unique on all 979 trips.
- **Recognising a trip**: the same source trip number, variant and day type yield the same id, so a
  trip whose only change is its times keeps it. If the source renumbers trips, the tool compares with
  the previously committed snapshot and reuses the old id for a trip with the same variant, day type
  and times. A trip that moves to another variant or day type gets a new id, and the old one is
  retired.
- **Rationale**: times cannot be part of the identity, so only the source's number can carry it. Its
  stability is unknown (ASM-26), so renumbering must not retire every trip.
- **Stop renames**: an alias table in the build configuration keeps the old slug.

## R8. Load algorithm (NET-004, NET-025)

- **Decision**: validate in memory first. Then one transaction: take an advisory lock, compare the
  SHA-256 of the snapshot with the stored one, and stop if equal. Otherwise upsert records, replace
  variant stops and stop times, mark absent stops, variants and trips out of service, restore any that
  reappear, and store the new hash.
- **Rationale**: the lock serialises concurrent loaders, the hash makes repeats a no-op, and the single
  transaction leaves the previous data intact on any failure.
- **Failure**: a database error retries like the 002 bootstrap. A refused snapshot is logged with
  every problem and reported by `/readyz`, and previous data stays consultable. A test validates the
  embedded snapshot in CI, and that test is the gate for an invalid snapshot (R2).
- **Prototype scale**: about 3800 trips and 61000 stop times with the derived timetable, loaded with
  bulk array inserts. The file is expected to be around 1 to 2 MB. Not measured.

## R9. Readers never see two snapshots (NET-025)

- **Decision**: a consultation that needs more than one statement runs in a `REPEATABLE READ, READ
  ONLY` transaction.
- **Rationale**: the load commits atomically, but a reader under the default isolation could run one
  statement before the commit and another after it.

## R10. Time model and clock changes (NET-014, ASM-09)

- **Decision**: stop times are stored as whole seconds elapsed since local midnight of the service
  date, with values above 86400 for trips after midnight. Instants are computed with the IANA rules
  for Europe/Lisbon, through the `chrono-tz` crate (new dependency in `core-api`), by the GTFS rule:
  local noon of the service date minus 12 hours, plus the elapsed seconds. Noon is never in a clock
  change, so every instant is defined, and the gap between two times of a trip is always the gap
  between their elapsed times. Revised on 2026-11-30 after André's review of #89: the first
  decision (a local time that does not exist moves forward by the gap, an ambiguous one uses its
  first occurrence) mapped a departure at 01:55 and an arrival at 02:05 on the spring date to
  instants 50 minutes apart in the wrong order, and a consumer dropped the trip.
- **Rationale**: elapsed time orders trips correctly across midnight (NET-018) and makes the decreasing
  check trivial. Seconds are kept because the NeTEx publishes them.
- **Alternatives**: fixed offsets (wrong for half the year); stored UTC per day (rejected by ASM-09);
  wall-clock times resolved one by one (the first decision: right on the clock, but durations
  across a change can be an hour off or negative); marking such trips unavailable on change dates
  (loses service the timetable publishes).

## R11. Holiday calendar (NET-010, ASM-22)

- **Decision**: a pure function computes the mandatory national holidays for any year: 1 January, Good
  Friday, Easter Sunday, 25 April, 1 May, Corpus Christi, 10 June, 15 August, 5 October, 1 November,
  1 December, 8 December and 25 December. Easter uses the Gregorian computus.
- **Rationale**: the spec answers any later date, so a stored list would run out. The list is article
  234 of the Código do Trabalho (Lei 7/2009, as amended by Lei 8/2016).
- **Owner decisions**: national holidays only, and the list is confirmed on Diário da República during
  implementation.
- **To confirm at implementation**: read the article on Diário da República and record that URL in the
  source record. The list above came from secondary sources:
  [Artigo 234.º](https://sabiasque.pt/codigo-trabalho/1322-codigo-do-trabalho-artigo-234-feriados-obrigatorios.html),
  [Lei n.º 8/2016](https://informador.pt/legislacao/diploma/lei-n-o-8-2016/).
- **Limitation recorded**: besides municipal holidays (ASM-22), the article lets Good Friday be
  observed on another day of the Easter period in a locality. The system always uses Good Friday.

## R12. Derived timetable method (NET-012, ASM-11, ASM-12)

- **Decision**: for each line and day type, keep every official trip and insert one trip at the
  midpoint between consecutive trips of the same variant, with the running times of the earlier trip.
  Repeat until no 10-minute window of the service period lacks a trip under way on that line. Always
  do at least one round, and stop after four. If a window is still empty, the tool warns and records
  it, and the density test (SC-008) reports the failure. The service period runs from the line's first
  departure to its last arrival for that day type.
- **Prototype**: the official timetable leaves gaps in 10 of the 15 line and day type combinations. One
  to three rounds close them, giving 2842 derived trips against 979 official.
- **Alternatives**: a fixed interval (ignores each variant's real pattern and adds trips with no need).

## R13. Active timetable (NET-013)

- **Decision**: environment variable `ACTIVE_TIMETABLE`, `official` or `derived`, default `official`.
  Any other value stops `core-api` at startup. Compose passes it through, and the demo environment
  sets `derived`. Both timetables are always loaded.
- **Open for the reviewers**: which value the development deployment uses.

## R14. Answer states (NET-020)

- **Decision**: `400` invalid request, `404` does not exist, `503` temporarily unavailable. "No service"
  and "no timetable" are valid answers: `200` with an `availability` field. A retired trip requested
  by id returns `410 trip_out_of_service`. Before the first snapshot is loaded, consultation returns
  `503 network_not_loaded`, so an empty database never reads as "no service". A trip of the timetable
  that is not active in the environment returns `404`, because it is not offered there (NET-013) and
  the setting decides which trips exist ([identifiers.md](contracts/identifiers.md)).
- **Rationale**: a date with no service is a correct result, not an error.

## R15. Line colours (ASM-15)

- **Decision**: use a project palette based on the [Metrovalencia GTFS colour values](https://www.metrovalencia.es/google_transit_feed/google_transit.zip).
  André selected the mapping with Simão's approval on 2026-12-06. The five lines share corridors, so
  the two suburban lines keep distinct blue and red colours and the urban lines use yellow, teal and lilac.
- **Palette**: S1 `#014A99`, S2 `#CE142B`, U1 `#FEC601`, U2 `#008F71`, U3 `#8884BF`.
- **Source of truth**: `line_colours` in `data/network/build-config.json` overrides the NeTEx
  colour when rebuilding the snapshot. Lines without an override use their NeTEx colour.
  The API and staff editor read the loaded snapshot values through the existing colour fields.

## R16. Scaffold tables

- **Decision** (owner): migration `0004` drops `line_stops` and `line_shapes`. They hold one sequence and one
  shape per line, which NET-002 and NET-003 outgrow. They are empty, and no code reads them.

## R17. Test approach

- **Decision**: unit tests for pure logic (day types, Easter, clock changes, validation, derivation);
  `#[sqlx::test]` for load, concurrency and answers, as CI already provides PostgreSQL; `unittest` for
  the tool with small fixtures; contract tests in `crates/contracts`; `tests/test_services.py` for the
  database-down answer. SC-009 stays "not measured" until feature 015.

## R18. Dependence on the NeTEx

The team approved the NeTEx (ASM-25), so no fallback is planned. Besides stop order, trips and times,
the area (R6), `direction` and the source trip number (R7) also come from it. R15 defines the
project palette and the NeTEx colour fallback.

## R19. Timeouts, retries and recovery (NET-025, NET-026, constitution IV)

- **Decision**: a consultation gets a connection within the 3 s acquire timeout that
  `platform::connect_db` already sets, and its read transaction sets `statement_timeout` to 3 s, so a
  stuck query answers `503 database_unavailable`. The pool reconnects by itself, so consultation
  resumes when the data store returns, with no restart. A load that cannot reach the data store
  retries every 3 s. The load transaction sets `statement_timeout` to 60 s, which also bounds the wait
  for its advisory lock. Exceeding it rolls the transaction back and counts as a database error, so
  the load retries and the data stays unchanged. A refused snapshot does not retry, because the same
  file would be refused again, and `/readyz` reports it.
- **Rationale**: the existing acquire timeout does not cover a query that has started and then hangs.
- **Tests**: a held table lock for the read limit and the return to service; a held advisory lock for
  the load limit and the retry; the retry helper for
  repeated database errors and for a refused snapshot; stopping and restarting PostgreSQL on the
  Compose stack.
