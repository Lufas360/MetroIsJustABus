-- Live tracking and delays (feature 004): specs/004-live-tracking-delays/data-model.md.
-- Numbered 0007: 0005 belongs to feature 006 and 0006 to feature 013 (#68). sqlx applies a
-- lower version merged later (research R1). No foreign keys to feature 001's tables: a new snapshot may
-- retire planned trips, and history must keep its rows (LIV-004).

CREATE TABLE vehicle_live (
    vehicle_id            TEXT PRIMARY KEY,
    position_sequence     BIGINT,
    lat                   DOUBLE PRECISION,
    lon                   DOUBLE PRECISION,
    recorded_at           TIMESTAMPTZ,
    position_trip_id      TEXT,
    trip_known            BOOLEAN NOT NULL DEFAULT true,
    status                TEXT CHECK (status IN ('in_service', 'breakdown', 'out_of_service')),
    status_sequence       BIGINT,
    current_trip_id       TEXT,
    current_trip_sequence BIGINT,
    updated_at            TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((position_sequence IS NULL) = (recorded_at IS NULL)),
    CHECK ((position_sequence IS NULL) = (lat IS NULL)),
    CHECK ((position_sequence IS NULL) = (lon IS NULL)),
    CHECK ((status IS NULL) = (status_sequence IS NULL))
);

COMMENT ON TABLE vehicle_live IS
    'LIV-001, LIV-002, LIV-010, LIV-019 b: latest state per vehicle; position_sequence is the persisted watermark';

CREATE TABLE telemetry_inbox (
    vehicle_id     TEXT NOT NULL,
    sequence       BIGINT NOT NULL CHECK (sequence >= 1),
    event_id       UUID NOT NULL UNIQUE,
    kind           TEXT NOT NULL CHECK (kind IN ('stop', 'status')),
    payload        JSONB NOT NULL,
    payload_sha256 BYTEA NOT NULL,
    recorded_at    TIMESTAMPTZ NOT NULL,
    processed_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (vehicle_id, sequence)
);

COMMENT ON TABLE telemetry_inbox IS
    'LIV-006, LIV-007, FR-45: processed operational events, permanent';

CREATE TABLE stop_events (
    event_id         UUID PRIMARY KEY REFERENCES telemetry_inbox (event_id),
    vehicle_id       TEXT NOT NULL,
    sequence         BIGINT NOT NULL,
    dated_trip_id    TEXT NOT NULL,
    planned_trip_id  TEXT,
    service_date     DATE,
    stop_id          TEXT NOT NULL,
    kind             TEXT NOT NULL CHECK (kind IN ('arrival', 'departure')),
    recorded_at      TIMESTAMPTZ NOT NULL,
    stop_position    INTEGER,
    scheduled_at     TIMESTAMPTZ,
    delay_seconds    INTEGER,
    unmatched_reason TEXT CHECK (unmatched_reason IN (
        'unknown_trip', 'inactive_timetable', 'retired_trip', 'no_service', 'unknown_stop',
        'stop_already_recorded')),
    created_at       TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (
        (unmatched_reason IS NULL
            AND stop_position IS NOT NULL AND scheduled_at IS NOT NULL AND delay_seconds IS NOT NULL)
        OR (unmatched_reason IS NOT NULL
            AND stop_position IS NULL AND scheduled_at IS NULL AND delay_seconds IS NULL)
    )
);

CREATE UNIQUE INDEX stop_events_matched_once
    ON stop_events (dated_trip_id, stop_position, kind) WHERE unmatched_reason IS NULL;
CREATE INDEX stop_events_by_trip ON stop_events (dated_trip_id, recorded_at);

COMMENT ON TABLE stop_events IS
    'LIV-003, LIV-004, LIV-008, FR-44: observed arrivals and departures, permanent, never updated';

CREATE TABLE live_trips (
    dated_trip_id     TEXT PRIMARY KEY,
    planned_trip_id   TEXT NOT NULL,
    service_date      DATE NOT NULL,
    line_id           TEXT NOT NULL,
    vehicle_id        TEXT NOT NULL,
    state             TEXT NOT NULL CHECK (state IN ('active', 'ended')),
    ended_reason      TEXT CHECK (ended_reason IN ('last_stop', 'vehicle_moved_on', 'silence')),
    activated_at      TIMESTAMPTZ NOT NULL,
    ended_at          TIMESTAMPTZ,
    last_telemetry_at TIMESTAMPTZ NOT NULL,
    delay_seconds     INTEGER,
    delay_event_id    UUID,
    delay_recorded_at TIMESTAMPTZ,
    delay_sequence    BIGINT,
    updated_at        TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((state = 'ended') = (ended_reason IS NOT NULL)),
    CHECK ((state = 'ended') = (ended_at IS NOT NULL))
);

CREATE INDEX live_trips_active ON live_trips (state) WHERE state = 'active';

COMMENT ON TABLE live_trips IS
    'LIV-005, LIV-019: dated trips that became active; delay_seconds null means unknown';

CREATE TABLE trip_delay_log (
    seq            BIGSERIAL PRIMARY KEY,
    dated_trip_id  TEXT NOT NULL,
    change         TEXT NOT NULL CHECK (change IN ('trip_activated', 'delay_changed', 'trip_ended')),
    delay_seconds  INTEGER,
    ended_reason   TEXT CHECK (ended_reason IN ('last_stop', 'vehicle_moved_on', 'silence')),
    cause_event_id UUID,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK ((change = 'trip_ended') = (ended_reason IS NOT NULL))
);

-- 005 reads each trip after its own cursor (contracts/delay-feed.md, guarantee 4).
CREATE INDEX trip_delay_log_by_trip ON trip_delay_log (dated_trip_id, seq);

COMMENT ON TABLE trip_delay_log IS
    'LIV-014: append-only feed for feature 005 (contracts/delay-feed.md)';

CREATE TABLE telemetry_anomalies (
    id             BIGSERIAL PRIMARY KEY,
    reason         TEXT NOT NULL CHECK (reason IN ('conflicting_copy', 'identity_mismatch', 'undecodable')),
    vehicle_id     TEXT,
    sequence       BIGINT,
    event_id       UUID,
    payload_sha256 BYTEA NOT NULL,
    payload_bytes  INTEGER NOT NULL,
    seen_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);

COMMENT ON TABLE telemetry_anomalies IS
    'LIV-007: conflicting copies, identity mismatches and undecodable messages; no payload stored';
