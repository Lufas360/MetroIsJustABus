-- Audit log (feature 013; AUD-001 to AUD-005, AUD-013 to AUD-015, FR-41).
-- One append-only table. See specs/013-audit-and-history/data-model.md and research.md R4.
-- The number assumes the 006 stack (0005_ticket_purchase.sql) merges first; renumber if not.

CREATE TABLE audit_log (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    occurred_at timestamptz NOT NULL,
    kind text NOT NULL CHECK (kind ~ '^[a-z][a-z_]{2,63}$'),
    actor_kind text NOT NULL CHECK (actor_kind IN ('account', 'device', 'email_fingerprint', 'system')),
    actor_id text NULL,
    actor_role text NULL CHECK (actor_role IN ('passenger', 'operator', 'admin')),
    subject_kind text NULL CHECK (subject_kind IN ('account', 'device', 'device_key')),
    subject_id text NULL,
    before jsonb NULL CHECK (octet_length(before::text) <= 4096),
    after jsonb NULL CHECK (octet_length(after::text) <= 4096),
    address text NULL CHECK (char_length(address) <= 64),
    dedupe_key text NULL UNIQUE,
    -- A system actor has no id; every other actor has one.
    CONSTRAINT audit_log_actor_id_matches_kind CHECK ((actor_kind = 'system') = (actor_id IS NULL)),
    -- A subject is named by kind and id together, or not at all.
    CONSTRAINT audit_log_subject_is_complete CHECK ((subject_kind IS NULL) = (subject_id IS NULL)),
    -- An account is named by its uuid, so the read route can join it safely.
    CONSTRAINT audit_log_account_ids_are_uuids CHECK (
        (actor_kind <> 'account'
            OR actor_id ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$')
        AND (subject_kind IS DISTINCT FROM 'account'
            OR subject_id ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$')
    ),
    -- AUD-015: only entries made by staff accounts carry a network address.
    -- coalesce: a NULL role makes the IN test NULL, which a CHECK would let through.
    CONSTRAINT audit_log_address_is_staff_only CHECK (address IS NULL OR coalesce(actor_role IN ('operator', 'admin'), false))
);

CREATE INDEX audit_log_actor_idx ON audit_log (actor_id, id DESC);
CREATE INDEX audit_log_subject_idx ON audit_log (subject_id, id DESC);
CREATE INDEX audit_log_kind_idx ON audit_log (kind, id DESC);
CREATE INDEX audit_log_occurred_at_idx ON audit_log (occurred_at);

-- AUD-005: entries are never changed or removed. The guard stops every statement the
-- application can send. It does not stop a database administrator, who can drop the trigger.
CREATE FUNCTION audit_log_refuse_change() RETURNS trigger
    LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'audit_log is append-only (AUD-005)' USING ERRCODE = 'insufficient_privilege';
END;
$$;

CREATE TRIGGER audit_log_no_update_delete
    BEFORE UPDATE OR DELETE ON audit_log
    FOR EACH ROW EXECUTE FUNCTION audit_log_refuse_change();

CREATE TRIGGER audit_log_no_truncate
    BEFORE TRUNCATE ON audit_log
    FOR EACH STATEMENT EXECUTE FUNCTION audit_log_refuse_change();
