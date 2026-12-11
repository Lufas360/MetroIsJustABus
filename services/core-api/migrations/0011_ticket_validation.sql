-- Ticket validation (feature 007; QRV-005, QRV-008, QRV-009, QRV-011, FR-04, FR-23 to FR-28).
-- A bus link on validators, two columns on tickets and one append-only table. See
-- specs/007-qr-validation/data-model.md and research.md R5 to R10.
-- Numbered 0009: main holds 0007 (004) and 0008 (001b). Renumbered from 0007 on 2026-12-04, before merging.

-- QRV-008: an administrator links a validator to a bus when registering it. Only a validator
-- carries the link. That the target is a device of type bus is checked where the link is
-- written (research R10), not here.
ALTER TABLE devices
    ADD COLUMN bus_device_id text NULL REFERENCES devices (id),
    ADD CONSTRAINT devices_only_validators_have_a_bus
        CHECK (bus_device_id IS NULL OR device_type = 'validator'),
    ADD CONSTRAINT devices_bus_is_another_device
        CHECK (bus_device_id IS DISTINCT FROM id);

-- QRV-004, QRV-009: first_validated_at is set once, by the transaction that holds the ticket
-- row lock and sees it NULL. voided_at is written by feature 010 and only read here (R9).
ALTER TABLE tickets
    ADD COLUMN first_validated_at timestamptz NULL,
    ADD COLUMN voided_at timestamptz NULL;

-- One row per decided validation request, including rescans and rejections (R6, R7, R13).
CREATE TABLE validations (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    idempotency_key uuid NOT NULL,
    validator_id text NOT NULL REFERENCES devices (id),
    bus_id text NOT NULL REFERENCES devices (id),
    -- HMAC-SHA256 of the submitted token; detects a key reused with another token without
    -- storing the token (QRV-015).
    token_fingerprint bytea NOT NULL CHECK (octet_length(token_fingerprint) = 32),
    -- NULL for invalid and unknown: those results have no ticket.
    ticket_id uuid NULL REFERENCES tickets (id),
    kind text NOT NULL CHECK (kind IN ('first', 'transfer', 'rescan', 'rejected')),
    outcome text NOT NULL CHECK (outcome IN ('accepted', 'rejected')),
    reason text NULL CHECK (reason IN ('expired', 'used', 'invalid', 'unknown')),
    of_validation_id bigint NULL REFERENCES validations (id),
    occurred_at timestamptz NOT NULL,
    valid_until timestamptz NULL,
    -- A reason exactly when the request was rejected.
    CONSTRAINT validations_reason_matches_outcome CHECK ((outcome = 'rejected') = (reason IS NOT NULL)),
    CONSTRAINT validations_kind_matches_outcome CHECK ((kind = 'rejected') = (outcome = 'rejected')),
    -- A rescan names the validation it repeats, and nothing else does.
    CONSTRAINT validations_rescan_names_its_original CHECK ((kind = 'rescan') = (of_validation_id IS NOT NULL)),
    -- Every accepted validation has a ticket and a window end.
    CONSTRAINT validations_accepted_has_ticket_and_window CHECK (
        NOT (kind IN ('first', 'transfer', 'rescan')) OR (ticket_id IS NOT NULL AND valid_until IS NOT NULL)
    ),
    -- Invalid and unknown tokens have no ticket; expired and used ones do.
    CONSTRAINT validations_invalid_and_unknown_have_no_ticket CHECK (
        NOT (reason IN ('invalid', 'unknown')) OR ticket_id IS NULL
    ),
    CONSTRAINT validations_expired_and_used_have_a_ticket CHECK (
        NOT (reason IN ('expired', 'used')) OR ticket_id IS NOT NULL
    ),
    -- QRV-011, R6: the idempotency claim is per validator.
    CONSTRAINT validations_key_is_per_validator UNIQUE (validator_id, idempotency_key)
);

-- R5 step 4: the latest journey of a ticket on a bus, for the rescan rule.
CREATE INDEX validations_journeys_idx ON validations (ticket_id, bus_id, occurred_at DESC)
    WHERE kind IN ('first', 'transfer');
-- QRV-013: history by time and statistics by outcome and reason.
CREATE INDEX validations_occurred_at_idx ON validations (occurred_at);
CREATE INDEX validations_outcome_idx ON validations (outcome, reason, occurred_at);

-- QRV-005: rows are never changed or removed. The guard stops every statement the application
-- can send. It does not stop a database administrator, who can drop the trigger (same limit as
-- audit_log, see plan.md Complexity Tracking).
CREATE FUNCTION validations_refuse_change() RETURNS trigger
    LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'validations is append-only (QRV-005)' USING ERRCODE = 'insufficient_privilege';
END;
$$;

CREATE TRIGGER validations_no_update_delete
    BEFORE UPDATE OR DELETE ON validations
    FOR EACH ROW EXECUTE FUNCTION validations_refuse_change();

CREATE TRIGGER validations_no_truncate
    BEFORE TRUNCATE ON validations
    FOR EACH STATEMENT EXECUTE FUNCTION validations_refuse_change();
