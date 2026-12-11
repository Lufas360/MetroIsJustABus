-- Passes and renewal (feature 011; PAS-001 to PAS-018, FR-18, FR-22, NFR-11).
-- A ticket type gains a kind, a ticket gains the end of its validity, a monthly pass gets one
-- renewal row, and every renewal charge is a row keyed by its idempotency key.
-- See specs/011-passes-renewal/data-model.md. Applied migrations are never edited.

ALTER TABLE ticket_types
    ADD COLUMN kind text NOT NULL DEFAULT 'single_ride'
        CHECK (kind IN ('single_ride', 'pass_days', 'pass_monthly')),
    ADD COLUMN period_days integer CHECK (period_days > 0),
    ADD CONSTRAINT ticket_types_period_days_matches_kind
        CHECK ((kind = 'pass_days') = (period_days IS NOT NULL));

-- Reference data, like the single ride in 0005 (no credentials). Prices in cents (D-17).
INSERT INTO ticket_types (id, name, price_cents, currency, kind, period_days) VALUES
    ('3-day-pass', '3-day pass', 600, 'EUR', 'pass_days', 3),
    ('monthly-pass', 'Monthly pass', 3000, 'EUR', 'pass_monthly', NULL)
ON CONFLICT (id) DO NOTHING;

-- The card number of a monthly purchase while the order is open, so that a ticket issued by
-- reconciliation after a crash can still start renewal (research R3). Only public test card
-- numbers exist; no route, event or log ever carries this column.
ALTER TABLE orders
    ADD COLUMN renewal_card text,
    ADD CONSTRAINT orders_renewal_card_only_while_open
        CHECK (renewal_card IS NULL OR state IN ('pending', 'paid'));

-- NULL for a single ride (007 decides its window); for a pass the end of its current validity.
ALTER TABLE tickets ADD COLUMN valid_until timestamptz;

CREATE TABLE pass_renewals (
    ticket_id uuid PRIMARY KEY REFERENCES tickets (id),
    account_id uuid NOT NULL REFERENCES accounts (id),
    anchor_at timestamptz NOT NULL,
    period_no integer NOT NULL DEFAULT 1 CHECK (period_no >= 1),
    period_end timestamptz NOT NULL,
    status text NOT NULL CHECK (status IN ('active', 'grace', 'expired')),
    renewal_enabled boolean NOT NULL DEFAULT true,
    card_number text,
    attempt integer NOT NULL DEFAULT 0 CHECK (attempt BETWEEN 0 AND 4),
    first_failed_at timestamptz,
    grace_ends_at timestamptz,
    next_attempt_at timestamptz NOT NULL,
    lease_until timestamptz,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT pass_renewals_card_only_while_renewing
        CHECK (card_number IS NULL OR (renewal_enabled AND status <> 'expired')),
    CONSTRAINT pass_renewals_grace_matches_status
        CHECK (status = 'expired' OR ((status = 'grace') = (grace_ends_at IS NOT NULL))),
    CONSTRAINT pass_renewals_expired_is_not_renewing
        CHECK (status <> 'expired' OR NOT renewal_enabled)
);

CREATE INDEX pass_renewals_due_idx ON pass_renewals (next_attempt_at)
    WHERE status <> 'expired';
CREATE INDEX pass_renewals_account_idx ON pass_renewals (account_id);

CREATE TABLE renewal_attempts (
    id uuid PRIMARY KEY,
    ticket_id uuid NOT NULL REFERENCES tickets (id),
    period_no integer NOT NULL,
    attempt integer NOT NULL CHECK (attempt BETWEEN 1 AND 4),
    amount_cents integer NOT NULL CHECK (amount_cents > 0),
    state text NOT NULL
        CHECK (state IN ('pending', 'approved', 'declined', 'failed', 'late_approved')),
    charge_id uuid,
    created_at timestamptz NOT NULL,
    decided_at timestamptz,
    CONSTRAINT renewal_attempts_one_per_step UNIQUE (ticket_id, period_no, attempt),
    CONSTRAINT renewal_attempts_approved_has_charge
        CHECK (state NOT IN ('approved', 'late_approved') OR charge_id IS NOT NULL),
    CONSTRAINT renewal_attempts_pending_is_undecided
        CHECK ((state = 'pending') = (decided_at IS NULL))
);
