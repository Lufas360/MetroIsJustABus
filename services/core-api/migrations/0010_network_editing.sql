-- Network editing by staff (feature 005; FR-36, FR-41, FR-44; NED-001 to NED-010).
-- See specs/005-disruptions/data-model.md "0010" and research.md R11 to R14.
--
-- Numbering: 0007 and 0008 are held by unmerged branches; this file follows 0009 (research R15).
-- Never renumber after merging.
--
-- Existing rows become origin = 'snapshot', version = 1 and stay in service, so the upgrade
-- changes no answer. The staff source record 'staff-edits' is not created here: the first
-- timetable created by staff creates it, so GET /api/v1/network/sources lists it only once a
-- timetable names it (owner decision, 2026-11-30).

ALTER TABLE lines ADD COLUMN in_service BOOLEAN NOT NULL DEFAULT true;
ALTER TABLE timetables ADD COLUMN in_service BOOLEAN NOT NULL DEFAULT true;

-- Who created the row and the row's version for optimistic edits (research R5, R12). `version`
-- is bumped by every staff edit and by a snapshot load that changes the row's values.
ALTER TABLE lines
    ADD COLUMN origin TEXT NOT NULL DEFAULT 'snapshot' CHECK (origin IN ('snapshot', 'staff')),
    ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
ALTER TABLE stops
    ADD COLUMN origin TEXT NOT NULL DEFAULT 'snapshot' CHECK (origin IN ('snapshot', 'staff')),
    ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
ALTER TABLE route_variants
    ADD COLUMN origin TEXT NOT NULL DEFAULT 'snapshot' CHECK (origin IN ('snapshot', 'staff')),
    ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
ALTER TABLE timetables
    ADD COLUMN origin TEXT NOT NULL DEFAULT 'snapshot' CHECK (origin IN ('snapshot', 'staff')),
    ADD COLUMN version INTEGER NOT NULL DEFAULT 1;
ALTER TABLE planned_trips
    ADD COLUMN origin TEXT NOT NULL DEFAULT 'snapshot' CHECK (origin IN ('snapshot', 'staff')),
    ADD COLUMN version INTEGER NOT NULL DEFAULT 1;

-- One in-service timetable per line, day type and kind. A retired timetable no longer holds its
-- combination, so staff can replace it (owner decision, 2026-11-30). The load refuses a snapshot
-- that would put a second one in service next to a staff timetable (research R12).
ALTER TABLE timetables DROP CONSTRAINT timetables_line_id_day_type_kind_key;
CREATE UNIQUE INDEX timetables_in_service_combination
    ON timetables (line_id, day_type, kind) WHERE in_service;

-- A stop position entered by staff has no OpenStreetMap relation (owner decision, 2026-11-30).
-- Only a variant created by staff may hold one; positions loaded from a snapshot keep theirs.
ALTER TABLE variant_stops ALTER COLUMN position_relation DROP NOT NULL;

CREATE FUNCTION variant_stops_relation_from_snapshot() RETURNS trigger
    LANGUAGE plpgsql
AS $$
BEGIN
    IF NEW.position_relation IS NULL AND NOT EXISTS (
        SELECT 1 FROM route_variants WHERE id = NEW.variant_id AND origin = 'staff'
    ) THEN
        RAISE EXCEPTION 'variant % stop % has no OpenStreetMap relation, and only a variant created by staff may have one without it (005 NED-003)',
            NEW.variant_id, NEW.stop_id USING ERRCODE = 'check_violation';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER variant_stops_relation_from_snapshot
    BEFORE INSERT OR UPDATE ON variant_stops
    FOR EACH ROW EXECUTE FUNCTION variant_stops_relation_from_snapshot();

-- Full values before and after each applied staff change (FR-41, NED-006). The audit entry
-- names the row that holds them.
CREATE TABLE network_edits (
    id          BIGINT GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    occurred_at TIMESTAMPTZ NOT NULL,
    actor_id    UUID NOT NULL REFERENCES accounts (id),
    item_kind   TEXT NOT NULL CHECK (item_kind IN ('line', 'stop', 'variant', 'timetable', 'trip')),
    item_id     TEXT NOT NULL,
    action      TEXT NOT NULL CHECK (action IN ('created', 'edited', 'retired')),
    before      JSONB NULL,
    after       JSONB NULL
);

CREATE INDEX network_edits_by_item ON network_edits (item_kind, item_id, id);

-- Same append-only guard as audit_log (AUD-005).
CREATE FUNCTION network_edits_refuse_change() RETURNS trigger
    LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'network_edits is append-only (005 NED-006)' USING ERRCODE = 'insufficient_privilege';
END;
$$;

CREATE TRIGGER network_edits_no_update_delete
    BEFORE UPDATE OR DELETE ON network_edits
    FOR EACH ROW EXECUTE FUNCTION network_edits_refuse_change();

CREATE TRIGGER network_edits_no_truncate
    BEFORE TRUNCATE ON network_edits
    FOR EACH STATEMENT EXECUTE FUNCTION network_edits_refuse_change();

-- Audit entries about network items (005 research R8).
ALTER TABLE audit_log DROP CONSTRAINT audit_log_subject_kind_check;
ALTER TABLE audit_log ADD CONSTRAINT audit_log_subject_kind_check
    CHECK (subject_kind IN ('account', 'device', 'device_key', 'disruption',
                            'line', 'stop', 'variant', 'timetable', 'trip'));
