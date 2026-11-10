-- Network and schedules (feature 001, FR-01, FR-01.1, FR-01.2, FR-01.4, FR-01.5).
-- See specs/001-network-and-schedules/data-model.md. Rows are changed only by a snapshot load.

-- One sequence and one shape per line are outgrown by route variants (R16). Both are empty.
DO $$ BEGIN
  IF EXISTS (SELECT 1 FROM line_stops) OR EXISTS (SELECT 1 FROM line_shapes) THEN
    RAISE EXCEPTION 'Migration 0004 stopped to protect data: line_stops or line_shapes has rows. These tables are no longer used. Back up or remove those rows, then restart core-api.';
  END IF;
END $$;

DROP TABLE line_stops, line_shapes;

ALTER TABLE stops ADD COLUMN in_service BOOLEAN NOT NULL DEFAULT true;

-- What is currently loaded; at most one row.
CREATE TABLE network_snapshot (
    singleton         BOOLEAN PRIMARY KEY CHECK (singleton),
    content_sha256    TEXT NOT NULL,
    schema_version    INTEGER NOT NULL,
    snapshot_date     DATE NOT NULL,
    area              JSONB NOT NULL,
    shape_tolerance_m INTEGER NOT NULL,
    loaded_at         TIMESTAMPTZ NOT NULL
);

CREATE TABLE source_records (
    id           TEXT PRIMARY KEY,
    title        TEXT NOT NULL,
    source       TEXT NOT NULL,
    url          TEXT,
    checksum     TEXT,
    retrieved_on DATE NOT NULL,
    licence      TEXT NOT NULL,
    attribution  TEXT,
    prepared_by  TEXT NOT NULL,
    method       TEXT
);

CREATE TABLE data_gaps (
    id               TEXT PRIMARY KEY,
    subject          TEXT NOT NULL,
    description      TEXT NOT NULL,
    handling         TEXT NOT NULL,
    source_record_id TEXT NOT NULL REFERENCES source_records (id)
);

CREATE TABLE route_variants (
    id                  TEXT PRIMARY KEY,
    line_id             TEXT NOT NULL REFERENCES lines (id),
    direction           TEXT NOT NULL CHECK (direction IN ('outbound', 'inbound')),
    origin_stop_id      TEXT NOT NULL REFERENCES stops (id),
    destination_stop_id TEXT NOT NULL REFERENCES stops (id),
    shape               JSONB NOT NULL,
    in_service          BOOLEAN NOT NULL DEFAULT true
);

CREATE TABLE variant_stops (
    variant_id        TEXT NOT NULL REFERENCES route_variants (id),
    position          INTEGER NOT NULL CHECK (position >= 1),
    stop_id           TEXT NOT NULL REFERENCES stops (id),
    lat               DOUBLE PRECISION NOT NULL,
    lon               DOUBLE PRECISION NOT NULL,
    position_relation BIGINT NOT NULL,
    PRIMARY KEY (variant_id, position)
);

CREATE TABLE timetables (
    id               TEXT PRIMARY KEY,
    line_id          TEXT NOT NULL REFERENCES lines (id),
    day_type         TEXT NOT NULL CHECK (day_type IN ('working_day', 'saturday', 'sunday_holiday')),
    kind             TEXT NOT NULL CHECK (kind IN ('official', 'derived')),
    valid_from       DATE NOT NULL,
    source_record_id TEXT NOT NULL REFERENCES source_records (id),
    UNIQUE (line_id, day_type, kind)
);

CREATE TABLE planned_trips (
    id           TEXT PRIMARY KEY,
    timetable_id TEXT NOT NULL REFERENCES timetables (id),
    variant_id   TEXT NOT NULL REFERENCES route_variants (id),
    source_ref   TEXT,
    in_service   BOOLEAN NOT NULL DEFAULT true
);

CREATE INDEX planned_trips_in_service ON planned_trips (timetable_id) WHERE in_service;

CREATE TABLE stop_times (
    planned_trip_id TEXT NOT NULL REFERENCES planned_trips (id),
    position        INTEGER NOT NULL CHECK (position >= 1),
    stop_id         TEXT NOT NULL REFERENCES stops (id),
    elapsed_seconds INTEGER NOT NULL CHECK (elapsed_seconds BETWEEN 0 AND 129600),
    PRIMARY KEY (planned_trip_id, position)
);

CREATE INDEX stop_times_by_stop ON stop_times (stop_id, planned_trip_id);
