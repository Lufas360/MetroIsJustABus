-- Inbox of processed event ids (FR-35), subscriptions (FR-32) and notifications (FR-33).

CREATE TABLE processed_events (
    event_id     UUID PRIMARY KEY,
    processed_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE subscriptions (
    id          UUID PRIMARY KEY,
    account_id  UUID NOT NULL,
    target_kind TEXT NOT NULL CHECK (target_kind IN ('line', 'stop', 'trip')),
    target_id   TEXT NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (account_id, target_kind, target_id)
);

CREATE TABLE notifications (
    id         UUID PRIMARY KEY,
    account_id UUID NOT NULL,
    event_id   UUID NOT NULL,
    title      TEXT NOT NULL,
    body       TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    read_at    TIMESTAMPTZ,
    -- At most one notification per user per event (FR-35).
    UNIQUE (account_id, event_id)
);
