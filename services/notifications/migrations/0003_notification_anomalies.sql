CREATE TABLE notification_anomalies (
    payload_hash BYTEA PRIMARY KEY CHECK (octet_length(payload_hash) = 32),
    payload      BYTEA NOT NULL,
    event_id     UUID,
    event_type   TEXT,
    reason       TEXT NOT NULL,
    quarantined_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
