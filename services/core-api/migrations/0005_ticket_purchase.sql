-- Ticket types, orders and tickets (feature 006; TP-002, 004, 011, FR-18, FR-19).
-- The order id is the purchase idempotency key (research R1). No card data is stored.
-- See specs/006-ticket-purchase/data-model.md.

CREATE TABLE ticket_types (
    id text PRIMARY KEY CHECK (id ~ '^[a-z0-9][a-z0-9-]{1,62}$'),
    name text NOT NULL,
    price_cents integer NOT NULL CHECK (price_cents > 0),
    currency text NOT NULL CHECK (currency = 'EUR'),
    active boolean NOT NULL DEFAULT true
);

-- Reference data, like the lines in 0002 (no credentials). 3-day and monthly pass rows
-- arrive with feature 011.
INSERT INTO ticket_types (id, name, price_cents, currency) VALUES
    ('single-ride', 'Single ride', 150, 'EUR');

CREATE TABLE orders (
    id uuid PRIMARY KEY,
    account_id uuid NOT NULL REFERENCES accounts (id),
    ticket_type_id text NOT NULL REFERENCES ticket_types (id),
    amount_cents integer NOT NULL CHECK (amount_cents > 0),
    currency text NOT NULL CHECK (currency = 'EUR'),
    request_fingerprint bytea NOT NULL,
    state text NOT NULL CHECK (state IN ('pending', 'paid', 'issued', 'failed')),
    failure_reason text NULL CHECK (failure_reason IN ('card_declined', 'payment_not_recorded')),
    charge_id uuid NULL,
    lease_until timestamptz NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((state = 'failed') = (failure_reason IS NOT NULL)),
    CHECK (state NOT IN ('paid', 'issued') OR charge_id IS NOT NULL)
);

CREATE INDEX orders_account_created_idx ON orders (account_id, created_at DESC);

-- Supports the reconciler (FR-21): only orders that are not final.
CREATE INDEX orders_open_idx ON orders (created_at) WHERE state IN ('pending', 'paid');

CREATE TABLE tickets (
    id uuid PRIMARY KEY,
    order_id uuid NOT NULL UNIQUE REFERENCES orders (id),
    account_id uuid NOT NULL REFERENCES accounts (id),
    ticket_type_id text NOT NULL REFERENCES ticket_types (id),
    issued_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX tickets_account_issued_idx ON tickets (account_id, issued_at DESC);
