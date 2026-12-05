-- Occupancy (feature 012; OCC-001 to OCC-007, OCC-010 to OCC-014, FR-11, FR-29, FR-47).
-- See specs/012-occupancy/data-model.md and research.md R2, R3, R5, R13.
-- Numbered 0013: 0011 belongs to 007 (0011_ticket_validation.sql) and 0012 to 011 (#128,
-- 0012_passes_renewal.sql), owner decision with Miguel 2026-12-05. The migration is additive and
-- blue-green safe (ADR 0004): an instance without 012 keeps working on the same database, since it
-- never writes the new inbox kind or the new tables. No foreign keys to 001's tables, as in 004: a
-- new snapshot may retire trips, and history keeps its rows (FR-45).

-- Counts share the 003 identity (vehicle_id, sequence) with every telemetry kind (research R2).
ALTER TABLE telemetry_inbox DROP CONSTRAINT telemetry_inbox_kind_check;
ALTER TABLE telemetry_inbox ADD CONSTRAINT telemetry_inbox_kind_check
    CHECK (kind IN ('stop', 'status', 'passenger_count'));

-- Every door count, matched or not, permanent (OCC-001, OCC-005 to OCC-007).
CREATE TABLE passenger_counts (
    event_id         uuid PRIMARY KEY REFERENCES telemetry_inbox (event_id),
    vehicle_id       text NOT NULL,
    sequence         bigint NOT NULL,
    dated_trip_id    text NOT NULL,
    -- Null when the dated trip id does not parse.
    planned_trip_id  text NULL,
    service_date     date NULL,
    stop_id          text NOT NULL,
    -- The message carries u32 deltas.
    boarded          bigint NOT NULL CHECK (boarded >= 0),
    alighted         bigint NOT NULL CHECK (alighted >= 0),
    recorded_at      timestamptz NOT NULL,
    unmatched_reason text NULL CHECK (unmatched_reason IN (
        'unknown_trip', 'inactive_timetable', 'retired_trip', 'no_service', 'unknown_stop')),
    created_at       timestamptz NOT NULL DEFAULT now(),
    -- A matched count names a parsed planned trip and service date.
    CONSTRAINT passenger_counts_matched_has_trip CHECK (
        unmatched_reason IS NOT NULL OR (planned_trip_id IS NOT NULL AND service_date IS NOT NULL)
    )
);

-- The series read (research R3) and the history route.
CREATE INDEX passenger_counts_series ON passenger_counts (dated_trip_id, vehicle_id, recorded_at, sequence)
    WHERE unmatched_reason IS NULL;
-- The unmatched counts of a trip, for the history route (OCC-011); the table is permanent, so it
-- must not be scanned whole.
CREATE INDEX passenger_counts_unmatched ON passenger_counts (dated_trip_id)
    WHERE unmatched_reason IS NOT NULL;
-- The FR-31 report reads one service date's matched counts and stop events (research R12).
CREATE INDEX passenger_counts_by_service_date ON passenger_counts (service_date)
    WHERE unmatched_reason IS NULL;
-- On 004's stop_events: additive, and only read by 012's report. Building it locks writes to
-- stop_events briefly while the migration runs.
CREATE INDEX stop_events_by_service_date ON stop_events (service_date)
    WHERE unmatched_reason IS NULL;

COMMENT ON TABLE passenger_counts IS
    'OCC-001, OCC-005..OCC-007, FR-45: every door count as received, permanent, never updated';

-- Current state per dated trip and bus (OCC-002, OCC-003, OCC-010 to OCC-012). Rewritten only
-- from occupancy::rules::series over all the pair's counts; the level is computed on read (R6).
CREATE TABLE trip_occupancy (
    dated_trip_id     text NOT NULL,
    vehicle_id        text NOT NULL,
    -- Earliest recorded_at of this bus's matched counts on the trip.
    first_recorded_at timestamptz NOT NULL,
    -- In effect at first_recorded_at (research R5).
    capacity          integer NOT NULL CHECK (capacity >= 1),
    seated            integer NOT NULL CHECK (seated >= 0 AND seated <= capacity),
    -- Sum boarded minus sum alighted; may be negative or above capacity (OCC-002).
    raw_count         bigint NOT NULL,
    out_of_range      boolean NOT NULL,
    flagged_counts    integer NOT NULL CHECK (flagged_counts >= 0),
    count_events      integer NOT NULL CHECK (count_events >= 0),
    -- Latest count in recorded order; the passenger as_of.
    last_recorded_at  timestamptz NOT NULL,
    last_sequence     bigint NOT NULL,
    updated_at        timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (dated_trip_id, vehicle_id),
    CHECK (out_of_range = (raw_count < 0 OR raw_count > capacity))
);

COMMENT ON TABLE trip_occupancy IS
    'OCC-002, OCC-003, OCC-010..OCC-012: per trip and bus, recomputed from passenger_counts';

-- Capacity history per bus (OCC-012 to OCC-014). The capacity at t is the row with the greatest
-- (effective_from, id) among those with effective_from <= t; with none, 136 with 54 seated.
CREATE TABLE bus_capacity_changes (
    id             bigserial PRIMARY KEY,
    device_id      text NOT NULL REFERENCES devices (id),
    capacity       integer NOT NULL CHECK (capacity >= 1),
    seated         integer NOT NULL CHECK (seated >= 0 AND seated <= capacity),
    -- clock_timestamp() read in the insert after the exclusive bus lock; never now(), no default
    -- (research R5).
    effective_from timestamptz NOT NULL,
    changed_by     uuid NOT NULL
);

CREATE INDEX bus_capacity_changes_lookup ON bus_capacity_changes (device_id, effective_from DESC, id DESC);

COMMENT ON TABLE bus_capacity_changes IS
    'OCC-012..OCC-014: capacity changes per bus, permanent, never updated';

-- OCC-007 and OCC-012: rows are never changed or removed. The guard stops every statement the
-- application can send. It does not stop a database administrator, who can drop the trigger
-- (same limit as audit_log and validations).
CREATE FUNCTION passenger_counts_refuse_change() RETURNS trigger
    LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'passenger_counts is append-only (OCC-007)' USING ERRCODE = 'insufficient_privilege';
END;
$$;

CREATE TRIGGER passenger_counts_no_update_delete
    BEFORE UPDATE OR DELETE ON passenger_counts
    FOR EACH ROW EXECUTE FUNCTION passenger_counts_refuse_change();

CREATE TRIGGER passenger_counts_no_truncate
    BEFORE TRUNCATE ON passenger_counts
    FOR EACH STATEMENT EXECUTE FUNCTION passenger_counts_refuse_change();

CREATE FUNCTION bus_capacity_changes_refuse_change() RETURNS trigger
    LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'bus_capacity_changes is append-only (OCC-012)' USING ERRCODE = 'insufficient_privilege';
END;
$$;

CREATE TRIGGER bus_capacity_changes_no_update_delete
    BEFORE UPDATE OR DELETE ON bus_capacity_changes
    FOR EACH ROW EXECUTE FUNCTION bus_capacity_changes_refuse_change();

CREATE TRIGGER bus_capacity_changes_no_truncate
    BEFORE TRUNCATE ON bus_capacity_changes
    FOR EACH STATEMENT EXECUTE FUNCTION bus_capacity_changes_refuse_change();
