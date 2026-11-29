-- Disruptions (feature 005; FR-02, FR-14, FR-37; DIS-001 to DIS-028).
-- See specs/005-disruptions/data-model.md and research.md.
--
-- Numbering: 0007 and 0008 are held by unmerged branches (004 #66, 007 #77, 001b #89). This file
-- creates a trigger on 004's trip_delay_log and backfills from it, so it MUST stay numbered after
-- 004's live_tracking migration whatever renumbering happens (research R15). Never renumber after
-- merging.
--
-- Coupling, recorded on purpose (research R2): the trigger below runs inside 004's telemetry
-- transaction. If it fails, that transaction fails and its message is redelivered.

CREATE TABLE disruptions (
    id                  UUID PRIMARY KEY,
    origin              TEXT NOT NULL CHECK (origin IN ('automatic', 'operator')),
    source              TEXT NOT NULL CHECK (source IN ('telemetry', 'operator')),
    operator_controlled BOOLEAN NOT NULL DEFAULT false,
    kind                TEXT NOT NULL CHECK (kind IN ('delay', 'cancellation', 'diversion', 'other')),
    status              TEXT NOT NULL CHECK (status IN ('active', 'closed', 'dismissed')),
    starts_at           TIMESTAMPTZ NOT NULL,
    ends_at             TIMESTAMPTZ,
    start_applied       BOOLEAN NOT NULL DEFAULT true,
    description         TEXT NOT NULL CHECK (char_length(description) BETWEEN 1 AND 500),
    dated_trip_id       TEXT,
    delay_seconds       INTEGER,
    close_pending_since TIMESTAMPTZ,
    close_cause         TEXT CHECK (close_cause IN ('hold_end', 'last_stop', 'operator', 'period_end', 'replaced_by')),
    replaced_by         UUID REFERENCES disruptions (id),
    version             INTEGER NOT NULL DEFAULT 1,
    created_by          UUID REFERENCES accounts (id),
    idempotency_key     UUID,
    request_sha256      TEXT,
    published_status    TEXT CHECK (published_status IN ('active', 'closed', 'dismissed')),
    published_starts_at TIMESTAMPTZ,
    published_ends_at   TIMESTAMPTZ,
    published_scopes    JSONB,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    -- An automatic disruption can open and close at the same instant: 004 logs delay_changed and
    -- trip_ended for the last stop in one transaction, with one created_at. Staff input keeps the
    -- strict rule (DIS-008).
    CHECK (ends_at IS NULL OR ends_at > starts_at OR (origin = 'automatic' AND ends_at = starts_at)),
    CHECK ((origin = 'automatic') = (dated_trip_id IS NOT NULL)),
    CHECK ((status = 'closed') = (close_cause IS NOT NULL)),
    CHECK ((close_cause IS NOT DISTINCT FROM 'replaced_by') = (replaced_by IS NOT NULL)),
    CHECK ((idempotency_key IS NULL) = (request_sha256 IS NULL)),
    CHECK (close_pending_since IS NULL OR (origin = 'automatic' AND status = 'active')),
    UNIQUE (created_by, idempotency_key)
);

-- At most one open automatic disruption per dated trip, taken over or not (DIS-003, DIS-010).
CREATE UNIQUE INDEX disruptions_one_open_automatic
    ON disruptions (dated_trip_id) WHERE origin = 'automatic' AND status = 'active';
-- The dismissal block (DIS-010) and the latest automatic disruption of a trip (reopen, R3).
CREATE INDEX disruptions_automatic_by_trip
    ON disruptions (dated_trip_id, created_at) WHERE origin = 'automatic';
-- Passenger and staff lists.
CREATE INDEX disruptions_by_status_start ON disruptions (status, starts_at);
-- Timer step (research R4).
CREATE INDEX disruptions_close_pending
    ON disruptions (close_pending_since) WHERE close_pending_since IS NOT NULL;
CREATE INDEX disruptions_active_end ON disruptions (ends_at) WHERE status = 'active';
CREATE INDEX disruptions_start_pending ON disruptions (starts_at) WHERE NOT start_applied;

CREATE TABLE disruption_scopes (
    disruption_id UUID NOT NULL REFERENCES disruptions (id),
    kind          TEXT NOT NULL CHECK (kind IN ('line', 'stop', 'trip')),
    target_id     TEXT NOT NULL CHECK (char_length(target_id) BETWEEN 1 AND 64),
    PRIMARY KEY (disruption_id, kind, target_id)
);

CREATE INDEX disruption_scopes_by_target ON disruption_scopes (kind, target_id);

-- History of every change, staff or telemetry (DIS-021, DIS-023). Append-only.
CREATE TABLE disruption_changes (
    id            BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    disruption_id UUID NOT NULL REFERENCES disruptions (id),
    occurred_at   TIMESTAMPTZ NOT NULL,
    cause         TEXT NOT NULL CHECK (cause IN ('operator', 'delay_feed', 'hold_end', 'period_start', 'period_end', 'replaced_by')),
    actor_id      UUID REFERENCES accounts (id),
    feed_seq      BIGINT,
    before        JSONB,
    after         JSONB,
    published     BOOLEAN NOT NULL,
    CHECK ((cause = 'operator') = (actor_id IS NOT NULL)),
    CHECK ((cause = 'delay_feed') = (feed_seq IS NOT NULL))
);

CREATE INDEX disruption_changes_by_disruption ON disruption_changes (disruption_id, id);

CREATE FUNCTION disruption_changes_refuse_change() RETURNS trigger
    LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'disruption_changes is append-only (DIS-023)' USING ERRCODE = 'insufficient_privilege';
END;
$$;

CREATE TRIGGER disruption_changes_no_update_delete
    BEFORE UPDATE OR DELETE ON disruption_changes
    FOR EACH ROW EXECUTE FUNCTION disruption_changes_refuse_change();

CREATE TRIGGER disruption_changes_no_truncate
    BEFORE TRUNCATE ON disruption_changes
    FOR EACH STATEMENT EXECUTE FUNCTION disruption_changes_refuse_change();

-- One cursor per dated trip over 004's feed (DIS-006, 004 delay-feed guarantee 4).
CREATE TABLE disruption_feed_cursors (
    dated_trip_id      TEXT PRIMARY KEY,
    last_seq           BIGINT NOT NULL,
    last_delay_seconds INTEGER,
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- A row exists only while the trip has feed entries 005 has not applied (research R2).
CREATE TABLE disruption_feed_pending (
    dated_trip_id    TEXT PRIMARY KEY,
    latest_seq       BIGINT NOT NULL,
    first_pending_at TIMESTAMPTZ NOT NULL
);

CREATE INDEX disruption_feed_pending_by_age ON disruption_feed_pending (first_pending_at);

CREATE FUNCTION trip_delay_log_mark_pending() RETURNS trigger
    LANGUAGE plpgsql
AS $$
BEGIN
    INSERT INTO disruption_feed_pending (dated_trip_id, latest_seq, first_pending_at)
    VALUES (NEW.dated_trip_id, NEW.seq, NEW.created_at)
    ON CONFLICT (dated_trip_id) DO UPDATE
        SET latest_seq = greatest(disruption_feed_pending.latest_seq, EXCLUDED.latest_seq);
    RETURN NULL;
END;
$$;

CREATE TRIGGER trip_delay_log_marks_pending
    AFTER INSERT ON trip_delay_log
    FOR EACH ROW EXECUTE FUNCTION trip_delay_log_mark_pending();

-- Marks every trip with entries above its cursor (none on a first run); called below and by tests.
CREATE FUNCTION disruption_feed_backfill() RETURNS BIGINT
    LANGUAGE sql
AS $$
    WITH unread AS (
        SELECT l.dated_trip_id, max(l.seq) AS latest_seq, min(l.created_at) AS first_pending_at
        FROM trip_delay_log l
        LEFT JOIN disruption_feed_cursors c ON c.dated_trip_id = l.dated_trip_id
        WHERE l.seq > coalesce(c.last_seq, 0)
        GROUP BY l.dated_trip_id
    ), inserted AS (
        INSERT INTO disruption_feed_pending (dated_trip_id, latest_seq, first_pending_at)
        SELECT dated_trip_id, latest_seq, first_pending_at FROM unread
        ON CONFLICT (dated_trip_id) DO NOTHING
        RETURNING 1
    )
    SELECT count(*) FROM inserted;
$$;

SELECT disruption_feed_backfill();

-- Automatic processing status (DIS-027); one row.
CREATE TABLE disruption_processing (
    singleton     BOOLEAN PRIMARY KEY CHECK (singleton),
    last_pass_at  TIMESTAMPTZ,
    last_entry_at TIMESTAMPTZ
);

INSERT INTO disruption_processing (singleton) VALUES (true);

-- Audit subjects for disruption staff changes (research R8; 013 owner review).
ALTER TABLE audit_log DROP CONSTRAINT audit_log_subject_kind_check;
ALTER TABLE audit_log ADD CONSTRAINT audit_log_subject_kind_check
    CHECK (subject_kind IN ('account', 'device', 'device_key', 'disruption'));
